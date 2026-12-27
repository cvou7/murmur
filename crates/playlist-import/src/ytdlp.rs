//! Reading YouTube and SoundCloud playlists with yt-dlp.
//!
//! Every option is fixed here. The only values that reach yt-dlp are the
//! checked playlist link (see [`crate::link`]) and song links yt-dlp itself
//! listed, each checked again by `core::source_url`; all of them come after
//! `--`, so none can be read as an option.
//!
//! SoundCloud's listing names only the first few songs of a set, so the rest
//! are looked up in batches, with only their details (no audio formats):
//! one request per song, and songs SoundCloud protects with DRM still give
//! their names, so they can be found elsewhere.

use std::ffi::OsString;

use murmur_core::names::{self, SourceNames};
use murmur_core::source_url::{self, Site as UrlSite};
use serde_json::Value;

use crate::source::{Playlist, SourceTrack, Stream};

/// How many SoundCloud songs one yt-dlp run looks up.
pub const SC_BATCH: usize = 20;

fn base() -> Vec<OsString> {
    ["--ignore-config", "--no-colors", "--encoding", "utf-8"]
        .into_iter()
        .map(OsString::from)
        .collect()
}

/// A flat listing of the playlist: one request, no per-song lookups.
pub fn listing_args(url: &str) -> Vec<OsString> {
    let mut a = base();
    a.extend(
        [
            "--no-warnings",
            "--flat-playlist",
            "--dump-single-json",
            "--",
        ]
        .into_iter()
        .map(OsString::from),
    );
    a.push(url.into());
    a
}

/// The details of these SoundCloud songs, one JSON line each. Audio formats
/// aren't looked up (`formats=none`), so a protected song is only a warning.
pub fn sc_details_args(urls: &[String]) -> Vec<OsString> {
    let mut a = base();
    a.extend(
        [
            "--skip-download",
            "--ignore-no-formats-error",
            "--ignore-errors",
            "--extractor-args",
            "soundcloud:formats=none",
            "--dump-json",
            "--",
        ]
        .into_iter()
        .map(OsString::from),
    );
    a.extend(urls.iter().map(OsString::from));
    a
}

