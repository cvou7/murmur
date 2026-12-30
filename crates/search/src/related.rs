//! Songs like a given one, for Autoplay (playback asks through the core;
//! see [`murmur_core::related`]). The same two sources as everything else:
//!
//! - YouTube Music: the radio its player makes from a song (`next` with the
//!   playlist `RDAMVM<video>`). Catalog songs come before user uploads and
//!   music videos.
//! - SoundCloud: the track's "Recommended tracks" page.
//!
//! The song is offered, never its music video: a video is swapped for the
//! song when the Songs search has one with the same title, artist and length,
//! and left out otherwise.
//!
//! A song with no link of its own (a file) is first found on YouTube Music by
//! its title and artist, among its songs and then its videos. With no result
//! by that artist there's nothing sure to go on, and nothing is offered.

use futures_util::stream::{self, StreamExt};
use murmur_core::module::BoxFuture;
use murmur_core::names::{artist_keys, bracket_groups, compact, strip_video_words, MatchKey};
use murmur_core::related::{PageRef, Related, RelatedSong, Seed};
use murmur_core::source_url::{self, Site as LinkSite};
use serde_json::{json, Value};

use crate::ytmusic::{self, Filter};
use crate::{scpages, Search, SearchResult};

/// The radio YouTube Music's player makes from a song.
const RADIO: &str = "RDAMVM";
/// With this many catalog songs, videos and uploads are left out.
const ENOUGH_SONGS: usize = 5;
/// A radio is about 50 songs; fewer than this is worth asking again.
const SHORT: usize = 10;
const TRIES: usize = 3;
/// A real radio is about 50 rows. Only one well short of that can be taken
/// for an unrelated answer.
const UNRELATED_UNDER: usize = 30;
/// The same for [`random_songs`], which have been 15 to 23 rows. Real radios
/// of 28 with nothing else by the artist exist.
const RANDOM_UNDER: usize = 25;
/// Videos of one list whose song is searched for, at most.
const LOOKUPS: usize = 12;

/// The body of a `next` request for a song's radio. Only the checked video ID
/// comes from the song.
pub fn radio_body(video_id: &str) -> Value {
    json!({
        "context": ytmusic::context(),
        "videoId": video_id,
        "playlistId": format!("{RADIO}{video_id}"),
        "isAudioOnly": true,
    })
}

/// What kind of upload a radio row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The catalog's song.
    Song,
    /// Someone's upload, which for small artists is the song itself.
    Upload,
    /// A music video.
    Video,
}

/// The songs of a radio answer, in its order.
pub fn parse_radio(v: &Value) -> Vec<(Kind, RelatedSong)> {
    let mut rows = Vec::new();
    find_rows(v, &mut rows);
    rows.into_iter().filter_map(parse_row).collect()
}

fn find_rows<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                if k == "playlistPanelVideoRenderer" {
                    out.push(x);
                } else {
                    find_rows(x, out);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| find_rows(x, out)),
        _ => {}
    }
}

