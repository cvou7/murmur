//! YouTube Music's lyrics for a song's own video.
//!
//! Two requests the website and app make: `next` for the video gives the
//! song's lyrics page (a `MPLYt…` browse ID, missing when YouTube Music has
//! no lyrics), and `browse` on that page gives the lyrics. The phone app's
//! client gets synced lines where YouTube Music has them; the website's
//! client gets plain text with a "Source: …" line. No sign-in, no key.
//!
//! The lyrics belong to the video asked for, so there's nothing to match:
//! they're the song's own.

use std::time::Duration;

use murmur_core::names;
use serde_json::{json, Value};

use crate::lrc::{Line, Lyrics};

pub const DEFAULT_BASE: &str = "https://music.youtube.com/youtubei/v1";
/// The website's client (plain lyrics), as the search module uses it.
const WEB_NAME: &str = "WEB_REMIX";
const WEB_ID: &str = "67";
const WEB_VERSION: &str = "1.20260707.12.00";
/// The phone app's client, which also gets synced lyrics.
const APP_NAME: &str = "ANDROID_MUSIC";
const APP_ID: &str = "21";
const APP_VERSION: &str = "7.21.50";
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";
/// The search filter for catalog songs, not videos.
const SONGS: &str = "EgWKAQIIAWoKEAoQAxAEEAkQBQ==";
const TIMEOUT: Duration = Duration::from_secs(15);

/// A YouTube video ID: 11 characters of letters, digits, `-` and `_`.
pub fn is_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn context(app: bool) -> Value {
    let (name, version) = if app {
        (APP_NAME, APP_VERSION)
    } else {
        (WEB_NAME, WEB_VERSION)
    };
    json!({ "client": { "clientName": name, "clientVersion": version, "hl": "en", "gl": "US" } })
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

fn runs_text(v: Option<&Value>) -> String {
    let Some(v) = v else { return String::new() };
    if let Some(s) = v.get("simpleText").and_then(Value::as_str) {
        return s.to_string();
    }
    v.get("runs")
        .and_then(Value::as_array)
        .map(|rs| {
            rs.iter()
                .filter_map(|r| r.get("text").and_then(Value::as_str))
                .collect::<String>()
        })
        .unwrap_or_default()
}

/// The song's lyrics page from a `next` answer, if it has one.
pub fn lyrics_page(next: &Value) -> Option<String> {
    let mut ids = Vec::new();
    find_all(next, "browseId", &mut ids);
    ids.into_iter()
        .filter_map(Value::as_str)
        .find(|id| id.starts_with("MPLYt"))
        .map(str::to_string)
}

/// Synced lines from the phone app's answer.
pub fn parse_timed(v: &Value) -> Option<(Lyrics, Option<String>)> {
    let mut found = Vec::new();
    find_all(v, "timedLyricsData", &mut found);
    let data = found.into_iter().find_map(Value::as_array)?;
    let mut lines = Vec::new();
    for l in data {
        let text = l.get("lyricLine").and_then(Value::as_str).unwrap_or("");
        let start = l
            .get("cueRange")
            .and_then(|c| c.get("startTimeMilliseconds"))?;
        let ms = match start {
            Value::String(s) => s.parse::<f64>().ok()?,
            Value::Number(n) => n.as_f64()?,
            _ => return None,
        };
        // The app marks a pause with a music note.
        let text = if text.trim() == "♪" {
            ""
        } else {
            text.trim()
        };
        lines.push(Line::new(ms / 1000.0, text));
    }
    if lines.len() < 2 {
        return None;
    }
    let mut src = Vec::new();
    find_all(v, "sourceMessage", &mut src);
    let note = src
        .first()
        .map(|s| {
            s.as_str()
                .map(str::to_string)
                .unwrap_or_else(|| runs_text(Some(s)))
        })
        .filter(|s| !s.is_empty());
    Some((Lyrics::from_lines(lines), note))
}

/// Plain lyrics and their "Source: …" line from the website's answer.
pub fn parse_plain(v: &Value) -> Option<(Lyrics, Option<String>)> {
    let mut shelves = Vec::new();
    find_all(v, "musicDescriptionShelfRenderer", &mut shelves);
    let shelf = shelves.first()?;
    let text = runs_text(shelf.get("description"));
    let lyrics = Lyrics::from_plain(&text);
    if lyrics.is_empty() {
        return None;
    }
    let note = Some(runs_text(shelf.get("footer"))).filter(|s| !s.is_empty());
    Some((lyrics, note))
}

/// A song in a music site's catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    /// Its YouTube video, for one from YouTube Music.
    pub video_id: Option<String>,
    pub title: String,
    /// Several as "a, b".
    pub artist: String,
    pub album: Option<String>,
    pub duration: Option<f64>,
}

