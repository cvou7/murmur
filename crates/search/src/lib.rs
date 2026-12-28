//! Search module.
//!
//! Finds songs on YouTube Music (songs and videos) and SoundCloud, each
//! searched on its own so a slow source never holds up another. Results say
//! whether the song is already in the library and whether it's downloaded.
//! Depends only on `murmur-core`: playing a result, adding it to the library
//! and downloading it are done by the UI through the core and the other
//! modules, never from here.
//!
//! - SoundCloud: yt-dlp's flat search (see [`ytdlp`]).
//! - YouTube Music: its web search API, with yt-dlp's titles-only search as a
//!   fallback when that fails (see [`ytmusic`] for why).

mod browse;
mod catalog;
pub mod config;
pub mod matches;
pub mod pages;
pub mod paging;
mod playlists;
pub mod query;
pub mod related;
pub mod releases;
mod routes;
mod saved;
mod sc_dns;
pub mod sccomments;
pub mod scpages;
pub mod ytbrowse;
pub mod ytdlp;
pub mod ytmusic;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::tools::{Tool, ToolStatus, Tools};
use murmur_core::{names, tracks, CoreContext, Database, Module};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use browse::ArtistResults;
pub use config::SearchConfig;
pub use playlists::PlaylistResults;

pub const NAME: &str = "search";

/// How long a search is answered from memory.
const CACHE_FOR: Duration = Duration::from_secs(10 * 60);
const CACHE_ENTRIES: usize = 64;
/// Largest web page read (SoundCloud pages are about 150 KB).
const MAX_PAGE: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// YouTube Music songs: the catalog's "Topic" audio versions.
    Songs,
    /// YouTube Music videos.
    Videos,
    Soundcloud,
}

impl Source {
    pub fn site_source(self) -> &'static str {
        match self {
            Source::Songs | Source::Videos => "youtube",
            Source::Soundcloud => "soundcloud",
        }
    }
}

/// Whether a result is already in the library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InLibrary {
    pub track_id: i64,
    pub downloaded: bool,
}

/// A library song that's probably the same as a result, by its names and
/// length. Never counted as in the library until the user says so.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PossibleMatch {
    pub track_id: i64,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    pub downloaded: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchResult {
    /// The cleaned song link, the same form downloads and streams use.
    pub url: String,
    /// The video ID or SoundCloud track ID.
    pub source_id: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Seconds.
    pub duration: Option<f64>,
    /// https only.
    pub cover_url: Option<String>,
    /// Filled per request, never cached.
    pub library: Option<InLibrary>,
    /// Filled per request when `library` is empty: a library song with the
    /// same names and length.
    pub possible: Option<PossibleMatch>,
    /// The artist's page, when the site says who the artist is.
    pub artist_page: Option<pages::ArtistKey>,
    /// The artist line piece by piece, so each linked name opens its own
    /// page. Empty when the site gives only one name.
    pub artists: Vec<pages::Credit>,
    /// The page of the release the song is on, when the site says.
    pub release_page: Option<pages::ReleaseKey>,
    /// "59M plays", where the site shows it.
    pub plays: Option<String>,
    /// The position on a release's track list.
    pub track_number: Option<u32>,
    /// The year it came out, when the site says: SoundCloud's release date
    /// (else its upload date). YouTube Music songs get their album's year
    /// from `/api/search/years`.
    pub year: Option<u16>,
    /// The release date as precisely as the site says ("2024-05-16"),
    /// when it says more than the year (SoundCloud).
    pub released: Option<String>,
    /// A playlist song the site shows grayed out (removed or not playable):
    /// listed quietly, never played or added.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unavailable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Results {
    pub source: Source,
    pub query: String,
    pub results: Vec<SearchResult>,
    /// Said when the results are less complete than usual (the fallback).
    pub notice: Option<String>,
    /// Where these results start in the whole list.
    pub offset: usize,
    /// Whether the site has more after these.
    pub more: bool,
}

/// A search kept for a while: when it was fetched, and what came back.
type Cached = (Instant, Paged<SearchResult>);