fn parse_row(row: &Value) -> Option<(Kind, RelatedSong)> {
    if row.get("unplayableText").is_some() {
        return None;
    }
    let id = row.get("videoId").and_then(Value::as_str)?;
    let clean = source_url::clean(&format!("https://music.youtube.com/watch?v={id}")).ok()?;
    let title = ytmusic::str_at(row, &["title", "runs", "0", "text"])?.trim();
    if title.is_empty() {
        return None;
    }
    // "Artist • Album • 2007" for songs, "Channel • 2M views" for videos.
    let runs: Vec<&Value> = ytmusic::at(row, &["longBylineText", "runs"])
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let mut parts = runs.split(|r| ytmusic::run_text(r).trim() == "•");
    let first = parts.next().unwrap_or_default();
    let artist: String = first.iter().map(|r| ytmusic::run_text(r)).collect();
    let artist = artist.trim();
    let browse = |r: &Value| {
        ytmusic::str_at(r, &["navigationEndpoint", "browseEndpoint", "browseId"])
            .map(str::to_string)
    };
    let page = |id: String| PageRef {
        site: "youtube".into(),
        id,
    };
    let release_page = parts
        .flatten()
        .filter_map(|r| browse(r))
        .find(|id| id.starts_with("MPRE"))
        .and_then(|id| crate::pages::release_id(crate::pages::Site::Youtube, &id).ok())
        .map(page);
    let artist_page = first
        .iter()
        .filter_map(|r| browse(r))
        .find_map(|id| crate::pages::artist_id(crate::pages::Site::Youtube, &id).ok())
        .map(page);
    let credits = ytmusic::credits(first)
        .into_iter()
        .map(|c| (c.text, c.page.map(|p| page(p.id))))
        .collect();
    let kind = match ytmusic::str_at(
        row,
        &[
            "navigationEndpoint",
            "watchEndpoint",
            "watchEndpointMusicSupportedConfigs",
            "watchEndpointMusicConfig",
            "musicVideoType",
        ],
    ) {
        Some("MUSIC_VIDEO_TYPE_ATV") => Kind::Song,
        Some("MUSIC_VIDEO_TYPE_OMV") => Kind::Video,
        _ => Kind::Upload,
    };
    let cover_url = ytmusic::at(row, &["thumbnail", "thumbnails"])
        .and_then(Value::as_array)
        .and_then(|t| t.last())
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .filter(|u| u.starts_with("https://"))
        .map(|u| match u.rfind("=w") {
            Some(i) if u.contains("googleusercontent.com") => {
                format!("{}=w544-h544-l90-rj", &u[..i])
            }
            _ => u.to_string(),
        });
    let song = RelatedSong {
        url: clean.url,
        title: title.to_string(),
        artist: (!artist.is_empty()).then(|| artist.to_string()),
        duration: ytmusic::str_at(row, &["lengthText", "runs", "0", "text"])
            .and_then(ytmusic::parse_duration),
        cover_url,
        artist_page,
        release_page,
        credits,
    };
    Some((kind, song))
}

/// Whether an upload's title says it's a video of the song.
pub(crate) fn says_video(title: &str) -> bool {
    bracket_groups(title).iter().any(|(inner, _)| {
        inner.to_lowercase().split_whitespace().any(|w| {
            matches!(
                w,
                "video" | "lyric" | "lyrics" | "visualizer" | "visualiser"
            )
        })
    })
}

fn is_video(kind: Kind, song: &RelatedSong) -> bool {
    kind == Kind::Video || (kind == Kind::Upload && says_video(&song.title))
}

/// Strictly the same song: title, a named artist and a length on both sides.
fn same_recording(video: &MatchKey, song: &RelatedSong) -> bool {
    let key = MatchKey::new(&song.title, song.artist.as_deref(), song.duration);
    video.duration.is_some()
        && key.duration.is_some()
        && !video.artists.is_empty()
        && !key.artists.is_empty()
        && video.same_song(&key)
}

fn as_related(r: SearchResult) -> RelatedSong {
    let page = |site: &str, id: String| PageRef {
        site: site.into(),
        id,
    };
    RelatedSong {
        url: r.url,
        title: r.title,
        artist: r.artist,
        duration: r.duration,
        cover_url: r.cover_url,
        artist_page: r.artist_page.map(|p| page("youtube", p.id)),
        release_page: r.release_page.map(|p| page("youtube", p.id)),
        credits: r
            .artists
            .into_iter()
            .map(|c| (c.text, c.page.map(|p| page("youtube", p.id))))
            .collect(),
    }
}

/// Catalog songs first; with enough of them, nothing else.
fn prefer_songs(mut rows: Vec<(Kind, RelatedSong)>) -> Vec<RelatedSong> {
    // Stable: each kind keeps the radio's order.
    rows.sort_by_key(|r| r.0);
    if rows.iter().filter(|r| r.0 == Kind::Song).count() >= ENOUGH_SONGS {
        rows.retain(|r| r.0 == Kind::Song);
    }
    rows.into_iter().map(|r| r.1).collect()
}

