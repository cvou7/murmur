//! Community playlists: playlist search on YouTube Music and
//! SoundCloud, and a playlist's page, its songs read page by page.
//!
//! - YouTube Music: the "Community playlists" and "Featured playlists"
//!   search filters, and the playlist's browse page (`VL<id>`) with its
//!   continuation pages of songs.
//! - SoundCloud: the plain-HTML "Search for Playlists" page, each set's own
//!   page (sets that are albums, EPs or singles belong to album search), and
//!   for songs the set page doesn't describe, yt-dlp's details by song ID
//!   (no audio is read).

use std::collections::HashMap;

use futures_util::stream::{self, StreamExt};
use serde::Serialize;

use crate::browse::Kept;
use crate::pages::{
    playlist_id, playlist_link, release_id, ArtistKey, PlaylistRef, Site, WebPlaylist,
};
use crate::paging::{Next, MAX_ITEMS};
use crate::scpages::{self, SetInfo};
use crate::{query, ytbrowse, ytdlp, ytmusic, Paged, Search, SearchError, SearchResult};

/// Sets read from one SoundCloud playlist search (each needs its own page).
const MAX_SEARCH_SETS: usize = 12;
const AT_ONCE: usize = 6;
/// Songs returned per playlist page.
pub const PLAYLIST_PAGE: usize = 100;
/// SoundCloud songs looked up with yt-dlp at once.
const SC_DETAILS_BATCH: usize = 20;
/// Most songs one playlist page gathers.
const MAX_PLAYLIST: usize = 5000;

#[derive(Debug, Clone, Serialize)]
pub struct PlaylistResults {
    pub site: Site,
    pub query: String,
    pub results: Vec<PlaylistRef>,
    pub offset: usize,
    pub more: bool,
}

/// A playlist's header and the songs read so far.
#[derive(Debug, Clone)]
pub(crate) struct OpenPlaylist {
    head: WebPlaylist,
    songs: Paged<SearchResult>,
    /// SoundCloud: every song ID in order, to look up the rest.
    sc_ids: Vec<String>,
    /// SoundCloud: songs the set page described, by ID.
    sc_known: HashMap<String, SearchResult>,
}

pub(crate) struct PlaylistCaches {
    pub searches: Kept<Paged<PlaylistRef>>,
    pub open: Kept<OpenPlaylist>,
}

impl PlaylistCaches {
    pub(crate) fn new() -> Self {
        PlaylistCaches {
            searches: Kept::new(),
            open: Kept::new(),
        }
    }
}

fn failed(what: &str, e: impl std::fmt::Display) -> SearchError {
    SearchError::Failed(format!("{what}: {e}"))
}

impl Search {
    // ----- Playlist search -----------------------------------------------

    pub async fn search_playlists(
        &self,
        site: Site,
        raw: &str,
        offset: usize,
    ) -> Result<PlaylistResults, SearchError> {
        let q = query::normalize(raw)?;
        let offset = offset.min(MAX_ITEMS);
        let key = format!("{site:?}:{}", q.to_lowercase());
        let gate = self.inner.pages.gate(&format!("playlists:{key}"));
        let _held = gate.lock().await;
        let caches = &self.inner.playlists;
        let mut paged = match caches.searches.get(&key) {
            Some(p) => p,
            None => match site {
                Site::Youtube => self.yt_playlist_search(&q).await?,
                Site::Soundcloud => self.sc_playlist_search(&q).await?,
            },
        };
        let page = self.inner.limit;
        let mut failed_more = None;
        while paged.items.len() < offset + page && paged.next.has_more() {
            let Next::Token(t) = &paged.next else { break };
            match self.inner.backend.ytmusic_more(t).await {
                Ok(v) => {
                    let before = paged.items.len();
                    for r in ytbrowse::parse_playlist_search(&v) {
                        if !paged.items.iter().any(|o| o.id == r.id) {
                            paged.items.push(r);
                        }
                    }
                    paged.next = if paged.items.len() == before || paged.items.len() >= MAX_ITEMS {
                        Next::Done
                    } else {
                        crate::paging::continuation(&v)
                    };
                }
                Err(e) => {
                    failed_more = Some(failed(
                        "YouTube Music didn't load more playlists",
                        format!("{e:#}"),
                    ));
                    break;
                }
            }
        }
        caches.searches.put(key, paged.clone());
        if let Some(e) = failed_more {
            if offset >= paged.items.len() {
                return Err(e);
            }
        }
        let end = (offset + page).min(paged.items.len());
        Ok(PlaylistResults {
            site,
            query: q,
            results: paged
                .items
                .get(offset..end)
                .map(<[_]>::to_vec)
                .unwrap_or_default(),
            offset,
            more: end < paged.items.len() || paged.next.has_more(),
        })
    }