/// One search's results so far, and how to ask the site for more.
#[derive(Debug, Clone)]
pub(crate) struct Paged<T> {
    pub items: Vec<T>,
    pub next: paging::Next,
    pub notice: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error(transparent)]
    Query(#[from] query::QueryError),
    #[error(transparent)]
    Id(#[from] pages::IdError),
    #[error("{0}")]
    ToolMissing(String),
    #[error("{0}")]
    Failed(String),
}

/// Where searches go. The real one talks to the sites; tests use a fake.
pub trait Backend: Send + Sync {
    fn ytmusic(&self, query: &str, filter: ytmusic::Filter)
        -> BoxFuture<'_, anyhow::Result<Value>>;
    /// Asks YouTube Music for the next page of a search, by the continuation
    /// token its last page gave (never one from a request).
    fn ytmusic_more(&self, _token: &str) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { anyhow::bail!("YouTube Music has no more pages here") })
    }
    /// Sends a request to YouTube Music's `next` endpoint (what its player
    /// shows for a song). The body is built by [`releases::next_body`].
    fn ytmusic_next(&self, _body: Value) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { anyhow::bail!("YouTube Music's player isn't available") })
    }
    /// The next page of a browse answer (a playlist's songs), by its token.
    fn ytmusic_browse_more(&self, _token: &str) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { anyhow::bail!("YouTube Music has no more pages here") })
    }
    /// Sends a request to YouTube Music's `browse` endpoint (artist and
    /// album pages). The body is built by [`ytbrowse::browse_body`].
    fn ytmusic_browse(&self, _body: Value) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { anyhow::bail!("YouTube Music pages aren't available") })
    }
    /// Fetches a public web page (SoundCloud's), as text. The link is always
    /// built by this module from a checked ID.
    fn web_page(&self, _url: String) -> BoxFuture<'_, anyhow::Result<String>> {
        Box::pin(async { anyhow::bail!("web pages aren't available") })
    }
    /// Runs yt-dlp with these arguments and returns its JSON.
    fn yt_dlp(&self, args: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Value>>;
    /// Runs yt-dlp on one of SoundCloud's paged lists (an artist's tracks or
    /// albums), which it fetches differently from everything else.
    fn sc_listing(&self, args: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Value>> {
        self.yt_dlp(args)
    }
    /// Whether yt-dlp can be run, and if not, why.
    fn yt_dlp_problem(&self) -> Option<String>;
    /// yt-dlp's version and where it came from, for `/health`.
    fn yt_dlp_status(&self) -> BoxFuture<'_, Option<ToolStatus>> {
        Box::pin(async { None })
    }
}

struct Live {
    http: reqwest::Client,
    yt_dlp: String,
    tools: Arc<Tools>,
    /// Set once SoundCloud's lists have needed the lookup proxy.
    sc_proxy_first: AtomicBool,
}

impl Live {
    fn yt_dlp_path(&self) -> Result<PathBuf, String> {
        self.tools
            .find(Tool::YtDlp, Some(&self.yt_dlp))
            .map(|l| l.path)
    }
}

impl Backend for Live {
    fn ytmusic(
        &self,
        query: &str,
        filter: ytmusic::Filter,
    ) -> BoxFuture<'_, anyhow::Result<Value>> {
        let query = query.to_string();
        Box::pin(async move { ytmusic::fetch(&self.http, &query, filter).await })
    }

    fn ytmusic_more(&self, token: &str) -> BoxFuture<'_, anyhow::Result<Value>> {
        let token = token.to_string();
        Box::pin(async move { ytmusic::fetch_more(&self.http, &token).await })
    }

    fn ytmusic_browse(&self, body: Value) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move { ytmusic::post(&self.http, ytbrowse::BROWSE, &body).await })
    }

    fn ytmusic_browse_more(&self, token: &str) -> BoxFuture<'_, anyhow::Result<Value>> {
        let token = token.to_string();
        Box::pin(async move { ytmusic::browse_more(&self.http, &token).await })
    }

    fn ytmusic_next(&self, body: Value) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move { ytmusic::post(&self.http, releases::NEXT, &body).await })
    }

    fn web_page(&self, url: String) -> BoxFuture<'_, anyhow::Result<String>> {
        Box::pin(async move {
            let res = self
                .http
                .get(&url)
                .header("Accept-Language", "en-US,en;q=0.8")
                .send()
                .await?;
            let status = res.status();
            if !status.is_success() {
                anyhow::bail!("the site answered {status}");
            }
            let bytes = res.bytes().await?;
            if bytes.len() > MAX_PAGE {
                anyhow::bail!("the page was larger than expected");
            }
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        })
    }

    fn yt_dlp(&self, args: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move {
            let path = self.yt_dlp_path().map_err(|e| anyhow::anyhow!(e))?;
            let result = ytdlp::run(&path, args).await;
            if let Err(e) = &result {
                self.tools.yt_dlp_failed(&path, &e.to_string());
            }
            result
        })
    }

    fn sc_listing(&self, args: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move {
            let path = self.yt_dlp_path().map_err(|e| anyhow::anyhow!(e))?;
            let result = sc_dns::run(args, &self.sc_proxy_first, |a| ytdlp::run(&path, a)).await;
            if let Err(e) = &result {
                self.tools.yt_dlp_failed(&path, &e.to_string());
            }
            result
        })
    }

    fn yt_dlp_problem(&self) -> Option<String> {
        self.yt_dlp_path()
            .err()
            .map(|e| format!("{e} It's needed to search SoundCloud."))
    }

    fn yt_dlp_status(&self) -> BoxFuture<'_, Option<ToolStatus>> {
        Box::pin(async move {
            let found = self.tools.find(Tool::YtDlp, Some(&self.yt_dlp));
            Some(
                self.tools
                    .status("yt-dlp", found, false, "searching SoundCloud")
                    .await,
            )
        })
    }
}