/// A handful of strangers' uploads that have nothing to do with the song
/// (seen from a cloud server). All of these must hold, so a small
/// artist's radio, which is mostly uploads, is never taken for one: it's short,
/// it has no catalog song and no music video, and nothing in it names the
/// artist asked about.
fn unrelated(artist: &str, rows: &[(Kind, RelatedSong)]) -> bool {
    let wanted = artist_keys(artist);
    !wanted.is_empty()
        && !rows.is_empty()
        && rows.len() < UNRELATED_UNDER
        && rows
            .iter()
            .all(|(kind, song)| *kind == Kind::Upload && !names(&wanted, song))
}

/// Whether a song is by one of these artists, or says so in its title.
fn names(wanted: &[String], song: &RelatedSong) -> bool {
    let theirs = artist_keys(song.artist.as_deref().unwrap_or(""));
    let title = compact(&song.title);
    wanted
        .iter()
        .any(|w| theirs.contains(w) || (w.len() > 2 && title.contains(w.as_str())))
}

/// A short list of anyone's songs, catalog ones too, which YouTube Music sends
/// now and then, and for some uploads every time. A radio holds the song it was
/// made from and more by its artist; this has at most the song itself.
/// `others` is the answer without that song, `has_seed` whether it was there.
fn random_songs(artist: &str, others: &[(Kind, RelatedSong)], has_seed: bool) -> bool {
    let wanted = artist_keys(artist);
    !others.is_empty()
        && others.len() + usize::from(has_seed) < RANDOM_UNDER
        && (!has_seed || (!wanted.is_empty() && !others.iter().any(|(_, s)| names(&wanted, s))))
}

/// The result that is the seed's song: the same title and a shared artist,
/// else the first by one of its artists.
fn best_match<'a>(seed: &Seed, results: &'a [SearchResult]) -> Option<&'a SearchResult> {
    let want = MatchKey::new(seed.title.as_deref()?, seed.artist.as_deref(), None);
    let shares = |k: &MatchKey| {
        !want.artists.is_empty() && k.artists.iter().any(|a| want.artists.contains(a))
    };
    let keyed: Vec<(MatchKey, &SearchResult)> = results
        .iter()
        .map(|r| (MatchKey::new(&r.title, r.artist.as_deref(), None), r))
        .collect();
    keyed
        .iter()
        .find(|(k, _)| k.title == want.title && shares(k))
        .or_else(|| keyed.iter().find(|(k, _)| shares(k)))
        .map(|(_, r)| *r)
}

impl Search {
    /// The song a video is of, when the Songs search surely has it.
    async fn song_of(&self, video: &RelatedSong) -> Option<RelatedSong> {
        if let Some(kept) = self.caches().video_songs.get(&video.url) {
            return kept;
        }
        let want = MatchKey::new(&video.title, video.artist.as_deref(), video.duration);
        if want.duration.is_none() || want.artists.is_empty() || self.yt_refused() {
            return None;
        }
        let title = strip_video_words(&video.title);
        // "Artist - Song" already names the artist.
        let query = match &video.artist {
            Some(a) if !title.contains(" - ") => format!("{a} {title}"),
            _ => title,
        };
        let query = crate::query::normalize(&query).ok()?;
        let v = self
            .inner
            .backend
            .ytmusic(&query, Filter::Songs)
            .await
            .inspect_err(|e| self.note_refusal(e))
            .ok()?;
        let results = ytmusic::parse(&v, 10);
        // Asked too much, the site says "no results" for songs it has:
        // that's no answer, so it isn't kept.
        if results.is_empty() {
            return None;
        }
        let found = results
            .into_iter()
            .map(as_related)
            .find(|s| same_recording(&want, s));
        self.caches()
            .video_songs
            .put(video.url.clone(), found.clone());
        found
    }