    /// YouTube Music's own playlists first (one page of them), then people's.
    async fn yt_playlist_search(&self, q: &str) -> Result<Paged<PlaylistRef>, SearchError> {
        let backend = &self.inner.backend;
        let (featured, community) = tokio::join!(
            backend.ytmusic(q, ytmusic::Filter::FeaturedPlaylists),
            backend.ytmusic(q, ytmusic::Filter::CommunityPlaylists),
        );
        let community = community
            .map_err(|e| failed("YouTube Music playlist search failed", format!("{e:#}")))?;
        let mut items: Vec<PlaylistRef> = match featured {
            Ok(v) => ytbrowse::parse_playlist_search(&v),
            Err(e) => {
                tracing::info!("YouTube Music's own playlists weren't searched: {e:#}");
                Vec::new()
            }
        };
        for r in ytbrowse::parse_playlist_search(&community) {
            if !items.iter().any(|o| o.id == r.id) {
                items.push(r);
            }
        }
        Ok(Paged {
            items,
            next: crate::paging::continuation(&community),
            notice: None,
        })
    }

    /// SoundCloud's playlist search lists sets in plain HTML (one page of
    /// them); each set's own page says what it is and shows its cover.
    async fn sc_playlist_search(&self, q: &str) -> Result<Paged<PlaylistRef>, SearchError> {
        let sets = self.sc_search_sets(q).await?;
        let items = sets
            .into_iter()
            .filter(|(_, _, info)| info.as_ref().is_none_or(|i| i.playlist))
            .filter_map(|(rid, title, info)| {
                Some(PlaylistRef {
                    site: Site::Soundcloud,
                    id: playlist_id(Site::Soundcloud, &rid).ok()?,
                    title: info
                        .as_ref()
                        .map(|i| i.title.clone())
                        .filter(|t| !t.is_empty())
                        .unwrap_or(title),
                    owner: info.as_ref().and_then(|i| i.artist.clone()),
                    subtitle: info.as_ref().map(|i| match i.track_ids.len() {
                        1 => "1 song".to_string(),
                        n => format!("{n} songs"),
                    }),
                    cover_url: info.as_ref().and_then(|i| i.cover_url.clone()).or_else(|| {
                        info.as_ref()
                            .and_then(|i| i.known.first())
                            .and_then(|(_, t)| t.cover_url.clone())
                    }),
                    featured: false,
                })
            })
            .collect();
        Ok(Paged {
            items,
            next: Next::Done,
            notice: None,
        })
    }

    /// The sets SoundCloud's search page lists for these words, each with
    /// what its own page says (None when that page didn't load).
    pub(crate) async fn sc_search_sets(
        &self,
        q: &str,
    ) -> Result<Vec<(String, String, Option<SetInfo>)>, SearchError> {
        let url = format!(
            "https://soundcloud.com/search/sets?q={}",
            url::form_urlencoded::byte_serialize(q.as_bytes()).collect::<String>()
        );
        let html = self
            .inner
            .backend
            .web_page(url)
            .await
            .map_err(|e| failed("SoundCloud search failed", format!("{e:#}")))?;
        let mut found = scpages::search_sets(&html);
        found.truncate(MAX_SEARCH_SETS);
        let ids: Vec<String> = found.iter().map(|(rid, _)| rid.clone()).collect();
        let mut infos: Vec<(usize, Option<SetInfo>)> = stream::iter(ids.into_iter().enumerate())
            .map(|(i, rid)| async move { (i, self.sc_set_info(&rid).await.ok()) })
            .buffer_unordered(AT_ONCE)
            .collect()
            .await;
        infos.sort_by_key(|(i, _)| *i);
        Ok(found
            .into_iter()
            .zip(infos)
            .map(|((rid, title), (_, info))| (rid, title, info))
            .collect())
    }