/// "2:41" in seconds.
fn length(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    parts.iter().try_fold(0.0, |t, p| {
        Some(t * 60.0 + f64::from(p.parse::<u32>().ok()?))
    })
}

/// The songs in a search answer. One whose artists are cut short ("2 more")
/// keeps the ones named.
pub fn parse_releases(v: &Value) -> Vec<Release> {
    let runs = |row: &Value, column: usize| -> Vec<Value> {
        row.pointer(&format!(
            "/flexColumns/{column}/musicResponsiveListItemFlexColumnRenderer/text/runs"
        ))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    };
    let text = |r: &Value| r["text"].as_str().unwrap_or("").to_string();
    let page = |r: &Value| {
        r.pointer("/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let mut rows = Vec::new();
    find_all(v, "musicResponsiveListItemRenderer", &mut rows);
    rows.into_iter()
        .filter_map(|row| {
            let video_id = row.pointer("/playlistItemData/videoId")?.as_str()?;
            let title = names::tidy(&runs(row, 0).iter().map(text).collect::<String>());
            let line = runs(row, 1);
            let of = |kind: &str| -> Vec<String> {
                line.iter()
                    .filter(|r| page(r).ends_with(kind))
                    .map(|r| names::tidy(&text(r)))
                    .filter(|t| !t.is_empty())
                    .collect()
            };
            let mut artists = of("_ARTIST");
            if artists.is_empty() {
                // An artist with no page of their own is plain words, first in line.
                artists = line
                    .split(|r| text(r).trim() == "•")
                    .map(|part| names::tidy(&part.iter().map(text).collect::<String>()))
                    .find(|t| !matches!(t.as_str(), "Song" | "Video" | "") && length(t).is_none())
                    .into_iter()
                    .collect();
            }
            (is_video_id(video_id) && !title.is_empty() && !artists.is_empty()).then(|| Release {
                video_id: Some(video_id.to_string()),
                title,
                artist: artists.join(names::ARTIST_JOIN),
                album: of("_ALBUM").into_iter().next(),
                duration: line.iter().find_map(|r| length(text(r).trim())),
            })
        })
        .collect()
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
}

impl Client {
    pub fn new(base: &str) -> Client {
        Client {
            http: reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .timeout(TIMEOUT)
                .build()
                .expect("HTTP client builds"),
            base: base.trim_end_matches('/').to_string(),
        }
    }

    async fn post(&self, endpoint: &str, app: bool, body: Value) -> anyhow::Result<Value> {
        let (id, version) = if app {
            (APP_ID, APP_VERSION)
        } else {
            (WEB_ID, WEB_VERSION)
        };
        let res = self
            .http
            .post(format!("{}/{endpoint}?prettyPrint=false", self.base))
            .header("Origin", "https://music.youtube.com")
            .header("X-YouTube-Client-Name", id)
            .header("X-YouTube-Client-Version", version)
            .json(&body)
            .send()
            .await?;
        if !res.status().is_success() {
            anyhow::bail!("YouTube Music answered {}", res.status());
        }
        Ok(res.json().await?)
    }

    /// The catalog's songs for some words.
    pub async fn search(&self, words: &str) -> anyhow::Result<Vec<Release>> {
        let body = json!({ "context": context(false), "query": words, "params": SONGS });
        Ok(parse_releases(&self.post("search", false, body).await?))
    }

    /// The video's lyrics, synced when YouTube Music has them, with the
    /// source line. `None` when the song has no lyrics there.
    pub async fn find(&self, video_id: &str) -> anyhow::Result<Option<(Lyrics, Option<String>)>> {
        if !is_video_id(video_id) {
            return Ok(None);
        }
        let next = self
            .post(
                "next",
                false,
                json!({ "context": context(false), "videoId": video_id, "isAudioOnly": true }),
            )
            .await?;
        let Some(page) = lyrics_page(&next) else {
            return Ok(None);
        };
        // Synced first; the phone client is the only one that has them, and
        // it can refuse without that meaning anything.
        match self
            .post(
                "browse",
                true,
                json!({ "context": context(true), "browseId": page }),
            )
            .await
        {
            Ok(v) => {
                if let Some(found) = parse_timed(&v) {
                    return Ok(Some(found));
                }
                if let Some(found) = parse_plain(&v) {
                    return Ok(Some(found));
                }
            }
            Err(e) => tracing::debug!(error = %e, "YouTube Music's app client gave no lyrics"),
        }
        let v = self
            .post(
                "browse",
                false,
                json!({ "context": context(false), "browseId": page }),
            )
            .await?;
        Ok(parse_plain(&v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_catalog_songs() {
        let run = |t: &str, page: Option<&str>| match page {
            Some(p) => {
                json!({"text": t, "navigationEndpoint": {"browseEndpoint": {"browseEndpointContextSupportedConfigs":
                {"browseEndpointContextMusicConfig": {"pageType": p}}}}})
            }
            None => json!({"text": t}),
        };
        let column = |runs: Vec<Value>| json!({"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": runs}}});
        let row = |id: &str, title: &str, line: Vec<Value>| {
            json!({"musicResponsiveListItemRenderer": {"playlistItemData": {"videoId": id},
                "flexColumns": [column(vec![run(title, None)]), column(line)]}})
        };
        let v = json!({"contents": [
            row("abcdefghijk", "Pinterest", vec![
                run("A", Some("MUSIC_PAGE_TYPE_ARTIST")), run(" & ", None), run("B", Some("MUSIC_PAGE_TYPE_ARTIST")),
                run(" • ", None), run("Tape", Some("MUSIC_PAGE_TYPE_ALBUM")), run(" • ", None), run("1:43", None),
            ]),
            row("bbbbbbbbbbb", "Pageless", vec![run("C", None), run(" • ", None), run("2:00", None)]),
            row("bad id", "Nope", vec![run("D", None)]),
        ]});
        let found = parse_releases(&v);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].artist, "A, B");
        assert_eq!(found[0].album.as_deref(), Some("Tape"));
        assert_eq!(found[0].duration, Some(103.0));
        assert_eq!(found[1].artist, "C");
    }

    #[test]
    fn finds_the_lyrics_page() {
        let next = json!({"contents": {"singleColumnMusicWatchNextResultsRenderer": {"tabbedRenderer": {"watchNextTabbedResultsRenderer": {"tabs": [
            {"tabRenderer": {"title": "Up next", "endpoint": {"browseEndpoint": {"browseId": "MPREb_x"}}}},
            {"tabRenderer": {"title": "Lyrics", "endpoint": {"browseEndpoint": {"browseId": "MPLYt_abc"}}}},
            {"tabRenderer": {"title": "Related", "endpoint": {"browseEndpoint": {"browseId": "MPTRt_abc"}}}}
        ]}}}}});
        assert_eq!(lyrics_page(&next).as_deref(), Some("MPLYt_abc"));
        let none = json!({"tabs": [{"tabRenderer": {"title": "Lyrics", "unselectable": true}}]});
        assert_eq!(lyrics_page(&none), None);
    }

    #[test]
    fn reads_synced_lines() {
        let v = json!({"contents": {"elementRenderer": {"newElement": {"type": {"componentType": {"model": {"timedLyricsModel": {"lyricsData": {
            "timedLyricsData": [
                {"lyricLine": "first", "cueRange": {"startTimeMilliseconds": "1500", "endTimeMilliseconds": "3000"}},
                {"lyricLine": "♪", "cueRange": {"startTimeMilliseconds": "3000", "endTimeMilliseconds": "4000"}},
                {"lyricLine": "second", "cueRange": {"startTimeMilliseconds": "4000", "endTimeMilliseconds": "6000"}}
            ],
            "sourceMessage": "Source: LyricFind"
        }}}}}}}}});
        let (l, note) = parse_timed(&v).unwrap();
        let s = l.synced.unwrap();
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].time, 1.5);
        assert_eq!(s[1].text, "");
        assert_eq!(note.as_deref(), Some("Source: LyricFind"));
    }

    #[test]
    fn reads_plain_lyrics() {
        let v = json!({"contents": {"sectionListRenderer": {"contents": [{"musicDescriptionShelfRenderer": {
            "description": {"runs": [{"text": "line one\nline two"}]},
            "footer": {"runs": [{"text": "Source: Musixmatch"}]}
        }}]}}});
        let (l, note) = parse_plain(&v).unwrap();
        assert_eq!(l.plain, "line one\nline two");
        assert!(l.synced.is_none());
        assert_eq!(note.as_deref(), Some("Source: Musixmatch"));
    }

    #[test]
    fn video_ids_are_checked() {
        assert!(is_video_id("dQw4w9WgXcQ"));
        assert!(!is_video_id("dQw4w9WgXc"));
        assert!(!is_video_id("dQw4w9WgX/Q"));
    }
}