#[derive(Clone)]
pub struct Search {
    inner: Arc<Inner>,
}

struct Inner {
    db: Arc<Database>,
    limit: usize,
    backend: Box<dyn Backend>,
    cache: Mutex<HashMap<(Source, String), Cached>>,
    pages: browse::Caches,
    playlists: playlists::PlaylistCaches,
    /// When YouTube Music last refused a search.
    refused: Mutex<Option<Instant>>,
}

/// After YouTube Music refuses a search it isn't asked again for this long:
/// a refusal can take seconds to arrive, and asking on adds to the traffic.
const REFUSED_FOR: Duration = Duration::from_secs(5 * 60);

impl Search {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Search> {
        let cfg: SearchConfig = ctx.config.module_section(NAME)?;
        let backend = Live {
            http: ytmusic::client(),
            yt_dlp: cfg.yt_dlp.clone(),
            tools: ctx.tools.clone(),
            sc_proxy_first: AtomicBool::new(false),
        };
        if let Some(p) = backend.yt_dlp_problem() {
            tracing::warn!("{p}");
        }
        let s = Self::with_backend(ctx.db.clone(), &cfg, Box::new(backend));
        s.spawn_release_lookups();
        // Discovery asks for artists and releases through the core.
        ctx.catalog.provide(Arc::new(s.clone()));
        // Autoplay asks for related songs through the core.
        ctx.related.provide(Arc::new(s.clone()));
        Ok(s)
    }

    pub fn with_backend(
        db: Arc<Database>,
        cfg: &SearchConfig,
        backend: Box<dyn Backend>,
    ) -> Search {
        if let Err(e) = db.migrate(NAME, matches::MIGRATIONS) {
            tracing::error!("search's tables couldn't be set up: {e:#}");
        }
        Search {
            inner: Arc::new(Inner {
                db,
                limit: cfg.results(),
                backend,
                cache: Mutex::new(HashMap::new()),
                pages: browse::Caches::new(),
                playlists: playlists::PlaylistCaches::new(),
                refused: Mutex::new(None),
            }),
        }
    }