/// One song's details, for a link the user pasted on a row.
pub fn song_args(url: &str) -> Vec<OsString> {
    let mut a = base();
    a.extend(
        [
            "--no-warnings",
            "--skip-download",
            "--no-playlist",
            "--ignore-no-formats-error",
            "--extractor-args",
            "soundcloud:formats=none",
            "--dump-single-json",
            "--",
        ]
        .into_iter()
        .map(OsString::from),
    );
    a.push(url.into());
    a
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn id_of(v: &Value) -> Option<String> {
    match v.get("id") {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

fn biggest_thumb(v: &Value) -> Option<String> {
    let thumbs = v.get("thumbnails").and_then(Value::as_array)?;
    thumbs
        .iter()
        .filter_map(|t| {
            let url = s(t, "url").filter(|u| u.starts_with("https://"))?;
            let w = t.get("width").and_then(Value::as_u64).unwrap_or(0);
            Some((w, url.to_string()))
        })
        .max_by_key(|(w, _)| *w)
        .map(|(_, u)| u)
        .or_else(|| {
            s(v, "thumbnail")
                .filter(|u| u.starts_with("https://"))
                .map(str::to_string)
        })
}

type Names = (String, Vec<String>);

/// Title and artists, the way downloads clean them. Where the title reads
/// "Artist - Song" and the uploader isn't that artist, that split is kept as
/// a second reading for library matching only (it can be "Song - Artist").
fn names_of(title: &str, artists: Vec<String>, uploader: Option<&str>) -> (Names, Option<Names>) {
    if let Some(a) = uploader.and_then(|u| u.strip_suffix(" - Topic")) {
        if artists.is_empty() {
            return ((title.trim().to_string(), vec![a.trim().to_string()]), None);
        }
    }
    let c = names::clean(&SourceNames {
        title: title.to_string(),
        track: None,
        artists,
        uploader: uploader.map(str::to_string),
    });
    (
        (c.names.title, c.names.artists),
        c.suggestion.map(|n| (n.title, n.artists)),
    )
}

const UNAVAILABLE: [&str; 3] = ["[Private video]", "[Deleted video]", "[Unavailable video]"];

/// A YouTube playlist from its flat listing.
pub fn parse_youtube(v: &Value) -> Playlist {
    let mut tracks = Vec::new();
    for e in v
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(id) = id_of(e) else { continue };
        let raw_title = s(e, "title").unwrap_or("");
        let duration = e.get("duration").and_then(Value::as_f64);
        let unavailable = raw_title.is_empty() || UNAVAILABLE.contains(&raw_title);
        let stream = source_url::clean(&format!("https://www.youtube.com/watch?v={id}"))
            .ok()
            .map(|c| Stream {
                url: c.url,
                source: "youtube".into(),
                source_id: c.source_id.or(Some(id.clone())),
            });
        let uploader = s(e, "channel").or_else(|| s(e, "uploader"));
        let ((title, artists), alt) = if unavailable {
            ((raw_title.to_string(), Vec::new()), None)
        } else {
            names_of(raw_title, Vec::new(), uploader)
        };
        tracks.push(SourceTrack {
            title,
            artists,
            album: None,
            duration,
            cover: biggest_thumb(e)
                .or_else(|| Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"))),
            stream: if unavailable { None } else { stream },
            unavailable,
            protected: false,
            alt,
        });
    }
    let read = tracks.len();
    Playlist {
        title: s(v, "title")
            .map(|t| t.strip_prefix("Album - ").unwrap_or(t).to_string())
            .unwrap_or_else(|| "YouTube playlist".into()),
        owner: s(v, "channel")
            .or_else(|| s(v, "uploader"))
            .map(|o| o.trim_end_matches(" - Topic").to_string()),
        cover: biggest_thumb(v),
        total: v
            .get("playlist_count")
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .filter(|n| *n >= read),
        tracks,
    }
}

/// A SoundCloud song link from the listing: the page link, or SoundCloud's
/// API link for songs the listing didn't name.
fn sc_link(e: &Value) -> Option<String> {
    let url = s(e, "url")?;
    if let Ok(c) = source_url::clean(url) {
        if c.site == UrlSite::Soundcloud {
            return Some(c.url);
        }
    }
    // https://api-v2.soundcloud.com/tracks/<digits>[?secret_token=s-…]
    let rest = url.strip_prefix("https://api-v2.soundcloud.com/tracks/")?;
    let (id, token) = match rest.split_once("?secret_token=") {
        Some((i, t)) => (i, Some(t)),
        None => (rest, None),
    };
    if id.is_empty() || id.len() > 20 || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if token.is_some_and(|t| !t.starts_with("s-") || !source_url::is_slug(t) || t.len() > 64) {
        return None;
    }
    Some(match token {
        Some(t) => format!("https://api-v2.soundcloud.com/tracks/{id}?secret_token={t}"),
        None => format!("https://api-v2.soundcloud.com/tracks/{id}"),
    })
}

/// A SoundCloud set from its flat listing: the songs' links, in order, to be
/// looked up with [`sc_details_args`].
pub struct ScListing {
    pub title: String,
    pub owner: Option<String>,
    pub cover: Option<String>,
    /// Each song's id and link, in the set's order.
    pub songs: Vec<(String, String)>,
}

pub fn parse_sc_listing(v: &Value) -> ScListing {
    let mut songs = Vec::new();
    for e in v
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let (Some(id), Some(link)) = (id_of(e), sc_link(e)) else {
            continue;
        };
        songs.push((id, link));
    }
    ScListing {
        title: s(v, "title").unwrap_or("SoundCloud playlist").to_string(),
        owner: s(v, "uploader").map(str::to_string),
        cover: biggest_thumb(v),
        songs,
    }
}

/// One SoundCloud song's details (a `--dump-json` line).
pub fn parse_sc_song(e: &Value, protected: bool) -> Option<(String, SourceTrack)> {
    let id = id_of(e)?;
    let raw_title = s(e, "title")?;
    let artists: Vec<String> = e
        .get("artists")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_string)
        .collect();
    let ((title, artists), alt) = names_of(raw_title, artists, s(e, "uploader"));
    let url = s(e, "webpage_url")
        .and_then(|u| source_url::clean(u).ok())
        .map(|c| c.url);
    Some((
        id.clone(),
        SourceTrack {
            title,
            artists,
            album: None,
            duration: e.get("duration").and_then(Value::as_f64),
            cover: biggest_thumb(e),
            stream: url.map(|url| Stream {
                url,
                source: "soundcloud".into(),
                source_id: Some(id),
            }),
            unavailable: false,
            protected,
            alt,
        },
    ))
}

/// A pasted song's names, as an upload: the site's track and artist when it
/// has them (YouTube Music), else the cleaned upload title.
pub struct LinkSong {
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    pub cover: Option<String>,
    pub source_id: Option<String>,
}

pub fn parse_link_song(v: &Value, clean: &source_url::CleanUrl) -> Option<LinkSong> {
    let raw = s(v, "title")?;
    let artists: Vec<String> = v
        .get("artists")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    let c = names::clean(&SourceNames {
        title: raw.to_string(),
        track: s(v, "track").map(str::to_string),
        artists,
        uploader: s(v, "uploader")
            .or_else(|| s(v, "channel"))
            .map(str::to_string),
    });
    Some(LinkSong {
        artist: c.names.artist(),
        title: c.names.title,
        duration: v.get("duration").and_then(Value::as_f64),
        cover: biggest_thumb(v),
        source_id: clean.source_id.clone().or_else(|| id_of(v)),
    })
}

/// The ids yt-dlp warned about as DRM protected:
/// `WARNING: [soundcloud] 1978284415: This video is DRM protected`.
pub fn protected_ids(stderr: &str) -> Vec<String> {
    stderr
        .lines()
        .filter(|l| l.contains("DRM protected"))
        .filter_map(|l| {
            let rest = l.split("[soundcloud]").nth(1)?;
            let id = rest.trim().split(':').next()?.trim();
            (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn youtube_listing() {
        let v = json!({
            "title": "Album - DAMN.", "channel": "Kendrick Lamar - Topic", "playlist_count": 3,
            "entries": [
                {"id": "dQw4w9WgXcQ", "title": "HUMBLE.", "channel": "Kendrick Lamar - Topic", "duration": 177.0},
                {"id": "aaaaaaaaaaa", "title": "[Private video]", "duration": null},
                {"id": "bbbbbbbbbbb", "title": "Juice WRLD - Lucid Dreams (Official Video)", "channel": "Lyrical Lemonade", "duration": 240.0}
            ]
        });
        let p = parse_youtube(&v);
        assert_eq!(p.title, "DAMN.");
        assert_eq!(p.owner.as_deref(), Some("Kendrick Lamar"));
        assert_eq!(p.tracks[0].artists, vec!["Kendrick Lamar"]);
        assert_eq!(
            p.tracks[0].stream.as_ref().unwrap().url,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert!(p.tracks[1].unavailable && p.tracks[1].stream.is_none());
        // Shown as uploaded; the split is only a second reading for matching.
        assert_eq!(p.tracks[2].title, "Juice WRLD - Lucid Dreams");
        assert_eq!(
            p.tracks[2].alt,
            Some(("Lucid Dreams".to_string(), vec!["Juice WRLD".to_string()]))
        );
    }

    #[test]
    fn soundcloud_listing_and_details() {
        let v = json!({
            "title": "underground rap radio", "uploader": "xspacekidx",
            "entries": [
                {"id": "1", "url": "https://soundcloud.com/a/one?in=x/sets/y"},
                {"id": "22", "url": "https://api-v2.soundcloud.com/tracks/22"},
                {"id": "3", "url": "https://api-v2.soundcloud.com/tracks/3;calc"},
                {"id": "4", "url": "https://evil.example/x"}
            ]
        });
        let l = parse_sc_listing(&v);
        assert_eq!(
            l.songs,
            vec![
                ("1".to_string(), "https://soundcloud.com/a/one".to_string()),
                (
                    "22".to_string(),
                    "https://api-v2.soundcloud.com/tracks/22".to_string()
                )
            ]
        );
        let (id, t) = parse_sc_song(
            &json!({"id": 22, "title": "bleood (m4ri) - enamored with dread (prod. damian1k)", "uploader": "alpines 3",
                    "duration": 151.2, "webpage_url": "https://soundcloud.com/alpines3/enamored"}),
            true,
        )
        .unwrap();
        assert_eq!(id, "22");
        assert!(t.protected);
        assert_eq!(
            t.stream.unwrap().url,
            "https://soundcloud.com/alpines3/enamored"
        );
        assert_eq!(
            protected_ids("WARNING: [soundcloud] 1978284415: This video is DRM protected\nother"),
            vec!["1978284415"]
        );
    }
}