    /// The rows with each video swapped for its song, or left out.
    pub(crate) async fn without_videos(
        &self,
        rows: Vec<(Kind, RelatedSong)>,
    ) -> Vec<(Kind, RelatedSong)> {
        let songs: Vec<RelatedSong> = rows
            .iter()
            .filter(|(k, s)| !is_video(*k, s))
            .map(|(_, s)| s.clone())
            .collect();
        let mut videos = 0;
        let asked: Vec<_> = rows
            .into_iter()
            .map(|(kind, song)| {
                let video = is_video(kind, &song);
                videos += usize::from(video);
                (kind, song, video, videos <= LOOKUPS)
            })
            .collect();
        let songs = &songs;
        let swapped: Vec<Option<(Kind, RelatedSong)>> = stream::iter(asked)
            .map(|(kind, song, video, ask)| async move {
                if !video {
                    return Some((kind, song));
                }
                // The list may have the song itself already.
                let want = MatchKey::new(&song.title, song.artist.as_deref(), song.duration);
                if songs.iter().any(|s| same_recording(&want, s)) || !ask {
                    return None;
                }
                Some((Kind::Song, self.song_of(&song).await?))
            })
            .buffered(3)
            .collect()
            .await;
        let mut seen = std::collections::HashSet::new();
        swapped
            .into_iter()
            .flatten()
            .filter(|(_, s)| seen.insert(s.url.clone()))
            .collect()
    }

    /// The radio of a video without the video itself. `None` when every try
    /// gave an unrelated answer (see [`unrelated`]).
    async fn radio(
        &self,
        video_id: &str,
        artist: Option<&str>,
    ) -> anyhow::Result<Option<Vec<(Kind, RelatedSong)>>> {
        let others = |mut rows: Vec<(Kind, RelatedSong)>| {
            // The seed's own row says who it's by, if the caller didn't.
            let by = artist.map(str::to_string).or_else(|| {
                rows.iter()
                    .find(|(_, s)| s.url.ends_with(video_id))
                    .and_then(|(_, s)| s.artist.clone())
            });
            let all = rows.len();
            rows.retain(|(_, s)| !s.url.ends_with(video_id));
            let by = by.as_deref().unwrap_or("");
            let bad = unrelated(by, &rows) || random_songs(by, &rows, rows.len() < all);
            (!bad).then_some(rows)
        };
        let mut best = others(self.radio_once(video_id).await?);
        // Now and then YouTube Music answers with a handful of uploads
        // instead of the radio; asking again usually gets the real one.
        for _ in 1..TRIES {
            if best.as_ref().is_some_and(|r| r.len() >= SHORT) {
                break;
            }
            match self.radio_once(video_id).await {
                Ok(again) => {
                    let again = others(again);
                    if again.as_ref().map(Vec::len) > best.as_ref().map(Vec::len) {
                        best = again;
                    }
                }
                Err(_) => break,
            }
        }
        Ok(best)
    }

    async fn radio_once(&self, video_id: &str) -> anyhow::Result<Vec<(Kind, RelatedSong)>> {
        let v = self
            .inner
            .backend
            .ytmusic_next(radio_body(video_id))
            .await
            .inspect_err(|e| self.note_refusal(e))?;
        Ok(parse_radio(&v))
    }

    /// The seed's song on YouTube Music's catalog, by its names; never `not`.
    async fn catalog_id(&self, seed: &Seed, not: Option<&str>) -> anyhow::Result<Option<String>> {
        let Some(title) = seed.title.as_deref() else {
            return Ok(None);
        };
        // A file or an upload often has no artist of its own to search by.
        let artist = seed
            .artist
            .as_deref()
            .filter(|a| !artist_keys(a).is_empty())
            .unwrap_or("");
        let query = crate::query::normalize(&format!("{artist} {title}"))?;
        // The catalog first; a small artist may only have an upload.
        for filter in [Filter::Songs, Filter::Videos] {
            let v = self
                .inner
                .backend
                .ytmusic(&query, filter)
                .await
                .inspect_err(|e| self.note_refusal(e))?;
            let mut results = ytmusic::parse(&v, 10);
            results.retain(|r| Some(r.source_id.as_str()) != not);
            if let Some(r) = best_match(seed, &results) {
                return Ok(Some(r.source_id.clone()));
            }
        }
        Ok(None)
    }

