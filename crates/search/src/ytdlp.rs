//! The yt-dlp searches this module runs: SoundCloud, and YouTube Music's
//! titles-only fallback.
//!
//! Every option is fixed here. The only value from a request is the query,
//! normalized by [`crate::query`], and it only ever appears inside the search
//! term after `--` (`scsearch20:<query>` or a YouTube Music search link), so
//! yt-dlp can never read it as an option.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use murmur_core::process::hide_window;
use murmur_core::source_url;
use serde_json::Value;

use crate::SearchResult;

pub const TIMEOUT: Duration = Duration::from_secs(30);
/// Looking up a page of SoundCloud songs one by one takes longer.
pub const DETAILS_TIMEOUT: Duration = Duration::from_secs(90);

/// Details for SoundCloud songs by their numeric IDs (a playlist's songs the
/// set page didn't name). The links are built here from checked digits, and
/// no audio formats are read (`formats=none`), so nothing is downloaded.
pub fn sc_details_args(ids: &[String]) -> Vec<OsString> {
    let mut a: Vec<OsString> = [
        "--ignore-config",
        "--no-colors",
        "--no-warnings",
        "--encoding",
        "utf-8",
        "--skip-download",
        "--ignore-no-formats-error",
        "--ignore-errors",
        "--extractor-args",
        "soundcloud:formats=none",
        "--dump-json",
        "--",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    for id in ids {
        if !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit()) {
            a.push(format!("https://api-v2.soundcloud.com/tracks/{id}").into());
        }
    }
    a
}

/// One SoundCloud song from a `--dump-json` line.
pub fn parse_sc_details(e: &Value) -> Option<SearchResult> {
    let v = serde_json::json!({ "entries": [e] });
    parse_soundcloud(&v, 1).into_iter().next()
}