    // ----- A playlist's page ---------------------------------------------

    /// A community playlist: its header and the songs from `offset` on (a
    /// page of them), reading more from the site as needed.
    pub async fn playlist(
        &self,
        site: Site,
        raw_id: &str,
        offset: usize,
    ) -> Result<WebPlaylist, SearchError> {
        let id = playlist_id(site, raw_id)?;
        let key = format!("{site:?}:{id}");
        let gate = self.inner.pages.gate(&format!("playlist:{key}"));
        let _held = gate.lock().await;
        let caches = &self.inner.playlists;
        let mut open = match caches.open.get(&key) {
            Some(o) => o,
            None => match site {
                Site::Youtube => self.yt_playlist(&id).await?,
                Site::Soundcloud => self.sc_playlist(&id).await?,
            },
        };
        let offset = offset.min(MAX_PLAYLIST);
        let mut failed_more = None;
        // SoundCloud songs past the ones its page names take seconds to look
        // up, a batch at a time, so what's there is given at once.
        let want = match site {
            Site::Youtube => offset + PLAYLIST_PAGE,
            Site::Soundcloud => offset + 1,
        };
        while open.songs.items.len() < want && open.songs.next.has_more() {
            let got = match (site, &open.songs.next) {
                (Site::Youtube, Next::Token(t)) => {
                    match self.inner.backend.ytmusic_browse_more(t).await {
                        Ok(v) => Ok((
                            ytbrowse::parse_playlist_songs(&v),
                            ytbrowse::playlist_continuation(&v),
                        )),
                        Err(e) => Err(failed(
                            "YouTube Music didn't load more songs",
                            format!("{e:#}"),
                        )),
                    }
                }
                (Site::Soundcloud, Next::Count(done)) => self.sc_more(&open, *done).await,
                _ => Ok((Vec::new(), Next::Done)),
            };
            match got {
                Ok((items, next)) => {
                    let before = open.songs.items.len();
                    let mut seen = 0;
                    for r in items {
                        seen += 1;
                        // The same song can be on a playlist twice; it's shown twice.
                        if open.songs.items.len() < MAX_PLAYLIST {
                            open.songs.items.push(r);
                        }
                    }
                    let stalled = seen == 0 && open.songs.items.len() == before;
                    open.songs.next = if stalled && site == Site::Youtube {
                        Next::Done
                    } else {
                        next
                    };
                }
                Err(e) => {
                    failed_more = Some(e);
                    break;
                }
            }
        }
        caches.open.put(key, open.clone());
        if let Some(e) = failed_more {
            if offset >= open.songs.items.len() {
                return Err(e);
            }
        }
        let end = (offset + PLAYLIST_PAGE).min(open.songs.items.len());
        let mut tracks = open
            .songs
            .items
            .get(offset..end)
            .map(<[_]>::to_vec)
            .unwrap_or_default();
        self.mark(&mut tracks);
        Ok(WebPlaylist {
            tracks,
            more: end < open.songs.items.len() || open.songs.next.has_more(),
            ..open.head
        })
    }

    async fn yt_playlist(&self, id: &str) -> Result<OpenPlaylist, SearchError> {
        let v = self
            .inner
            .backend
            .ytmusic_browse(ytbrowse::browse_body(&format!("VL{id}"), None))
            .await
            .map_err(|e| failed("YouTube Music didn't load the playlist", format!("{e:#}")))?;
        let mut head = ytbrowse::parse_playlist(&v, id).ok_or_else(|| {
            SearchError::Failed("YouTube Music's answer had no playlist Murmur could read".into())
        })?;
        let items = std::mem::take(&mut head.tracks);
        Ok(OpenPlaylist {
            head,
            songs: Paged {
                items,
                next: ytbrowse::playlist_continuation(&v),
                notice: None,
            },
            sc_ids: Vec::new(),
            sc_known: HashMap::new(),
        })
    }