    async fn sc_recommended(&self, url: &str) -> anyhow::Result<Vec<RelatedSong>> {
        let clean = source_url::clean(url)?;
        let html = self
            .inner
            .backend
            .web_page(format!("{}/recommended", clean.url.trim_end_matches('/')))
            .await?;
        Ok(scpages::entries(&html)
            .iter()
            .filter_map(scpages::Entry::track)
            .filter(|t| t.url != clean.url)
            .map(|t| RelatedSong {
                url: t.url,
                title: t.title,
                artist: t.artist,
                duration: t.duration,
                artist_page: t.artist_page.map(|p| PageRef {
                    site: "soundcloud".into(),
                    id: p.id,
                }),
                ..Default::default()
            })
            .collect())
    }

    async fn like(&self, seed: &Seed) -> anyhow::Result<Vec<RelatedSong>> {
        let own = seed.url.as_deref().and_then(|u| source_url::clean(u).ok());
        let mut rows = Vec::new();
        let mut failed = None;
        // The link whose radio was unrelated, to go round it.
        let mut junk = None;
        let artist = seed.artist.as_deref();
        match &own {
            Some(c) if c.site == LinkSite::Soundcloud => match self.sc_recommended(&c.url).await {
                Ok(songs) if !songs.is_empty() => return Ok(songs),
                Ok(_) => {}
                Err(e) => failed = Some(e),
            },
            Some(c) => {
                if let Some(id) = &c.source_id {
                    match self.radio(id, artist).await {
                        Ok(Some(r)) => rows = r,
                        Ok(None) => junk = Some(id.clone()),
                        Err(e) => failed = Some(e),
                    }
                }
            }
            None => {}
        }
        // Nothing yet, or mostly videos (the radio of a video is videos):
        // try the song itself.
        let songs = rows.iter().filter(|r| r.0 == Kind::Song).count();
        if songs < ENOUGH_SONGS && !self.yt_refused() {
            let own_id = own.and_then(|c| c.source_id);
            // An unrelated answer: another upload of the song has its own radio.
            match self.catalog_id(seed, junk.as_deref()).await {
                Ok(Some(id)) if own_id.as_deref() != Some(&id) => {
                    match self.radio(&id, artist).await {
                        Ok(Some(mut r)) => {
                            r.append(&mut rows);
                            rows = r;
                        }
                        Ok(None) => junk = Some(id),
                        Err(e) => failed = Some(e),
                    }
                }
                Ok(_) => {}
                Err(e) => failed = Some(e),
            }
        }
        if let Some(e) = failed.filter(|_| rows.is_empty()) {
            return Err(e);
        }
        // An error, not an empty answer: nobody should keep it.
        if rows.is_empty() && junk.is_some() {
            anyhow::bail!("YouTube Music answered with unrelated songs");
        }
        // With enough catalog songs the videos are dropped anyway.
        if rows.iter().filter(|r| r.0 == Kind::Song).count() < ENOUGH_SONGS {
            rows = self.without_videos(rows).await;
        }
        // Never the song asked about, under another link.
        if let Some(id) = seed.url.as_deref() {
            rows.retain(|(_, s)| s.url != id);
        }
        Ok(prefer_songs(rows))
    }
}

impl Related for Search {
    fn related<'a>(&'a self, seed: &'a Seed) -> BoxFuture<'a, anyhow::Result<Vec<RelatedSong>>> {
        Box::pin(self.like(seed))
    }
}
