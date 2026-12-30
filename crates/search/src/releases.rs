//! Which release a library song is on, read from the song's own page on its
//! site (source-accurate, never guessed):
//!
//! - YouTube Music: the album its player shows for that exact song (the
//!   `next` answer), then that album's own page for its type (Album, EP,
//!   Single).
//! - SoundCloud: the track's "Appears in albums" list, then each album's
//!   page for its type.
//!
//! Nothing is matched by names. A song its site puts on no release (a music
//! video, a loose upload) gets none, and so does one SoundCloud lists on
//! albums with different names: there's no telling which is meant.
//!
//! Library songs are looked up slowly in the background. A song with no
//! album gets the release's title; an album it already has is never changed.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use murmur_core::names;
use murmur_core::source_url::{self, Site as LinkSite};
use murmur_core::tracks::{self, FoundRelease};
use serde_json::{json, Value};

use crate::pages::{page_for_link, Page, Release, ReleaseKind, Site};
use crate::SearchResult;
use crate::{ytmusic, Search, SearchError};

pub const NEXT: &str = "https://music.youtube.com/youtubei/v1/next?prettyPrint=false";

/// A song whose site said it's on no release is asked again after this long.
const RETRY_DAYS: u32 = 30;
/// Songs read per batch.
const BATCH: usize = 20;
/// The wait between two songs, so the sites are asked slowly.
/// Each song is two requests to YouTube; closer than this, it starts
/// asking to "confirm you're not a bot".
const GAP: Duration = Duration::from_secs(4);
/// How often the library is checked for songs not looked up yet.
const EVERY: Duration = Duration::from_secs(2 * 60);
/// A song whose lookup failed (the site didn't answer) waits this long.
const FAILED_WAIT: Duration = Duration::from_secs(6 * 60 * 60);
/// Most SoundCloud albums read for one track.
const MAX_SC_ALBUMS: usize = 3;

/// The body of a `next` request for one video. Only the checked video ID
/// comes from the song.
pub fn next_body(video_id: &str) -> Value {
    json!({
        "context": ytmusic::context(),
        "videoId": video_id,
        "isAudioOnly": true,
    })
}

/// The album YouTube Music's player shows for this song in a `next` answer:
/// its title and album ID. `None` for a music video (its line names views,
/// not an album) or a song that isn't in the answer.
pub fn ytm_album(v: &Value, video_id: &str) -> Option<(String, String)> {
    let mut rows = Vec::new();
    find_all(v, "playlistPanelVideoRenderer", &mut rows);
    let row = rows
        .into_iter()
        .find(|r| r.get("videoId").and_then(Value::as_str) == Some(video_id))?;
    let runs = ytmusic::at(row, &["longBylineText", "runs"])?.as_array()?;
    runs.iter().find_map(|r| {
        let b = ytmusic::at(r, &["navigationEndpoint", "browseEndpoint"])?;
        let page = ytmusic::at(
            b,
            &[
                "browseEndpointContextSupportedConfigs",
                "browseEndpointContextMusicConfig",
                "pageType",
            ],
        )
        .and_then(Value::as_str)
        .unwrap_or("");
        if !page.ends_with("_ALBUM") {
            return None;
        }
        let id = b.get("browseId").and_then(Value::as_str)?.to_string();
        let title = r.get("text").and_then(Value::as_str)?.trim().to_string();
        (!title.is_empty()).then_some((title, id))
    })
}

fn find_all<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                if k == key {
                    out.push(x);
                }
                find_all(x, key, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| find_all(x, key, out)),
        _ => {}
    }
}

/// When a SoundCloud track came out, from its page's data: its release
/// date, else when it was uploaded (the same rule search uses).
pub fn sc_track_date(html: &str) -> Option<String> {
    let h = crate::scpages::hydration(html);
    let sound = crate::scpages::hydrated(&h, "sound")?;
    ["release_date", "created_at"].iter().find_map(|k| {
        sound
            .get(*k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    })
}

fn kind_site(site: Site) -> &'static str {
    match site {
        Site::Youtube => "youtube",
        Site::Soundcloud => "soundcloud",
    }
}