/// One song's details from its own page, for a link the user pasted in the
/// search box. The link is the cleaned one built by [`source_url::clean`];
/// no audio is read.
pub fn song_args(url: &str) -> Vec<OsString> {
    let mut a: Vec<OsString> = [
        "--ignore-config",
        "--no-colors",
        "--no-warnings",
        "--encoding",
        "utf-8",
        "--skip-download",
        "--no-playlist",
        "--ignore-no-formats-error",
        "--extractor-args",
        "soundcloud:formats=none",
        "--dump-single-json",
        "--",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    a.push(url.into());
    a
}

/// The song a pasted link names, from yt-dlp's answer for its page.
pub fn parse_link_song(v: &Value, clean: &source_url::CleanUrl) -> Option<SearchResult> {
    if clean.site == source_url::Site::Soundcloud {
        return parse_sc_details(v);
    }
    let s = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let title = s("track").or_else(|| s("title"))?.to_string();
    let artist = s("artist")
        .map(str::to_string)
        .or_else(|| {
            let names: Vec<&str> = v
                .get("artists")
                .and_then(Value::as_array)?
                .iter()
                .filter_map(Value::as_str)
                .collect();
            (!names.is_empty()).then(|| names.join(", "))
        })
        .or_else(|| {
            s("channel")
                .or_else(|| s("uploader"))
                .map(|c| c.trim_end_matches(" - Topic").to_string())
        });
    Some(SearchResult {
        url: clean.url.clone(),
        source_id: clean
            .source_id
            .clone()
            .or_else(|| s("id").map(str::to_string))?,
        title,
        artist,
        album: s("album").map(str::to_string),
        duration: v.get("duration").and_then(Value::as_f64),
        cover_url: s("thumbnail")
            .filter(|u| u.starts_with("https://"))
            .map(str::to_string),
        ..Default::default()
    })
}

/// Flat search: one listing request, no per-song lookups.
fn args(term: String, limit: usize) -> Vec<OsString> {
    let mut a: Vec<OsString> = [
        "--ignore-config",
        "--no-colors",
        "--no-warnings",
        "--encoding",
        "utf-8",
        "--flat-playlist",
        "--playlist-end",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    a.push(limit.to_string().into());
    a.push("--dump-single-json".into());
    a.push("--".into());
    a.push(term.into());
    a
}

pub fn soundcloud_args(query: &str, limit: usize) -> Vec<OsString> {
    args(format!("scsearch{limit}:{query}"), limit)
}

/// A flat listing of a page yt-dlp reads as a playlist (a SoundCloud
/// account's uploads). The link is built by the caller from a checked ID.
pub fn listing_args(url: &str, limit: usize) -> Vec<OsString> {
    args(url.to_string(), limit)
}

pub fn ytmusic_fallback_args(search_url: &str, limit: usize) -> Vec<OsString> {
    args(search_url.to_string(), limit)
}

pub async fn run(yt_dlp: &Path, args: Vec<OsString>) -> anyhow::Result<Value> {
    // Several songs' details come as one JSON object per line.
    let many = args.iter().any(|a| a == "--dump-json");
    let mut cmd = tokio::process::Command::new(yt_dlp);
    cmd.args(args)
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    hide_window(&mut cmd);
    let limit = if many { DETAILS_TIMEOUT } else { TIMEOUT };
    let out = tokio::time::timeout(limit, cmd.output())
        .await
        .map_err(|_| anyhow::anyhow!("yt-dlp took longer than {} seconds", limit.as_secs()))?
        .map_err(|e| anyhow::anyhow!("yt-dlp could not be started: {e}"))?;
    if many {
        // One unavailable song fails the run but not the others.
        let items: Vec<Value> = serde_json::Deserializer::from_slice(&out.stdout)
            .into_iter::<Value>()
            .filter_map(Result::ok)
            .collect();
        if !items.is_empty() || out.status.success() {
            return Ok(Value::Array(items));
        }
    }
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err
            .lines()
            .rev()
            .find(|l| l.contains("ERROR"))
            .map(|l| l.trim().trim_start_matches("ERROR:").trim().to_string())
            .unwrap_or_else(|| format!("yt-dlp exited with {}", out.status));
        anyhow::bail!("{line}");
    }
    serde_json::from_slice(&out.stdout)
        .map_err(|e| anyhow::anyhow!("yt-dlp printed something that isn't JSON: {e}"))
}

/// The calendar date of a Unix time, in UTC (days to a civil date, Howard
/// Hinnant's method). Times before 1900 or after 2200 are taken as wrong.
fn civil(ts: i64) -> Option<(u16, u32, u32)> {
    let z = ts.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (1900..=2200)
        .contains(&year)
        .then_some((year as u16, month as u32, day as u32))
}

/// The calendar year of a Unix time, in UTC.
pub(crate) fn year_of(ts: i64) -> Option<u16> {
    civil(ts).map(|(y, _, _)| y)
}

/// The date of a Unix time, in UTC, as "2025-05-16".
pub(crate) fn date_of(ts: i64) -> Option<String> {
    civil(ts).map(|(y, m, d)| format!("{y:04}-{m:02}-{d:02}"))
}

/// When a SoundCloud track came out: its release date, else its upload.
fn released_at(e: &Value) -> Option<i64> {
    ["release_timestamp", "timestamp"]
        .iter()
        .find_map(|k| e.get(*k).and_then(Value::as_i64))
}

/// SoundCloud tracks from a flat `scsearch`.
pub fn parse_soundcloud(v: &Value, limit: usize) -> Vec<SearchResult> {
    let entries = v.get("entries").and_then(Value::as_array);
    let mut out: Vec<SearchResult> = Vec::new();
    for e in entries.into_iter().flatten() {
        if out.len() >= limit {
            break;
        }
        let s = |k: &str| {
            e.get(k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        // The page link; the entry's own `url` points at the API.
        let Some(clean) = s("webpage_url").and_then(|u| source_url::clean(u).ok()) else {
            continue;
        };
        let id = match e.get("id") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => continue,
        };
        if out.iter().any(|o| o.source_id == id) {
            continue;
        }
        // The credited artist when the uploader filled it in, else the uploader.
        let artist = e
            .get("artists")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| s("uploader"))
            .map(str::to_string);
        out.push(SearchResult {
            url: clean.url,
            source_id: id,
            title: s("title").unwrap_or("Untitled").to_string(),
            artist,
            album: None,
            duration: e.get("duration").and_then(Value::as_f64),
            cover_url: soundcloud_cover(e),
            artist_page: s("uploader_url").and_then(soundcloud_profile),
            year: released_at(e).and_then(year_of),
            released: released_at(e).and_then(date_of),
            ..Default::default()
        });
    }
    out
}

/// The uploader's profile page, from `https://soundcloud.com/<name>`.
pub(crate) fn soundcloud_profile(url: &str) -> Option<crate::pages::ArtistKey> {
    match crate::pages::page_for_link(url)? {
        crate::pages::Page::Artist { site, id } => Some(crate::pages::ArtistKey { site, id }),
        _ => None,
    }
}

fn soundcloud_cover(e: &Value) -> Option<String> {
    let thumbs: Vec<&str> = e
        .get("thumbnails")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|t| t.get("url").and_then(Value::as_str))
        .filter(|u| u.starts_with("https://"))
        .collect();
    thumbs
        .iter()
        .find(|u| u.contains("t500x500"))
        .or_else(|| thumbs.iter().find(|u| u.contains("t300x300")))
        .or_else(|| thumbs.last())
        .map(|u| u.to_string())
        .or_else(|| {
            e.get("thumbnail")
                .and_then(Value::as_str)
                .filter(|u| u.starts_with("https://"))
                .map(str::to_string)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn years_from_unix_times() {
        assert_eq!(year_of(1_747_353_600), Some(2025)); // 2025-05-16
        assert_eq!(year_of(1_735_689_599), Some(2024)); // 2024-12-31 23:59:59
        assert_eq!(year_of(1_735_689_600), Some(2025));
        assert_eq!(year_of(951_782_400), Some(2000)); // 2000-02-29
        assert_eq!(year_of(-5_000_000_000), None);
        assert_eq!(date_of(1_747_353_600).as_deref(), Some("2025-05-16"));
        assert_eq!(date_of(951_782_400).as_deref(), Some("2000-02-29"));
        assert_eq!(date_of(1_735_689_599).as_deref(), Some("2024-12-31"));
    }

    #[test]
    fn the_query_stays_inside_the_search_term() {
        let a = soundcloud_args("--exec calc.exe", 20);
        let n = a.len();
        assert_eq!(a[n - 2], "--");
        assert_eq!(a[n - 1], "scsearch20:--exec calc.exe");
        assert!(a.contains(&OsString::from("--ignore-config")));
        assert!(!a.iter().any(|x| x == "--exec"));
        let f = ytmusic_fallback_args("https://music.youtube.com/search?q=x#songs", 5);
        assert_eq!(f[f.len() - 2], "--");
        assert_eq!(f[f.len() - 1], "https://music.youtube.com/search?q=x#songs");
    }

    #[test]
    fn a_pasted_youtube_music_song() {
        let clean =
            source_url::clean("https://music.youtube.com/watch?v=dQw4w9WgXcQ&si=x").unwrap();
        let v = serde_json::json!({
            "id": "dQw4w9WgXcQ", "title": "Never Gonna Give You Up", "track": "Never Gonna Give You Up",
            "artists": ["Rick Astley"], "album": "Whenever You Need Somebody", "duration": 213.0,
            "channel": "Rick Astley - Topic", "thumbnail": "https://i.ytimg.com/vi/x/hq.jpg"
        });
        let r = parse_link_song(&v, &clean).unwrap();
        assert_eq!(r.url, "https://music.youtube.com/watch?v=dQw4w9WgXcQ");
        assert_eq!(r.source_id, "dQw4w9WgXcQ");
        assert_eq!(r.artist.as_deref(), Some("Rick Astley"));
        assert_eq!(r.album.as_deref(), Some("Whenever You Need Somebody"));
        let up = serde_json::json!({"id": "dQw4w9WgXcQ", "title": "A song", "channel": "Someone - Topic"});
        assert_eq!(
            parse_link_song(&up, &clean).unwrap().artist.as_deref(),
            Some("Someone")
        );
    }

    #[test]
    fn soundcloud_results() {
        let path = format!(
            "{}/tests/fixtures/soundcloud.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let r = parse_soundcloud(&v, 20);
        assert_eq!(r.len(), 2, "the set is skipped");
        assert_eq!(r[0].title, "enamored with dread (prod. damian1k)");
        assert_eq!(
            r[0].artist.as_deref(),
            Some("bleood (m4ri)"),
            "credited artist, not the reposter"
        );
        assert_eq!(r[0].source_id, "1145558242");
        assert_eq!(
            r[0].url,
            "https://soundcloud.com/alpines3/enamored-with-dread"
        );
        assert_eq!(r[0].duration, Some(154.3));
        assert_eq!(
            r[0].cover_url.as_deref(),
            Some("https://i1.sndcdn.com/artworks-abc-t300x300.jpg")
        );
        assert_eq!(r[1].title, "plain upload");
        assert_eq!(r[1].artist.as_deref(), Some("someone"));
        assert_eq!(r[1].source_id, "22");
        assert_eq!(r[1].cover_url, None);
        assert_eq!(parse_soundcloud(&v, 1).len(), 1);
    }
}
