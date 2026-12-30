//! Artist and release pages: fetching, caching and putting the pieces
//! together. The parsers live in [`crate::ytbrowse`] (YouTube Music) and
//! [`crate::scpages`] (SoundCloud); the page shapes and ID rules in
//! [`crate::pages`].
//!
//! Every page is kept in memory for a while, so going back to an artist is
//! instant and doesn't ask the site again. While one request fetches a page,
//! others for the same page wait for it instead of fetching it too (an artist
//! page asks for its header, discography and related artists at once).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::stream::{self, StreamExt};

use crate::pages::{
    artist_id, artist_link, newest_first, page_for_link, release_id, release_link, Artist,
    ArtistKey, ArtistRef, Discography, Page, Release, ReleaseKind, ReleaseRef, Site,
};
use crate::saved;
use crate::scpages::{self, Profile, SetInfo};
use crate::ytbrowse::{self, ArtistPage, More};
use crate::{paging, query, ytdlp, ytmusic, Paged, Search, SearchError, SearchResult, Source};
use murmur_core::source_url::CleanUrl;
use murmur_core::tracks;

const KEEP_FOR: Duration = Duration::from_secs(15 * 60);
const KEEP_MAX: usize = 64;
/// Most uploads read from one SoundCloud account.
const MAX_UPLOADS: usize = 500;
/// Most SoundCloud albums whose pages are read for their covers.
const MAX_SETS: usize = 30;
const MAX_RELATED: usize = 10;
/// Pages fetched at once when one list needs several.
const AT_ONCE: usize = 6;

/// Song art asked of SoundCloud at once. A page of songs asks for all its
/// rows' art together; a burst that size is refused, and the art goes missing.
const COVER_SLOTS: usize = 4;
/// Tries at one song's art when SoundCloud answers with a refusal or an error.
const COVER_TRIES: u32 = 3;

/// Song art remembered at most; the memory starts over past this.
const SC_COVERS_MAX: usize = 5000;

/// Whether a link is a picture on SoundCloud's own image host.
fn is_sc_art(u: &str) -> bool {
    url::Url::parse(u).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str()
                .is_some_and(|h| h == "sndcdn.com" || h.ends_with(".sndcdn.com"))
    })
}

/// A small time-limited memory of finished pages.
pub(crate) struct Kept<V> {
    map: Mutex<HashMap<String, (Instant, V)>>,
}