    /// Searches one source: the first page (`offset` 0) or the page that
    /// starts at `offset`, asking the site for more as needed. Recent searches
    /// come from memory; whether each result is in the library is always read
    /// fresh.
    pub async fn search(
        &self,
        source: Source,
        raw_query: &str,
        offset: usize,
    ) -> Result<Results, SearchError> {
        let q = query::normalize(raw_query)?;
        // A pasted song link shows that song, not a search for the text.
        if let Ok(clean) = murmur_core::source_url::clean(&q) {
            return self.link_song(source, q, &clean, offset).await;
        }
        let offset = offset.min(paging::MAX_ITEMS);
        let key = (source, q.to_lowercase());
        let page = self.inner.limit;
        // One search of a source at a time fetches, so scrolling fast never
        // asks the site for the same page twice.
        let gate = self
            .inner
            .pages
            .gate(&format!("songs:{source:?}:{}", key.1));
        let _held = gate.lock().await;
        let mut paged = match self.cached(&key) {
            Some(p) => p,
            None => self.fetch(source, &q).await?,
        };
        let mut failed = None;
        while paged.items.len() < offset + page && paged.next.has_more() {
            match self
                .fetch_more(source, &q, &paged.next, paged.items.len())
                .await
            {
                Ok((items, next)) => {
                    let before = paged.items.len();
                    for r in items {
                        if paged.items.len() >= paging::MAX_ITEMS {
                            break;
                        }
                        if !paged.items.iter().any(|o| o.source_id == r.source_id) {
                            paged.items.push(r);
                        }
                    }
                    // A page with nothing new ends the list.
                    paged.next =
                        if paged.items.len() == before || paged.items.len() >= paging::MAX_ITEMS {
                            paging::Next::Done
                        } else {
                            next
                        };
                }
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        self.remember(key, paged.clone());
        if let Some(e) = failed {
            // What's already shown stays; only the next page failed.
            if offset >= paged.items.len() {
                return Err(e);
            }
        }
        let end = (offset + page).min(paged.items.len());
        let mut results = Results {
            source,
            query: q,
            results: paged
                .items
                .get(offset..end)
                .map(<[_]>::to_vec)
                .unwrap_or_default(),
            notice: paged.notice.clone(),
            offset,
            more: end < paged.items.len() || paged.next.has_more(),
        };
        self.mark_library(&mut results)
            .map_err(|e| SearchError::Failed(format!("database error: {e}")))?;
        Ok(results)
    }

    /// The song a pasted link names, as a one-result search of the source
    /// that site belongs to (YouTube Music links under Songs, YouTube under
    /// Videos, SoundCloud under SoundCloud); the other sources have none.
    async fn link_song(
        &self,
        source: Source,
        q: String,
        clean: &murmur_core::source_url::CleanUrl,
        offset: usize,
    ) -> Result<Results, SearchError> {
        use murmur_core::source_url::Site;
        let mine = match clean.site {
            Site::YoutubeMusic => Source::Songs,
            Site::Youtube => Source::Videos,
            Site::Soundcloud => Source::Soundcloud,
        };
        let mut results = Vec::new();
        if source == mine && offset == 0 {
            let backend = &self.inner.backend;
            if let Some(p) = backend.yt_dlp_problem() {
                return Err(SearchError::ToolMissing(p));
            }
            let v = backend
                .yt_dlp(ytdlp::song_args(&clean.url))
                .await
                .map_err(|e| SearchError::Failed(format!("Couldn't read that link: {e:#}")))?;
            let song = ytdlp::parse_link_song(&v, clean).ok_or_else(|| {
                SearchError::Failed("The site didn't say what this song is.".into())
            })?;
            results.push(song);
        }
        let mut r = Results {
            source,
            query: q,
            results,
            notice: None,
            offset,
            more: false,
        };
        self.mark_library(&mut r)
            .map_err(|e| SearchError::Failed(format!("database error: {e}")))?;
        Ok(r)
    }

    fn cached(&self, key: &(Source, String)) -> Option<Paged<SearchResult>> {
        self.cache()
            .get(key)
            .and_then(|(at, r)| (at.elapsed() < CACHE_FOR).then(|| r.clone()))
    }

    /// The next page after `have` results.
    async fn fetch_more(
        &self,
        source: Source,
        q: &str,
        next: &paging::Next,
        have: usize,
    ) -> Result<(Vec<SearchResult>, paging::Next), SearchError> {
        let backend = &self.inner.backend;
        match (source, next) {
            (Source::Soundcloud, paging::Next::Count(n)) => {
                // yt-dlp's search can't skip ahead: ask for more and keep the new ones.
                let want = (*n + self.inner.limit).min(paging::MAX_ITEMS);
                let v = backend
                    .yt_dlp(ytdlp::soundcloud_args(q, want))
                    .await
                    .map_err(|e| SearchError::Failed(format!("SoundCloud search failed: {e:#}")))?;
                let all = ytdlp::parse_soundcloud(&v, want);
                let next = if all.len() >= want && want < paging::MAX_ITEMS {
                    paging::Next::Count(want)
                } else {
                    paging::Next::Done
                };
                Ok((all.into_iter().skip(have.min(*n)).collect(), next))
            }
            (Source::Songs | Source::Videos, paging::Next::Token(t)) => {
                let v = backend.ytmusic_more(t).await.map_err(|e| {
                    SearchError::Failed(format!("YouTube Music didn't load more: {e:#}"))
                })?;
                Ok((ytmusic::parse(&v, usize::MAX), paging::continuation(&v)))
            }
            _ => Ok((Vec::new(), paging::Next::Done)),
        }
    }

    async fn fetch(&self, source: Source, q: &str) -> Result<Paged<SearchResult>, SearchError> {
        let limit = self.inner.limit;
        let backend = &self.inner.backend;
        let done = |items, next, notice| Paged {
            items,
            next,
            notice,
        };
        match source {
            Source::Soundcloud => {
                if let Some(p) = backend.yt_dlp_problem() {
                    return Err(SearchError::ToolMissing(p));
                }
                let v = backend
                    .yt_dlp(ytdlp::soundcloud_args(q, limit))
                    .await
                    .map_err(|e| SearchError::Failed(format!("SoundCloud search failed: {e:#}")))?;
                let items = ytdlp::parse_soundcloud(&v, limit);
                let next = if items.len() >= limit {
                    paging::Next::Count(limit)
                } else {
                    paging::Next::Done
                };
                Ok(done(items, next, None))
            }
            Source::Songs | Source::Videos => {
                let filter = if source == Source::Songs {
                    ytmusic::Filter::Songs
                } else {
                    ytmusic::Filter::Videos
                };
                let answer = if self.yt_refused() {
                    Err(anyhow::anyhow!(
                        "YouTube Music refused a search a moment ago"
                    ))
                } else {
                    backend
                        .ytmusic(q, filter)
                        .await
                        .inspect_err(|e| self.note_refusal(e))
                };
                let api = match answer {
                    Ok(v) => {
                        let r = ytmusic::parse(&v, usize::MAX);
                        // An answer with no rows at all is read as a changed
                        // response, unless YouTube Music says there's nothing.
                        if r.is_empty() && !says_no_results(&v) {
                            Err("its answer had no songs Murmur could read".to_string())
                        } else {
                            Ok((r, paging::continuation(&v)))
                        }
                    }
                    Err(e) => Err(format!("{e:#}")),
                };
                match api {
                    Ok((r, next)) => Ok(done(r, next, None)),
                    Err(why) => {
                        tracing::warn!("YouTube Music search failed ({why}); trying yt-dlp");
                        if let Some(p) = backend.yt_dlp_problem() {
                            return Err(SearchError::Failed(format!(
                                "YouTube Music search failed ({why}), and the fallback can't run: {p}"
                            )));
                        }
                        let url = ytmusic::fallback_url(q, filter);
                        let v = backend
                            .yt_dlp(ytdlp::ytmusic_fallback_args(&url, limit))
                            .await
                            .map_err(|e| {
                                SearchError::Failed(format!(
                                    "YouTube Music search failed ({why}), and so did yt-dlp: {e:#}"
                                ))
                            })?;
                        Ok(done(
                            ytmusic::parse_fallback(&v, limit),
                            paging::Next::Done,
                            Some(
                                "YouTube Music's search didn't answer, so these results come from yt-dlp and show titles only."
                                    .into(),
                            ),
                        ))
                    }
                }
            }
        }
    }

    /// Whether YouTube Music refused a search in the last few minutes.
    pub(crate) fn yt_refused(&self) -> bool {
        let at = self.inner.refused.lock().unwrap_or_else(|e| e.into_inner());
        at.is_some_and(|t| t.elapsed() < REFUSED_FOR)
    }

    /// Remembers a refused search (403, or 429 for too many).
    pub(crate) fn note_refusal(&self, e: &anyhow::Error) {
        let why = format!("{e:#}");
        if why.contains("answered 403") || why.contains("answered 429") {
            *self.inner.refused.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        }
    }

    #[allow(clippy::type_complexity)]
    fn cache(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<(Source, String), (Instant, Paged<SearchResult>)>> {
        self.inner.cache.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn remember(&self, key: (Source, String), r: Paged<SearchResult>) {
        let mut c = self.cache();
        c.retain(|_, (at, _)| at.elapsed() < CACHE_FOR);
        if c.len() >= CACHE_ENTRIES {
            if let Some(oldest) = c
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone())
            {
                c.remove(&oldest);
            }
        }
        c.insert(key, (Instant::now(), r));
    }

    fn mark_library(&self, r: &mut Results) -> rusqlite::Result<()> {
        self.mark_items(&mut r.results)
    }

    /// Fills in whether each song is in the library, by its ID or its link,
    /// and for the rest, a library song with the same names and length.
    fn mark_items(&self, items: &mut [SearchResult]) -> rusqlite::Result<()> {
        let conn = self.inner.db.conn();
        let mut unmatched = Vec::new();
        for (i, item) in items.iter_mut().enumerate() {
            if item.unavailable {
                item.library = None;
                item.possible = None;
                continue;
            }
            let source = item_source(item);
            let id = Some(item.source_id.as_str()).filter(|s| !s.is_empty());
            item.library =
                tracks::find_song(&conn, source, id, Some(&item.url))?.map(|t| InLibrary {
                    track_id: t.id,
                    downloaded: t.file_path.is_some() && !t.file_missing,
                });
            item.possible = None;
            if item.library.is_none() {
                unmatched.push(i);
            }
        }
        if unmatched.is_empty() {
            return Ok(());
        }
        let candidates: Vec<(names::MatchKey, tracks::Candidate)> = tracks::candidates(&conn)?
            .into_iter()
            .map(|c| {
                (
                    names::MatchKey::new(&c.title, c.artist.as_deref(), c.duration),
                    c,
                )
            })
            .filter(|(k, _)| !k.title.is_empty())
            .collect();
        let rejected = matches::rejected(&conn)?;
        for i in unmatched {
            let item = &mut items[i];
            let key = names::MatchKey::new(&item.title, item.artist.as_deref(), item.duration);
            if key.title.is_empty() {
                continue;
            }
            let source = item_source(item);
            let item_key = matches::item_key(&item.source_id, &item.url);
            let best = candidates
                .iter()
                .filter(|(k, c)| {
                    k.title == key.title
                        && key.same_song(k)
                        && !rejected.contains(&(source.to_string(), item_key.clone(), c.id))
                })
                // Downloaded songs first, then the closest length.
                .min_by(|(a, ca), (b, cb)| {
                    let gap = |k: &names::MatchKey| match (k.duration, key.duration) {
                        (Some(x), Some(y)) => (x - y).abs(),
                        _ => f64::MAX,
                    };
                    cb.downloaded
                        .cmp(&ca.downloaded)
                        .then(gap(a).total_cmp(&gap(b)))
                });
            item.possible = best.map(|(_, c)| PossibleMatch {
                track_id: c.id,
                title: c.title.clone(),
                artist: c.artist.clone(),
                duration: c.duration,
                downloaded: c.downloaded,
            });
        }
        Ok(())
    }

    /// The user's answer to a possible match: the same song (it counts as in
    /// the library from now on) or not (it's never suggested again).
    pub fn answer_match(
        &self,
        url: &str,
        source_id: Option<&str>,
        track_id: i64,
        same: bool,
    ) -> Result<(), SearchError> {
        let clean =
            murmur_core::source_url::clean(url).map_err(|e| SearchError::Failed(e.to_string()))?;
        let source = clean.site.source();
        let id = clean.source_id.clone().or_else(|| {
            source_id
                .filter(|s| !s.is_empty() && s.len() <= 20 && s.bytes().all(|c| c.is_ascii_digit()))
                .map(str::to_string)
        });
        let conn = self.inner.db.conn();
        let db = |e: rusqlite::Error| SearchError::Failed(format!("database error: {e}"));
        if tracks::get(&conn, track_id).map_err(db)?.is_none() {
            return Err(SearchError::Failed(format!("no library song {track_id}")));
        }
        if same {
            tracks::link(&conn, track_id, source, id.as_deref(), Some(&clean.url)).map_err(db)
        } else {
            let key = matches::item_key(id.as_deref().unwrap_or(""), &clean.url);
            matches::reject(&conn, source, &key, track_id).map_err(db)
        }
    }
}

/// `youtube` or `soundcloud`, from the result's link.
fn item_source(item: &SearchResult) -> &'static str {
    if item.url.starts_with("https://soundcloud.com/")
        || item.url.starts_with("https://on.soundcloud.com/")
    {
        "soundcloud"
    } else {
        "youtube"
    }
}

/// YouTube Music's own "no results" message.
fn says_no_results(v: &Value) -> bool {
    let text = v.to_string();
    text.contains("\"musicNoResultsRenderer\"") || text.contains("\"messageRenderer\"")
}

impl Module for Search {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            // YouTube Music search works without yt-dlp; SoundCloud doesn't.
            let problems: Vec<String> = self.inner.backend.yt_dlp_problem().into_iter().collect();
            let tools: Vec<ToolStatus> = self
                .inner
                .backend
                .yt_dlp_status()
                .await
                .into_iter()
                .collect();
            ModuleHealth {
                ok: problems.is_empty(),
                details: serde_json::json!({ "tools": tools, "problems": problems }),
            }
        })
    }
}