/// The release date YouTube shows in a song's description ("Released on:
/// 2025-05-16", written by the label's distributor), from its watch page.
pub fn yt_released_on(html: &str) -> Option<String> {
    let i = html.find("Released on: ")? + "Released on: ".len();
    let d: String = html[i..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    (d.len() == 10).then_some(d)
}

/// What a SoundCloud song's page said, as read once.
#[derive(Debug, Clone)]
pub struct SongPage {
    pub info: Option<crate::scpages::TrackInfo>,
    pub track_id: Option<u64>,
    pub albums: Vec<String>,
}

/// What a song's own page says: the release it's on, and when it came out.
#[derive(Debug, Default)]
pub struct SongFacts {
    pub release: Option<FoundRelease>,
    /// "2023-09-09" or "2023", as precisely as the site says.
    pub released: Option<String>,
}

/// The albums SoundCloud lists under "Appears in albums" on a track's
/// `/albums` page (its plain-HTML version): release IDs, in the page's
/// order, each once.
pub fn sc_albums(html: &str) -> Vec<String> {
    let Some(start) = html.find("Appears in albums") else {
        return Vec::new();
    };
    let rest = &html[start..];
    let section = &rest[..rest.find("</section>").unwrap_or(rest.len())];
    let mut out: Vec<String> = Vec::new();
    let opener = "itemprop=\"url\" href=\"";
    let mut s = section;
    while let Some(i) = s.find(opener) {
        s = &s[i + opener.len()..];
        let Some(q) = s.find('"') else { break };
        let path = &s[..q];
        if !path.starts_with('/') {
            continue;
        }
        if let Some(Page::Release { id, .. }) =
            page_for_link(&format!("https://soundcloud.com{path}"))
        {
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }
    out
}

fn kind_name(k: ReleaseKind) -> String {
    match k {
        ReleaseKind::Album => "album",
        ReleaseKind::Ep => "ep",
        ReleaseKind::Single => "single",
    }
    .to_string()
}

/// One name for comparing release titles: case and spacing don't count.
fn title_key(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Keeps a just looked up song's place from its release's track list.
fn place(
    conn: &rusqlite::Connection,
    track_id: i64,
    link: &str,
    r: &Release,
) -> rusqlite::Result<()> {
    let title: String = conn.query_row(
        "SELECT title FROM tracks WHERE id = ?1",
        [track_id],
        |row| row.get(0),
    )?;
    place_titled(conn, track_id, link, &title, r)
}

fn place_titled(
    conn: &rusqlite::Connection,
    track_id: i64,
    link: &str,
    title: &str,
    r: &Release,
) -> rusqlite::Result<()> {
    tracks::set_release_place(conn, track_id, number_on(r, link, title), r.track_count)
}

/// The song's number on a release: the listing with its link, else the only
/// one with its title (an album may list a song's music video instead).
fn number_on(r: &Release, link: &str, title: &str) -> Option<u32> {
    // A YouTube song has two addresses (music and not) with one video ID.
    let key = |l: &str| {
        let c = source_url::clean(l).ok()?;
        Some(c.source_id.unwrap_or(c.url))
    };
    if let Some(mine) = key(link) {
        if let Some(t) = r
            .tracks
            .iter()
            .find(|t| key(&t.url).as_ref() == Some(&mine))
        {
            return t.track_number;
        }
    }
    let mine = names::fold(title);
    let mut same = r.tracks.iter().filter(|t| names::fold(&t.title) == mine);
    match (same.next(), same.next()) {
        (Some(t), None) if !mine.is_empty() => t.track_number,
        _ => None,
    }
}

impl Search {
    /// The release a song's site says it's on, from the song's link.
    /// `Ok(None)`: the site names none (or it isn't a site Murmur reads).
    /// `Err`: the site couldn't be asked; try again later.
    /// A song whose own page names no release (a music video) but whose
    /// album another of your songs is on: that release, if its track list
    /// on the site has a song of this title.
    async fn release_beside(
        &self,
        id: i64,
    ) -> Result<Option<(FoundRelease, Option<String>)>, SearchError> {
        let beside = tracks::release_beside(&self.inner.db.conn(), id)
            .map_err(|e| SearchError::Failed(e.to_string()))?;
        let Some((site, release_id, title)) = beside else {
            return Ok(None);
        };
        let site = match site.as_str() {
            "youtube" => Site::Youtube,
            "soundcloud" => Site::Soundcloud,
            _ => return Ok(None),
        };
        let r = self.release_quick(site, &release_id).await?;
        let key = |s: &str| s.trim().to_lowercase();
        if !r.tracks.iter().any(|t| key(&t.title) == key(&title)) {
            return Ok(None);
        }
        Ok(Some((
            FoundRelease {
                site: kind_site(site).into(),
                release_id: r.id,
                title: r.title,
                kind: r.kind.map(kind_name),
            },
            r.year.map(|y| format!("{y:04}")),
        )))
    }

    /// The one album SoundCloud puts a song on, from the album IDs its page
    /// lists: `None` when it lists none, many, or albums with different
    /// names (there's no telling which is meant).
    async fn sc_single_album(
        &self,
        ids: &[String],
    ) -> Result<Option<(String, crate::scpages::SetInfo, Option<ReleaseKind>)>, SearchError> {
        if ids.is_empty() || ids.len() > MAX_SC_ALBUMS {
            return Ok(None);
        }
        let mut sets = Vec::new();
        for id in ids {
            sets.push((id.clone(), self.sc_set(id).await?));
        }
        // The same album put up more than once (a re-release) is
        // fine; albums with different names aren't.
        let titles: HashSet<String> = sets.iter().map(|(_, s)| title_key(&s.title)).collect();
        if titles.len() != 1 {
            return Ok(None);
        }
        let kinds: HashSet<Option<ReleaseKind>> = sets.iter().map(|(_, s)| s.kind).collect();
        let kind = match kinds.into_iter().collect::<Vec<_>>()[..] {
            [k] => k,
            _ => None,
        };
        let (id, first) = sets.swap_remove(0);
        Ok(Some((id, first, kind)))
    }

    /// A SoundCloud song's page, read once (its `/albums` version carries the
    /// song's details, the key for its comments and its albums) and kept.
    pub(crate) async fn sc_song_page(&self, id: &str) -> Result<SongPage, SearchError> {
        if let Some(p) = self.caches().song_pages.get(id) {
            return Ok(p);
        }
        let html = self
            .inner
            .backend
            .web_page(format!("https://soundcloud.com/{id}/albums"))
            .await
            .map_err(|e| SearchError::Failed(format!("SoundCloud didn't load the song: {e:#}")))?;
        let keys = crate::sccomments::keys(&html);
        if let Some(k) = &keys {
            self.caches().comment_keys.put(id.to_string(), k.clone());
        }
        let page = SongPage {
            info: crate::scpages::track_info(&html),
            track_id: keys.map(|k| k.track_id),
            albums: sc_albums(&html),
        };
        self.caches().song_pages.put(id.to_string(), page.clone());
        Ok(page)
    }

    /// The album SoundCloud itself lists a song (`<name>/<song>`) on, when it
    /// lists exactly one and that album's track list has the song: its key and
    /// title. Only what the site says; never matched by name.
    pub async fn sc_song_album(
        &self,
        id: &str,
    ) -> Result<Option<(crate::pages::ReleaseKey, String)>, SearchError> {
        let id = crate::pages::soundcloud_song_id(id)?;
        let page = self.sc_song_page(&id).await?;
        let Some(track) = page.track_id.map(|t| t.to_string()) else {
            return Ok(None);
        };
        let Some((album, set, _)) = self.sc_single_album(&page.albums).await? else {
            return Ok(None);
        };
        Ok(set.track_ids.contains(&track).then(|| {
            (
                crate::pages::ReleaseKey {
                    site: Site::Soundcloud,
                    id: album,
                },
                set.title.trim().to_string(),
            )
        }))
    }

    /// A SoundCloud song's own page (`<name>/<song>`) as a release page: the
    /// song itself with its plays and likes, its description and its
    /// comments (read apart, by the page).
    pub(crate) async fn sc_song_release(&self, id: &str) -> Result<Release, SearchError> {
        let link = format!("https://soundcloud.com/{id}");
        let info = self.sc_song_page(id).await?.info.ok_or_else(|| {
            SearchError::Failed("SoundCloud's page had no song Murmur could read".into())
        })?;
        let clean = source_url::clean(&link)
            .map_err(|e| SearchError::Failed(format!("not a SoundCloud song: {e}")))?;
        let stats = {
            let mut parts = Vec::new();
            if let Some(n) = info.plays {
                parts.push(format!("{} plays", crate::scpages::short_count(n)));
            }
            if let Some(n) = info.likes {
                parts.push(format!("{} likes", crate::scpages::short_count(n)));
            }
            (!parts.is_empty()).then(|| parts.join(" · "))
        };
        let track = SearchResult {
            url: clean.url,
            source_id: clean.source_id.unwrap_or_default(),
            title: info.title.clone(),
            artist: info.artist.clone(),
            duration: info.duration,
            cover_url: info.cover_url.clone(),
            artist_page: info.artist_page.clone(),
            year: info.year,
            released: info.released.clone(),
            track_number: Some(1),
            ..Default::default()
        };
        Ok(Release {
            site: Site::Soundcloud,
            id: id.to_string(),
            title: info.title,
            // Neither an album nor a single: the page says "Song".
            kind: None,
            year: info.year,
            artist: info.artist,
            artist_page: info.artist_page,
            cover_url: info.cover_url,
            tracks: vec![track],
            track_count: 1,
            link,
            stats,
            description: info.description,
            videos_pending: false,
        })
    }

    pub async fn release_of(&self, link: &str) -> Result<SongFacts, SearchError> {
        let Ok(clean) = source_url::clean(link) else {
            return Ok(SongFacts::default());
        };
        match clean.site {
            LinkSite::Youtube | LinkSite::YoutubeMusic => {
                let Some(video) = clean.source_id.as_deref() else {
                    return Ok(SongFacts::default());
                };
                let v = self
                    .inner
                    .backend
                    .ytmusic_next(next_body(video))
                    .await
                    .map_err(|e| {
                        SearchError::Failed(format!("YouTube Music didn't answer: {e:#}"))
                    })?;
                // The full date is in the song's description; the album
                // page only gives the year. A missing page just means less.
                let page = self
                    .inner
                    .backend
                    .web_page(format!("https://www.youtube.com/watch?v={video}"))
                    .await
                    .unwrap_or_default();
                // YouTube sometimes holds the page back behind its bot check;
                // then the date is just less precise (the album's year, or
                // the date its release's other songs agree on).
                let released_on = yt_released_on(&page);
                let Some((_, id)) = ytm_album(&v, video) else {
                    return Ok(SongFacts {
                        release: None,
                        released: released_on,
                    });
                };
                let r = self.release_quick(Site::Youtube, &id).await?;
                Ok(SongFacts {
                    released: released_on.or(r.year.map(|y| format!("{y:04}"))),
                    release: Some(FoundRelease {
                        site: "youtube".into(),
                        release_id: r.id,
                        title: r.title,
                        kind: r.kind.map(kind_name),
                    }),
                })
            }
            LinkSite::Soundcloud => {
                let html = self
                    .inner
                    .backend
                    .web_page(format!("{}/albums", clean.url.trim_end_matches('/')))
                    .await
                    .map_err(|e| SearchError::Failed(format!("SoundCloud didn't answer: {e:#}")))?;
                let released = sc_track_date(&html);
                let none = SongFacts {
                    release: None,
                    released: released.clone(),
                };
                let Some((id, first, kind)) = self.sc_single_album(&sc_albums(&html)).await? else {
                    return Ok(none);
                };
                Ok(SongFacts {
                    released,
                    release: Some(FoundRelease {
                        site: "soundcloud".into(),
                        release_id: id,
                        title: first.title.trim().to_string(),
                        kind: kind.map(kind_name),
                    }),
                })
            }
        }
    }

    /// Looks up the release of every library song not looked up yet, one
    /// at a time. `failed` keeps songs whose site didn't answer, so they
    /// wait before they're asked again. Returns how many songs were read.
    pub async fn look_up_releases(
        &self,
        failed: &mut HashMap<i64, Instant>,
        gap: Duration,
    ) -> usize {
        let mut read = 0;
        loop {
            failed.retain(|_, at| at.elapsed() < FAILED_WAIT);
            let batch = match tracks::releases_to_look_up(
                &self.inner.db.conn(),
                RETRY_DAYS,
                BATCH + failed.len(),
            ) {
                Ok(b) => b,
                Err(e) => {
                    tracing::warn!("couldn't list songs to look up releases for: {e}");
                    return read;
                }
            };
            let batch: Vec<(i64, String)> = batch
                .into_iter()
                .filter(|(id, _)| !failed.contains_key(id))
                .take(BATCH)
                .collect();
            if batch.is_empty() {
                return read;
            }
            for (id, link) in batch {
                match self.release_of(&link).await {
                    Ok(mut facts) => {
                        if facts.release.is_none() {
                            match self.release_beside(id).await {
                                Ok(Some((found, year))) => {
                                    facts.release = Some(found);
                                    facts.released = facts.released.or(year);
                                }
                                Ok(None) => {}
                                Err(e) => {
                                    tracing::debug!(track = id, "release not looked up: {e}");
                                    failed.insert(id, Instant::now());
                                    tokio::time::sleep(gap).await;
                                    continue;
                                }
                            }
                        }
                        // Read before the release is saved, so both
                        // are there together.
                        let list = match &facts.release {
                            Some(f) => self.track_list(&f.site, &f.release_id).await.ok(),
                            None => None,
                        };
                        let conn = self.inner.db.conn();
                        let saved = tracks::set_release(&conn, id, facts.release.as_ref())
                            .and_then(|_| match &list {
                                Some(r) => place(&conn, id, &link, r),
                                None => Ok(()),
                            })
                            .and_then(|_| match facts.released.as_deref() {
                                Some(d) => tracks::fill_released(&conn, id, d).map(|_| ()),
                                None => Ok(()),
                            });
                        if let Err(e) = saved {
                            tracing::warn!("couldn't keep a song's release: {e}");
                            return read;
                        }
                        read += 1;
                    }
                    Err(e) => {
                        tracing::debug!(track = id, "release not looked up: {e}");
                        failed.insert(id, Instant::now());
                    }
                }
                tokio::time::sleep(gap).await;
            }
        }
    }

    /// A release's track list: the copy at hand, else the site's page. It
    /// isn't kept on disk, which is for pages the user opened.
    async fn track_list(&self, site: &str, release_id: &str) -> Result<Release, SearchError> {
        let site = match site {
            "youtube" => Site::Youtube,
            "soundcloud" => Site::Soundcloud,
            other => return Err(SearchError::Failed(format!("unknown site {other}"))),
        };
        let key = format!("{site:?}:{release_id}");
        if let Some(r) = self.caches().releases.get(&key) {
            return Ok(r);
        }
        if let Some((kept, _)) = crate::saved::get(&self.inner.db, &key) {
            return Ok(kept.release);
        }
        Ok(self.read_release(site, release_id).await?.0)
    }

    /// Reads the track lists of releases whose songs have no number yet
    /// (looked up before numbers were kept, or the list didn't load then),
    /// one release at a time. Returns how many songs were filled in.
    pub async fn look_up_places(
        &self,
        failed: &mut HashMap<String, Instant>,
        gap: Duration,
    ) -> usize {
        failed.retain(|_, at| at.elapsed() < FAILED_WAIT);
        let waiting = match tracks::releases_to_place(&self.inner.db.conn()) {
            Ok(w) => w,
            Err(e) => {
                tracing::warn!("couldn't list songs to number: {e}");
                return 0;
            }
        };
        let mut filled = 0;
        for songs in waiting.chunk_by(|a, b| a.site == b.site && a.release_id == b.release_id) {
            let release = &songs[0].release_id;
            if failed.contains_key(release) {
                continue;
            }
            match self.track_list(&songs[0].site, release).await {
                Ok(r) => {
                    let conn = self.inner.db.conn();
                    for s in songs {
                        let link = s.link.as_deref().unwrap_or("");
                        match place_titled(&conn, s.track_id, link, &s.title, &r) {
                            Ok(()) => filled += 1,
                            Err(e) => tracing::warn!("couldn't keep a song's number: {e}"),
                        }
                    }
                }
                Err(e) => {
                    tracing::debug!(release, "track list not read: {e}");
                    failed.insert(release.clone(), Instant::now());
                }
            }
            tokio::time::sleep(gap).await;
        }
        filled
    }

    /// Looks library songs' releases up in the background, slowly.
    pub(crate) fn spawn_release_lookups(&self) {
        let me = self.clone();
        tokio::spawn(async move {
            // Let the app start first.
            tokio::time::sleep(Duration::from_secs(30)).await;
            let mut failed = HashMap::new();
            let mut unread = HashMap::new();
            loop {
                let n = me.look_up_releases(&mut failed, GAP).await;
                if n > 0 {
                    tracing::info!("looked up the release of {n} library songs");
                }
                let n = me.look_up_places(&mut unread, GAP).await;
                if n > 0 {
                    tracing::info!("read {n} library songs' places on their releases");
                }
                tokio::time::sleep(EVERY).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn a_songs_album_from_the_player() {
        let v: Value = serde_json::from_str(&fixture("ytm_next_song.json")).unwrap();
        assert_eq!(
            ytm_album(&v, "9EsZJxna484"),
            Some(("enchanting".into(), "MPREb_uiEw8XSRUBB".into()))
        );
        // Only the song asked about counts.
        assert_eq!(ytm_album(&v, "somethingelse"), None);
    }

    #[test]
    fn a_music_video_has_no_album() {
        let v: Value = serde_json::from_str(&fixture("ytm_next_video.json")).unwrap();
        assert_eq!(ytm_album(&v, "925Lqrfp0Xc"), None);
    }

    #[test]
    fn soundcloud_albums_a_track_is_on() {
        assert_eq!(
            sc_albums(&fixture("sc_track_albums.html")),
            [
                "novulentofficial/sets/vol-1-144822741",
                "novulentofficial/sets/vol-1-574847036"
            ]
        );
        assert!(sc_albums(&fixture("sc_track_no_albums.html")).is_empty());
        assert!(sc_albums("<html></html>").is_empty());
    }

    #[test]
    fn a_youtube_songs_release_date() {
        let page = r#"{"shortDescription":"Provided to YouTube by X\n\nIgnorant · Kai Cenat\n\nReleased on: 2025-05-16\n"}"#;
        assert_eq!(yt_released_on(page).as_deref(), Some("2025-05-16"));
        assert_eq!(yt_released_on("no date here"), None);
    }

    #[test]
    fn a_soundcloud_tracks_date() {
        let page = r#"<script>window.__sc_hydration = [{"hydratable":"sound","data":{"created_at":"2023-08-31T06:02:58Z","release_date":"2023-09-09T00:00:00Z"}}];</script>"#;
        assert_eq!(sc_track_date(page).as_deref(), Some("2023-09-09T00:00:00Z"));
        let uploaded = r#"<script>window.__sc_hydration = [{"hydratable":"sound","data":{"created_at":"2023-08-31T06:02:58Z","release_date":null}}];</script>"#;
        assert_eq!(
            sc_track_date(uploaded).as_deref(),
            Some("2023-08-31T06:02:58Z")
        );
        assert_eq!(sc_track_date("<html></html>"), None);
    }

    #[test]
    fn next_body_names_only_the_video() {
        let b = next_body("abc");
        assert_eq!(b["videoId"], "abc");
        assert_eq!(b["context"]["client"]["clientName"], "WEB_REMIX");
    }
}