impl<V: Clone> Kept<V> {
    pub(crate) fn new() -> Self {
        Kept {
            map: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, (Instant, V)>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn get(&self, k: &str) -> Option<V> {
        self.lock()
            .get(k)
            .filter(|(at, _)| at.elapsed() < KEEP_FOR)
            .map(|(_, v)| v.clone())
    }

    pub(crate) fn put(&self, k: String, v: V) {
        let mut m = self.lock();
        m.retain(|_, (at, _)| at.elapsed() < KEEP_FOR);
        if m.len() >= KEEP_MAX {
            if let Some(oldest) = m
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone())
            {
                m.remove(&oldest);
            }
        }
        m.insert(k, (Instant::now(), v));
    }
}

/// Everything the page caches hold.
pub(crate) struct Caches {
    yt_artists: Kept<ArtistPage>,
    sc_artists: Kept<(Profile, Vec<SearchResult>)>,
    profiles: Kept<Profile>,
    uploads: Kept<Vec<(String, SearchResult)>>,
    discographies: Kept<Discography>,
    related: Kept<Vec<ArtistRef>>,
    sets: Kept<SetInfo>,
    pub(crate) releases: Kept<Release>,
    /// A release's songs still listed by their music video.
    videos: Kept<HashSet<String>>,
    /// The song each music video is of, where one was surely found.
    pub(crate) video_songs: Kept<Option<murmur_core::related::RelatedSong>>,
    pub(crate) comment_keys: Kept<crate::sccomments::Keys>,
    /// A SoundCloud song's page read once: details, comment key, albums.
    pub(crate) song_pages: Kept<crate::releases::SongPage>,
    /// How many song-art requests go to SoundCloud at once.
    cover_slots: tokio::sync::Semaphore,
    artist_searches: Kept<Paged<ArtistRef>>,
    album_searches: Kept<Paged<ReleaseRef>>,
    /// SoundCloud song art by song link (None: the song has none).
    sc_covers: Mutex<HashMap<String, Option<String>>>,
    /// One lock per page being fetched, so it's fetched once.
    fetching: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Caches {
    pub(crate) fn new() -> Caches {
        Caches {
            yt_artists: Kept::new(),
            sc_artists: Kept::new(),
            profiles: Kept::new(),
            uploads: Kept::new(),
            discographies: Kept::new(),
            related: Kept::new(),
            sets: Kept::new(),
            releases: Kept::new(),
            videos: Kept::new(),
            video_songs: Kept::new(),
            comment_keys: Kept::new(),
            song_pages: Kept::new(),
            cover_slots: tokio::sync::Semaphore::new(COVER_SLOTS),
            artist_searches: Kept::new(),
            album_searches: Kept::new(),
            sc_covers: Mutex::new(HashMap::new()),
            fetching: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn gate(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut m = self.fetching.lock().unwrap_or_else(|e| e.into_inner());
        // Locks nobody holds or waits for are dropped as we go.
        m.retain(|_, l| Arc::strong_count(l) > 1);
        m.entry(key.to_string()).or_default().clone()
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AlbumResults {
    pub site: Site,
    pub query: String,
    pub results: Vec<ReleaseRef>,
    pub offset: usize,
    pub more: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ArtistResults {
    pub site: Site,
    pub query: String,
    pub results: Vec<ArtistRef>,
    pub offset: usize,
    pub more: bool,
}

/// One page of a gathered list from `offset`, and whether more follow. A
/// failure to load more is an error only when nothing is left to show.
fn slice<T: Clone>(
    paged: &Paged<T>,
    offset: usize,
    page: usize,
    failed_more: Option<SearchError>,
) -> Result<(Vec<T>, bool), SearchError> {
    if let Some(e) = failed_more {
        if offset >= paged.items.len() {
            return Err(e);
        }
    }
    let end = (offset + page).min(paged.items.len());
    Ok((
        paged
            .items
            .get(offset..end)
            .map(<[_]>::to_vec)
            .unwrap_or_default(),
        end < paged.items.len() || paged.next.has_more(),
    ))
}

fn failed(what: &str, e: impl std::fmt::Display) -> SearchError {
    SearchError::Failed(format!("{what}: {e}"))
}

fn sc_page(path: &str) -> String {
    format!("https://soundcloud.com/{path}")
}

impl Search {
    pub(crate) fn caches(&self) -> &Caches {
        &self.inner.pages
    }

    // ----- Shared --------------------------------------------------------

    /// The page a pasted link opens, if it names one.
    pub fn page_for_link(&self, url: &str) -> Option<Page> {
        page_for_link(url)
    }

    async fn yt_browse(
        &self,
        browse_id: &str,
        params: Option<&str>,
    ) -> anyhow::Result<serde_json::Value> {
        self.inner
            .backend
            .ytmusic_browse(ytbrowse::browse_body(browse_id, params))
            .await
    }

    async fn web(&self, url: String) -> anyhow::Result<String> {
        self.inner.backend.web_page(url).await
    }

    pub(crate) fn mark(&self, items: &mut [SearchResult]) {
        if let Err(e) = self.mark_items(items) {
            tracing::warn!("couldn't read the library: {e}");
        }
    }

    // ----- Artist and album search -------------------------------------

    /// Artists on YouTube Music (its artist filter, more as you scroll) or
    /// SoundCloud (the accounts behind the songs found for the same words).
    pub async fn search_artists(
        &self,
        site: Site,
        raw: &str,
        offset: usize,
    ) -> Result<ArtistResults, SearchError> {
        let q = query::normalize(raw)?;
        let key = format!("{site:?}:{}", q.to_lowercase());
        let gate = self.caches().gate(&format!("artists:{key}"));
        let _held = gate.lock().await;
        let mut paged = match self.caches().artist_searches.get(&key) {
            Some(p) => p,
            None => match site {
                Site::Youtube => {
                    let v = self
                        .inner
                        .backend
                        .ytmusic(&q, ytmusic::Filter::Artists)
                        .await
                        .map_err(|e| {
                            failed("YouTube Music artist search failed", format!("{e:#}"))
                        })?;
                    Paged {
                        items: ytbrowse::parse_artist_search(&v, usize::MAX),
                        next: paging::continuation(&v),
                        notice: None,
                    }
                }
                Site::Soundcloud => {
                    // yt-dlp searches tracks, not people.
                    let songs = self.search(Source::Soundcloud, &q, 0).await?;
                    let mut keys: Vec<String> = Vec::new();
                    for r in &songs.results {
                        if let Some(k) = &r.artist_page {
                            if !keys.contains(&k.id) {
                                keys.push(k.id.clone());
                            }
                        }
                    }
                    keys.truncate(8);
                    Paged {
                        items: self.sc_profiles(keys).await,
                        next: paging::Next::Done,
                        notice: None,
                    }
                }
            },
        };
        let failed_more = self
            .grow(
                &mut paged,
                offset,
                |a: &ArtistRef| a.id.clone(),
                |v| ytbrowse::parse_artist_search(v, usize::MAX),
            )
            .await;
        self.caches().artist_searches.put(key, paged.clone());
        let (results, more) = slice(&paged, offset, self.inner.limit, failed_more)?;
        Ok(ArtistResults {
            site,
            query: q,
            results,
            offset,
            more,
        })
    }

    /// Albums, EPs and singles on YouTube Music, or SoundCloud sets that are
    /// albums (sets that are playlists go to playlist search).
    pub async fn search_albums(
        &self,
        site: Site,
        raw: &str,
        offset: usize,
    ) -> Result<AlbumResults, SearchError> {
        let q = query::normalize(raw)?;
        let key = format!("{site:?}:{}", q.to_lowercase());
        let gate = self.caches().gate(&format!("albums:{key}"));
        let _held = gate.lock().await;
        let mut paged = match self.caches().album_searches.get(&key) {
            Some(p) => p,
            None => match site {
                Site::Youtube => {
                    let v = self
                        .inner
                        .backend
                        .ytmusic(&q, ytmusic::Filter::Albums)
                        .await
                        .map_err(|e| {
                            failed("YouTube Music album search failed", format!("{e:#}"))
                        })?;
                    Paged {
                        items: ytbrowse::parse_album_search(&v, usize::MAX),
                        next: paging::continuation(&v),
                        notice: None,
                    }
                }
                Site::Soundcloud => {
                    let items = self
                        .sc_search_sets(&q)
                        .await
                        .map_err(|e| match e {
                            SearchError::Failed(m) => SearchError::Failed(m.replace(
                                "SoundCloud search failed",
                                "SoundCloud album search failed",
                            )),
                            e => e,
                        })?
                        .into_iter()
                        // Only sets whose page says they're an album, EP or single.
                        .filter_map(|(rid, title, info)| {
                            let info = info.filter(|i| !i.playlist)?;
                            Some(ReleaseRef {
                                site: Site::Soundcloud,
                                id: rid,
                                title: Some(info.title.clone())
                                    .filter(|t| !t.is_empty())
                                    .unwrap_or(title),
                                kind: info.kind.unwrap_or(ReleaseKind::Album),
                                year: info.year,
                                artist: info.artist.clone(),
                                cover_url: info.cover_url,
                            })
                        })
                        .collect();
                    Paged {
                        items,
                        next: paging::Next::Done,
                        notice: None,
                    }
                }
            },
        };
        let failed_more = self
            .grow(
                &mut paged,
                offset,
                |r: &ReleaseRef| r.id.clone(),
                |v| ytbrowse::parse_album_search(v, usize::MAX),
            )
            .await;
        self.caches().album_searches.put(key, paged.clone());
        let (results, more) = slice(&paged, offset, self.inner.limit, failed_more)?;
        Ok(AlbumResults {
            site,
            query: q,
            results,
            offset,
            more,
        })
    }

    /// Asks YouTube Music for more search pages until the list reaches past
    /// `offset` by a page, or there are no more. A failure is returned (what
    /// was gathered stays).
    async fn grow<T>(
        &self,
        paged: &mut Paged<T>,
        offset: usize,
        key: impl Fn(&T) -> String,
        parse: impl Fn(&serde_json::Value) -> Vec<T>,
    ) -> Option<SearchError> {
        let offset = offset.min(paging::MAX_ITEMS);
        while paged.items.len() < offset + self.inner.limit && paged.next.has_more() {
            let paging::Next::Token(t) = &paged.next else {
                break;
            };
            match self.inner.backend.ytmusic_more(t).await {
                Ok(v) => {
                    let before = paged.items.len();
                    for r in parse(&v) {
                        let k = key(&r);
                        if !paged.items.iter().any(|o| key(o) == k) {
                            paged.items.push(r);
                        }
                    }
                    paged.next =
                        if paged.items.len() == before || paged.items.len() >= paging::MAX_ITEMS {
                            paging::Next::Done
                        } else {
                            paging::continuation(&v)
                        };
                }
                Err(e) => return Some(failed("YouTube Music didn't load more", format!("{e:#}"))),
            }
        }
        None
    }

    // ----- Artist pages --------------------------------------------------

    pub async fn artist(&self, site: Site, raw_id: &str) -> Result<Artist, SearchError> {
        let id = artist_id(site, raw_id)?;
        let mut a = match site {
            Site::Youtube => self.yt_artist(&id).await?.artist,
            Site::Soundcloud => {
                let (p, popular) = self.sc_artist(&id).await?;
                Artist {
                    site,
                    id: id.clone(),
                    name: p.name.clone(),
                    image: p.avatar.clone(),
                    banner: p.banner.clone(),
                    audience: p.followers_text(),
                    description: p.description.clone(),
                    popular,
                    videos: Vec::new(),
                    link: artist_link(site, &id),
                }
            }
        };
        self.mark(&mut a.popular);
        self.mark(&mut a.videos);
        Ok(a)
    }

    async fn yt_artist(&self, id: &str) -> Result<ArtistPage, SearchError> {
        let key = format!("yt:{id}");
        let gate = self.caches().gate(&key);
        let _held = gate.lock().await;
        if let Some(p) = self.caches().yt_artists.get(&key) {
            return Ok(p);
        }
        let v = self
            .yt_browse(id, None)
            .await
            .map_err(|e| failed("YouTube Music didn't load the artist", format!("{e:#}")))?;
        let mut page = ytbrowse::parse_artist(&v, id).ok_or_else(|| {
            SearchError::Failed(
                "YouTube Music's answer had no artist page Murmur could read".into(),
            )
        })?;
        if page.artist.image.is_none() {
            // Pages with a wide header carry no profile picture, but YouTube
            // Music's own artist search shows one for the same channel.
            if let Ok(found) = self
                .search_artists(Site::Youtube, &page.artist.name, 0)
                .await
            {
                page.artist.image = found
                    .results
                    .into_iter()
                    .find(|r| r.id == id)
                    .and_then(|r| r.image)
                    .map(|u| u.replace("=w226-h226", "=w544-h544"));
            }
        }
        if page.artist.image.is_none() {
            // Search lists only one of an artist's channels (Novulent has two:
            // songs link one, MusicBrainz the other). The header picture is
            // still the artist's own: cut a square from it, as search does.
            page.artist.image = page
                .artist
                .banner
                .as_deref()
                .and_then(ytbrowse::square_from_banner);
        }
        self.caches().yt_artists.put(key, page.clone());
        Ok(page)
    }

    async fn sc_artist(&self, id: &str) -> Result<(Profile, Vec<SearchResult>), SearchError> {
        let key = format!("sc:{id}");
        let gate = self.caches().gate(&key);
        let _held = gate.lock().await;
        if let Some(p) = self.caches().sc_artists.get(&key) {
            return Ok(p);
        }
        let html = self
            .web(sc_page(&format!("{id}/popular-tracks")))
            .await
            .map_err(|e| failed("SoundCloud didn't load the profile", format!("{e:#}")))?;
        let profile = scpages::profile(&html).ok_or_else(|| {
            SearchError::Failed("SoundCloud's page had no profile Murmur could read".into())
        })?;
        let popular: Vec<SearchResult> = scpages::entries(&html)
            .iter()
            .filter_map(|e| e.track())
            .collect();
        self.caches().profiles.put(id.to_string(), profile.clone());
        let r = (profile, popular);
        self.caches().sc_artists.put(key, r.clone());
        Ok(r)
    }

    /// Profiles for these SoundCloud accounts, fetched at once. An account
    /// whose page fails is left out.
    async fn sc_profiles(&self, ids: Vec<String>) -> Vec<ArtistRef> {
        let found: Vec<(usize, Option<Profile>)> = stream::iter(ids.into_iter().enumerate())
            .map(|(i, id)| async move {
                if let Some(p) = self.caches().profiles.get(&id) {
                    return (i, Some(p));
                }
                let p = match self.web(sc_page(&id)).await {
                    Ok(html) => scpages::profile(&html),
                    Err(e) => {
                        tracing::debug!("SoundCloud profile {id}: {e:#}");
                        None
                    }
                };
                if let Some(p) = &p {
                    self.caches().profiles.put(id, p.clone());
                }
                (i, p)
            })
            .buffer_unordered(AT_ONCE)
            .collect()
            .await;
        let mut found = found;
        found.sort_by_key(|(i, _)| *i);
        found
            .into_iter()
            .filter_map(|(_, p)| p.map(|p| p.as_ref()))
            .collect()
    }

    // ----- Discography ---------------------------------------------------

    pub async fn discography(&self, site: Site, raw_id: &str) -> Result<Discography, SearchError> {
        let id = artist_id(site, raw_id)?;
        let key = format!("{site:?}:{id}");
        if let Some(d) = self.caches().discographies.get(&key) {
            return Ok(d);
        }
        let d = match site {
            Site::Youtube => self.yt_discography(&id).await?,
            Site::Soundcloud => self.sc_discography(&id).await?,
        };
        // A short SoundCloud list is asked for again next time.
        if site == Site::Youtube || d.notice.is_none() {
            self.caches().discographies.put(key, d.clone());
        }
        Ok(d)
    }

    async fn yt_discography(&self, id: &str) -> Result<Discography, SearchError> {
        let page = self.yt_artist(id).await?;
        let full = |more: Option<More>, kind: ReleaseKind| async move {
            let more = more?;
            Some(
                self.yt_browse(&more.browse_id, Some(&more.params))
                    .await
                    .map(|v| ytbrowse::parse_discography(&v, kind)),
            )
        };
        let (albums, singles) = tokio::join!(
            full(page.albums_more.clone(), ReleaseKind::Album),
            full(page.singles_more.clone(), ReleaseKind::Single),
        );
        let mut notice = None;
        let mut pick =
            |full: Option<anyhow::Result<Vec<ReleaseRef>>>, preview: Vec<ReleaseRef>| match full {
                Some(Ok(list)) if !list.is_empty() => list,
                Some(Err(e)) => {
                    tracing::warn!("YouTube Music discography list failed: {e:#}");
                    notice = Some(
                        "Only the newest releases could be loaded from YouTube Music.".to_string(),
                    );
                    preview
                }
                _ => preview,
            };
        let mut releases = pick(albums, page.albums.clone());
        for s in pick(singles, page.singles.clone()) {
            if !releases.iter().any(|r| r.id == s.id) {
                releases.push(s);
            }
        }
        newest_first(&mut releases);
        Ok(Discography { releases, notice })
    }

    async fn sc_discography(&self, id: &str) -> Result<Discography, SearchError> {
        // The page's plain-HTML list holds only the first few albums, so the
        // full list comes from yt-dlp's flat listing; the page fills in years.
        let listing = async {
            if let Some(p) = self.inner.backend.yt_dlp_problem() {
                anyhow::bail!(p);
            }
            self.inner
                .backend
                .sc_listing(ytdlp::listing_args(
                    &sc_page(&format!("{id}/albums")),
                    MAX_SETS,
                ))
                .await
        };
        let (html, listing) = tokio::join!(self.web(sc_page(&format!("{id}/albums"))), listing);
        let shown: Vec<scpages::Entry> = match (&html, &listing) {
            (Err(e), Err(listed)) => {
                tracing::warn!("SoundCloud albums failed: {e:#}; listing: {listed:#}");
                return Err(SearchError::Failed(
                    "SoundCloud didn't load the albums. Check your connection or VPN, then try again."
                        .into(),
                ));
            }
            (Ok(h), _) => scpages::entries(h),
            _ => Vec::new(),
        };
        if let Err(e) = &listing {
            tracing::warn!("SoundCloud album listing failed: {e:#}");
        }
        let mut entries: Vec<(String, scpages::Entry)> = Vec::new();
        for (rid, title) in listing.as_ref().map(scpages::flat_sets).unwrap_or_default() {
            let year = shown
                .iter()
                .find(|e| e.release_id().as_deref() == Some(&rid))
                .and_then(|e| e.year);
            entries.push((
                rid.clone(),
                scpages::Entry {
                    path: format!("/{rid}"),
                    title,
                    by_name: None,
                    by_path: None,
                    year,
                    date: None,
                    duration: None,
                },
            ));
        }
        for e in shown {
            if let Some(rid) = e.release_id() {
                if !entries.iter().any(|(r, _)| *r == rid) {
                    entries.push((rid, e));
                }
            }
        }
        entries.truncate(MAX_SETS);
        // Each album's own page has its cover, type and release year.
        let ids: Vec<String> = entries.iter().map(|(rid, _)| rid.clone()).collect();
        let infos: Vec<(usize, Option<SetInfo>)> = stream::iter(ids.into_iter().enumerate())
            .map(|(i, rid)| async move { (i, self.sc_set(&rid).await.ok()) })
            .buffer_unordered(AT_ONCE)
            .collect()
            .await;
        let mut infos = infos;
        infos.sort_by_key(|(i, _)| *i);
        let mut releases: Vec<ReleaseRef> = entries
            .into_iter()
            .zip(infos)
            .map(|((rid, e), (_, info))| ReleaseRef {
                site: Site::Soundcloud,
                id: rid,
                title: e.title.clone(),
                kind: info
                    .as_ref()
                    .and_then(|i| i.kind)
                    .unwrap_or(ReleaseKind::Album),
                year: info.as_ref().and_then(|i| i.year).or(e.year),
                cover_url: info.and_then(|i| i.cover_url),
                artist: None,
            })
            .collect();
        newest_first(&mut releases);
        Ok(Discography {
            releases,
            notice: listing
                .is_err()
                .then(|| "Only some albums could be loaded from SoundCloud.".to_string()),
        })
    }

    pub(crate) async fn sc_set(&self, rid: &str) -> Result<SetInfo, SearchError> {
        if let Some(s) = self.caches().sets.get(rid) {
            return Ok(s);
        }
        let html = self
            .web(sc_page(rid))
            .await
            .map_err(|e| failed("SoundCloud didn't load the album", format!("{e:#}")))?;
        let info = scpages::set_info(&html).ok_or_else(|| {
            SearchError::Failed("SoundCloud's page had no album Murmur could read".into())
        })?;
        self.caches().sets.put(rid.to_string(), info.clone());
        Ok(info)
    }

    // ----- Related artists -----------------------------------------------

    pub async fn related(&self, site: Site, raw_id: &str) -> Result<Vec<ArtistRef>, SearchError> {
        let id = artist_id(site, raw_id)?;
        match site {
            Site::Youtube => Ok(self.yt_artist(&id).await?.related),
            Site::Soundcloud => {
                if let Some(r) = self.caches().related.get(&id) {
                    return Ok(r);
                }
                let r = self.sc_related(&id).await?;
                self.caches().related.put(id, r.clone());
                Ok(r)
            }
        }
    }

    /// The accounts behind what SoundCloud recommends next to the artist's
    /// most played track (or newest, for accounts with no popular list).
    async fn sc_related(&self, id: &str) -> Result<Vec<ArtistRef>, SearchError> {
        let (_, popular) = self.sc_artist(id).await?;
        let seed = match popular.first() {
            Some(t) => t.url.clone(),
            None => {
                let html = self
                    .web(sc_page(&format!("{id}/tracks")))
                    .await
                    .map_err(|e| failed("SoundCloud didn't load the tracks", format!("{e:#}")))?;
                match scpages::entries(&html).iter().find_map(|e| e.track()) {
                    Some(t) => t.url,
                    None => return Ok(Vec::new()),
                }
            }
        };
        // The seed is a cleaned song link, so its path is "/name/track".
        let path = seed.trim_start_matches("https://soundcloud.com/");
        let html = self
            .web(sc_page(&format!("{path}/recommended")))
            .await
            .map_err(|e| {
                failed(
                    "SoundCloud didn't load its recommendations",
                    format!("{e:#}"),
                )
            })?;
        let mut ids: Vec<String> = Vec::new();
        for e in scpages::entries(&html) {
            let Some(k) = e.by_path.as_deref().and_then(scpages::artist_key) else {
                continue;
            };
            if k.id != id && !ids.contains(&k.id) {
                ids.push(k.id);
            }
        }
        ids.truncate(MAX_RELATED);
        Ok(self.sc_profiles(ids).await)
    }

    // ----- Song art (SoundCloud) -----------------------------------------

    /// A SoundCloud song's art. Its lists (popular, all uploads) don't carry
    /// any, so the UI asks for each song as it comes into view; SoundCloud's
    /// public oEmbed answer names the picture.
    /// `clean` is a cleaned SoundCloud song link (the route checks).
    pub async fn sc_cover(&self, clean: &CleanUrl) -> Result<Option<String>, SearchError> {
        let lock = || {
            self.caches()
                .sc_covers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
        };
        if let Some(c) = lock().get(&clean.url) {
            return Ok(c.clone());
        }
        // One ask per song at a time, and only a few songs at once.
        let gate = self.caches().gate(&format!("cover:{}", clean.url));
        let _one = gate.lock().await;
        if let Some(c) = lock().get(&clean.url) {
            return Ok(c.clone());
        }
        let _slot = self.caches().cover_slots.acquire().await;
        let oembed = url::Url::parse_with_params(
            "https://soundcloud.com/oembed",
            &[("format", "json"), ("url", clean.url.as_str())],
        )
        .map_err(|e| failed("couldn't build the art request", e.to_string()))?;
        let mut tried = 0;
        let cover = loop {
            tried += 1;
            match self.web(oembed.to_string()).await {
                Ok(body) => {
                    break serde_json::from_str::<serde_json::Value>(&body)
                        .ok()
                        .and_then(|v| v.get("thumbnail_url")?.as_str().map(str::to_string))
                        .filter(|u| is_sc_art(u));
                }
                // A song that's gone has no art.
                Err(e) if e.to_string().contains("404") => break None,
                // A refusal (403, 429) or an error can be a busy moment: wait
                // and ask again. Only a refusal that holds is "no art", and
                // anything else isn't remembered.
                Err(e) if tried < COVER_TRIES => {
                    tracing::debug!("song art: {e:#}; asking again");
                    tokio::time::sleep(Duration::from_millis(500 * u64::from(tried))).await;
                }
                Err(e) if e.to_string().contains("403") => break None,
                Err(e) => return Err(failed("SoundCloud didn't send the art", format!("{e:#}"))),
            }
        };
        // A song with no art of its own shows its uploader's picture, as
        // SoundCloud's own pages do. That picture isn't kept as the song's
        // cover: it only stands in for it.
        if cover.is_none() {
            let owner = clean
                .url
                .strip_prefix("https://soundcloud.com/")
                .and_then(|r| r.split('/').next())
                .filter(|o| !o.is_empty());
            if let Some(owner) = owner {
                match self.artist(Site::Soundcloud, owner).await {
                    Ok(a) => {
                        let image = a.image.filter(|u| is_sc_art(u));
                        let mut m = lock();
                        if m.len() >= SC_COVERS_MAX {
                            m.clear();
                        }
                        m.insert(clean.url.clone(), image.clone());
                        return Ok(image);
                    }
                    Err(e) => tracing::debug!("uploader picture: {e:#}"),
                }
            }
        }
        // A library song with this link keeps the picture, so its cover is
        // known everywhere from now on without asking SoundCloud again.
        if let Some(art) = &cover {
            if let Err(e) = tracks::save_found_cover(&self.inner.db.conn(), &clean.url, art) {
                tracing::warn!("couldn't keep a song's art: {e}");
            }
        }
        let mut m = lock();
        if m.len() >= SC_COVERS_MAX {
            m.clear();
        }
        m.insert(clean.url.clone(), cover.clone());
        Ok(cover)
    }

    // ----- All uploads (SoundCloud) --------------------------------------

    pub async fn artist_tracks(
        &self,
        site: Site,
        raw_id: &str,
    ) -> Result<Vec<SearchResult>, SearchError> {
        let id = artist_id(site, raw_id)?;
        if site == Site::Youtube {
            return Ok(Vec::new());
        }
        let uploads = self.sc_uploads(&id).await?;
        // Lengths aren't in the listing; the popular list has some.
        let known: HashMap<String, f64> = self
            .caches()
            .sc_artists
            .get(&format!("sc:{id}"))
            .map(|(_, p)| {
                p.into_iter()
                    .filter_map(|t| Some((t.url, t.duration?)))
                    .collect()
            })
            .unwrap_or_default();
        let mut tracks: Vec<SearchResult> = uploads
            .into_iter()
            .map(|(_, mut t)| {
                t.duration = t.duration.or_else(|| known.get(&t.url).copied());
                t
            })
            .collect();
        self.mark(&mut tracks);
        Ok(tracks)
    }

    async fn sc_uploads(&self, id: &str) -> Result<Vec<(String, SearchResult)>, SearchError> {
        let key = id.to_string();
        let gate = self.caches().gate(&format!("uploads:{id}"));
        let _held = gate.lock().await;
        if let Some(u) = self.caches().uploads.get(&key) {
            return Ok(u);
        }
        let backend = &self.inner.backend;
        if let Some(p) = backend.yt_dlp_problem() {
            return Err(SearchError::ToolMissing(p));
        }
        let v = backend
            .sc_listing(ytdlp::listing_args(
                &sc_page(&format!("{id}/tracks")),
                MAX_UPLOADS,
            ))
            .await
            .map_err(|e| {
                // yt-dlp's words are for the log, not the page.
                tracing::warn!("SoundCloud track listing failed: {e:#}");
                SearchError::Failed(
                    "SoundCloud's track list didn't load. Check your connection or VPN, then try again."
                        .into(),
                )
            })?;
        let name = self.caches().profiles.get(id).map(|p| p.name);
        let mut list = scpages::flat_tracks(&v);
        for (_, t) in &mut list {
            if t.artist.is_none() {
                t.artist = name.clone();
            }
        }
        self.caches().uploads.put(key, list.clone());
        Ok(list)
    }

    // ----- Releases ------------------------------------------------------

    /// A release with each song that YouTube Music lists by its music video
    /// swapped for the song itself, where that can be confirmed.
    /// Song counts of the releases opened so far, by library song.
    pub fn release_counts(&self) -> Result<HashMap<i64, i64>, SearchError> {
        saved::counts(&self.inner.db)
            .map_err(|e| failed("Couldn't read the song counts", e.to_string()))
    }

    pub async fn release(&self, site: Site, raw_id: &str) -> Result<Release, SearchError> {
        let mut r = self.release_quick(site, raw_id).await?;
        if !r.videos_pending {
            return Ok(r);
        }
        let key = format!("{site:?}:{}", r.id);
        let gate = self.caches().gate(&format!("videos:{key}"));
        let _held = gate.lock().await;
        // Another request may have done it while this one waited.
        if let Some(kept) = self.caches().releases.get(&key) {
            r = kept;
        }
        let videos = self.caches().videos.get(&key).unwrap_or_default();
        let left = self.songs_for_videos(&mut r, videos).await;
        r.videos_pending = !left.is_empty();
        self.save(&key, &r, &left);
        self.caches().videos.put(key.clone(), left);
        self.caches().releases.put(key, r.clone());
        self.mark(&mut r.tracks);
        Ok(r)
    }

    /// A release as the site lists it, without the searches that swap music
    /// videos for songs: they take a request each, so a page shows first.
    pub async fn release_quick(&self, site: Site, raw_id: &str) -> Result<Release, SearchError> {
        // A SoundCloud song's own page is the one other thing a release page
        // may be named by.
        let id = match (site, release_id(site, raw_id)) {
            (_, Ok(id)) => id,
            (Site::Soundcloud, Err(e)) => {
                crate::pages::soundcloud_song_id(raw_id).map_err(|_| e)?
            }
            (_, Err(e)) => return Err(e.into()),
        };
        let key = format!("{site:?}:{id}");
        let mut r = match self
            .caches()
            .releases
            .get(&key)
            .or_else(|| self.saved(&key))
        {
            Some(r) => r,
            None => {
                let (r, videos) = self.read_release(site, &id).await?;
                self.save(&key, &r, &videos);
                self.caches().videos.put(key.clone(), videos);
                self.caches().releases.put(key.clone(), r.clone());
                r
            }
        };
        saved::note_count(&self.inner.db, &key, r.track_count);
        self.mark(&mut r.tracks);
        Ok(r)
    }

    /// A release page as its site has it now, with its songs that are
    /// still listed by their music video.
    pub(crate) async fn read_release(
        &self,
        site: Site,
        id: &str,
    ) -> Result<(Release, HashSet<String>), SearchError> {
        let r = match site {
            Site::Youtube => {
                let v = self
                    .yt_browse(id, None)
                    .await
                    .map_err(|e| failed("YouTube Music didn't load the album", format!("{e:#}")))?;
                let mut r = ytbrowse::parse_release(&v, id).ok_or_else(|| {
                    SearchError::Failed(
                        "YouTube Music's answer had no album Murmur could read".into(),
                    )
                })?;
                let videos = ytbrowse::music_video_ids(&v);
                r.videos_pending = r.tracks.iter().any(|t| videos.contains(&t.source_id));
                return Ok((r, videos));
            }
            Site::Soundcloud if id.split('/').nth(1) == Some("sets") => self.sc_release(id).await?,
            Site::Soundcloud => self.sc_song_release(id).await?,
        };
        Ok((r, HashSet::new()))
    }

    /// The copy of a release page kept on disk, put back in memory. An old
    /// one is given all the same, and read again behind it.
    fn saved(&self, key: &str) -> Option<Release> {
        let (kept, age) = saved::get(&self.inner.db, key)?;
        self.caches().videos.put(key.to_string(), kept.videos);
        self.caches()
            .releases
            .put(key.to_string(), kept.release.clone());
        if age > saved::FRESH_FOR {
            let (me, key) = (self.clone(), key.to_string());
            let (site, id) = (kept.release.site, kept.release.id.clone());
            tokio::spawn(async move { me.read_again(site, &id, &key).await });
        }
        Some(kept.release)
    }

    /// Replaces a saved page with the site's page of today, unless that one
    /// is worse: not readable, or with videos that couldn't be looked up.
    async fn read_again(&self, site: Site, id: &str, key: &str) {
        let Ok((mut r, videos)) = self.read_release(site, id).await else {
            return;
        };
        let left = if r.videos_pending {
            self.songs_for_videos(&mut r, videos).await
        } else {
            HashSet::new()
        };
        if !left.is_empty() {
            return;
        }
        r.videos_pending = false;
        self.save(key, &r, &left);
        saved::note_count(&self.inner.db, key, r.track_count);
        self.caches().videos.put(key.to_string(), left);
        self.caches().releases.put(key.to_string(), r);
    }

    /// Keeps an album on disk, when every one of its songs was read. A
    /// song's own page isn't kept: its counts would go stale.
    fn save(&self, key: &str, r: &Release, videos: &HashSet<String>) {
        if r.kind.is_some() && !r.tracks.is_empty() && r.tracks.len() >= r.track_count {
            saved::put(&self.inner.db, key, r, videos);
        }
    }

    /// YouTube Music lists an album's songs that have a music video by the
    /// video. Each is swapped for the song itself, found in YouTube Music's
    /// Songs search, only when the site puts that song on this same album
    /// under the same title; otherwise the video stays. Gives the videos
    /// whose search didn't answer, to be tried again another time.
    async fn songs_for_videos(&self, r: &mut Release, videos: HashSet<String>) -> HashSet<String> {
        let key = |s: &str| s.trim().to_lowercase();
        let album = r.id.clone();
        let wanted: Vec<(usize, String)> = r
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| videos.contains(&t.source_id))
            .map(|(i, t)| {
                let q = match &t.artist {
                    Some(a) => format!("{a} {}", t.title),
                    None => t.title.clone(),
                };
                (i, q)
            })
            .collect();
        let found: Vec<(usize, Result<Option<SearchResult>, ()>)> = stream::iter(wanted)
            .map(|(i, q)| {
                let title = key(&r.tracks[i].title);
                let album = album.clone();
                async move {
                    // Refused a moment ago: don't keep asking.
                    if self.yt_refused() {
                        return (i, Err(()));
                    }
                    let song = self
                        .inner
                        .backend
                        .ytmusic(&q, ytmusic::Filter::Songs)
                        .await
                        .inspect_err(|e| {
                            self.note_refusal(e);
                            tracing::debug!("couldn't look for an album video's song: {e:#}");
                        })
                        .map_err(|_| ())
                        .map(|v| {
                            ytmusic::parse(&v, 10).into_iter().find(|s| {
                                key(&s.title) == title
                                    && s.release_page
                                        .as_ref()
                                        .is_some_and(|p| p.site == Site::Youtube && p.id == album)
                            })
                        });
                    (i, song)
                }
            })
            .buffer_unordered(3)
            .collect()
            .await;
        let mut left = HashSet::new();
        for (i, song) in found {
            let t = &mut r.tracks[i];
            match song {
                Ok(Some(song)) => {
                    t.url = song.url;
                    t.source_id = song.source_id;
                    if t.duration.is_none() {
                        t.duration = song.duration;
                    }
                }
                Ok(None) => {}
                Err(()) => {
                    left.insert(t.source_id.clone());
                }
            }
        }
        left
    }

    /// Most releases one `/api/search/years` call reads.
    pub const MAX_YEARS: usize = 25;

    /// The year of each YouTube Music release, from its own page (cached
    /// like any release page), for the year on song rows. A page
    /// that doesn't load, or doesn't say, gives no year; nothing is guessed.
    pub async fn release_years(&self, ids: &[String]) -> HashMap<String, Option<u16>> {
        let mut seen: Vec<&String> = Vec::new();
        for i in ids {
            if !seen.contains(&i) && seen.len() < Self::MAX_YEARS {
                seen.push(i);
            }
        }
        stream::iter(seen.into_iter().cloned())
            .map(|id| async move {
                let year = self
                    .release_quick(Site::Youtube, &id)
                    .await
                    .ok()
                    .and_then(|r| r.year);
                (id, year)
            })
            .buffer_unordered(3)
            .collect()
            .await
    }

    pub(crate) async fn sc_release(&self, id: &str) -> Result<Release, SearchError> {
        let info = self.sc_set(id).await?;
        let known: HashMap<&str, &SearchResult> =
            info.known.iter().map(|(i, t)| (i.as_str(), t)).collect();
        // The rest of the tracks are matched to the user's uploads by ID.
        let owner = id.split('/').next().unwrap_or("");
        let uploads = if info
            .track_ids
            .iter()
            .all(|i| known.contains_key(i.as_str()))
        {
            Vec::new()
        } else {
            match self.sc_uploads(owner).await {
                Ok(u) => u,
                Err(e) => {
                    tracing::warn!("couldn't list {owner}'s uploads for an album: {e}");
                    Vec::new()
                }
            }
        };
        let uploaded: HashMap<&str, &SearchResult> =
            uploads.iter().map(|(i, t)| (i.as_str(), t)).collect();
        let mut tracks = Vec::new();
        for tid in &info.track_ids {
            let Some(t) = known
                .get(tid.as_str())
                .or_else(|| uploaded.get(tid.as_str()))
            else {
                continue;
            };
            let mut t = (*t).clone();
            t.album = Some(info.title.clone());
            t.track_number = Some(tracks.len() as u32 + 1);
            t.cover_url = t.cover_url.or_else(|| info.cover_url.clone());
            if t.artist.is_none() {
                t.artist = info.artist.clone();
            }
            tracks.push(t);
        }
        Ok(Release {
            videos_pending: false,
            site: Site::Soundcloud,
            id: id.to_string(),
            title: info.title.clone(),
            kind: info.kind,
            year: info.year,
            artist: info.artist.clone(),
            artist_page: info.artist_page.clone().or_else(|| {
                Some(ArtistKey {
                    site: Site::Soundcloud,
                    id: artist_id(Site::Soundcloud, owner).ok()?,
                })
            }),
            cover_url: info.cover_url.clone(),
            track_count: info.track_ids.len().max(tracks.len()),
            tracks,
            link: release_link(Site::Soundcloud, id),
            stats: None,
            description: None,
        })
    }
}