    async fn sc_playlist(&self, id: &str) -> Result<OpenPlaylist, SearchError> {
        let info = self.sc_set_info(id).await?;
        let owner = id.split('/').next().unwrap_or("");
        let known: HashMap<String, SearchResult> = info.known.iter().cloned().collect();
        let head = WebPlaylist {
            site: Site::Soundcloud,
            id: id.to_string(),
            title: info.title.clone(),
            owner: info.artist.clone(),
            owner_page: info.artist_page.clone().or_else(|| {
                Some(ArtistKey {
                    site: Site::Soundcloud,
                    id: crate::pages::artist_id(Site::Soundcloud, owner).ok()?,
                })
            }),
            description: info.description.clone(),
            cover_url: info.cover_url.clone(),
            tracks: Vec::new(),
            track_count: Some(info.track_ids.len()),
            more: false,
            link: playlist_link(Site::Soundcloud, id),
        };
        let mut open = OpenPlaylist {
            head,
            songs: Paged {
                items: Vec::new(),
                next: if info.track_ids.is_empty() {
                    Next::Done
                } else {
                    Next::Count(0)
                },
                notice: None,
            },
            sc_ids: info.track_ids.clone(),
            sc_known: known,
        };
        // The songs the page described come at once, without yt-dlp.
        let (first, next) = self.sc_take_known(&open, 0);
        open.songs.items = first;
        open.songs.next = next;
        Ok(open)
    }

    /// The songs from position `done` on that the set page described, up to
    /// the first one it didn't.
    fn sc_take_known(&self, open: &OpenPlaylist, done: usize) -> (Vec<SearchResult>, Next) {
        let mut out = Vec::new();
        let mut at = done;
        while let Some(tid) = open.sc_ids.get(at) {
            let Some(t) = open.sc_known.get(tid) else {
                break;
            };
            out.push(t.clone());
            at += 1;
        }
        let next = if at < open.sc_ids.len() {
            Next::Count(at)
        } else {
            Next::Done
        };
        (out, next)
    }

    /// The next SoundCloud songs from position `done`: described ones as they
    /// are, the rest looked up with yt-dlp in one batch. Songs SoundCloud no
    /// longer has are left out.
    async fn sc_more(
        &self,
        open: &OpenPlaylist,
        done: usize,
    ) -> Result<(Vec<SearchResult>, Next), SearchError> {
        let (known, next) = self.sc_take_known(open, done);
        if !known.is_empty() {
            return Ok((known, next));
        }
        let end = (done + SC_DETAILS_BATCH).min(open.sc_ids.len());
        let ids: Vec<String> = open.sc_ids[done..end].to_vec();
        if let Some(p) = self.inner.backend.yt_dlp_problem() {
            return Err(SearchError::ToolMissing(p));
        }
        let v = self
            .inner
            .backend
            .yt_dlp(ytdlp::sc_details_args(&ids))
            .await
            .map_err(|e| failed("SoundCloud didn't load more songs", format!("{e:#}")))?;
        let found: HashMap<String, SearchResult> = v
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(ytdlp::parse_sc_details)
            .map(|t| (t.source_id.clone(), t))
            .collect();
        let items = ids.iter().filter_map(|i| found.get(i).cloned()).collect();
        let next = if end < open.sc_ids.len() {
            Next::Count(end)
        } else {
            Next::Done
        };
        Ok((items, next))
    }

    pub(crate) async fn sc_set_info(&self, rid: &str) -> Result<SetInfo, SearchError> {
        let rid = release_id(Site::Soundcloud, rid)?;
        self.sc_set(&rid).await
    }
}
