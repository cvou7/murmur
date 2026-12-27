//! A stream's title, artist, cover and length, read with yt-dlp.
//!
//! mpv's ytdl hook runs yt-dlp itself to get the audio. This separate,
//! metadata-only run fills in the queue and the now-playing panel. Only a
//! cleaned link ever reaches yt-dlp, after `--`, with fixed options.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use murmur_core::process::hide_window;
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StreamInfo {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
}

/// `js_runtime` is yt-dlp's `--js-runtimes` value, such as `deno:C:\...`.
pub fn info_args(js_runtime: Option<&OsStr>, url: &str) -> Vec<OsString> {
    let mut a: Vec<OsString> = [
        "--ignore-config",
        "--no-playlist",
        "--no-colors",
        "--no-warnings",
        "--encoding",
        "utf-8",
        "--skip-download",
        "--dump-single-json",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    if let Some(js) = js_runtime {
        a.push("--js-runtimes".into());
        a.push(js.into());
    }
    a.push("--".into());
    a.push(url.into());
    a
}

pub async fn fetch(yt_dlp: &Path, js_runtime: Option<&OsStr>, url: &str) -> Result<StreamInfo> {
    let mut cmd = tokio::process::Command::new(yt_dlp);
    cmd.args(info_args(js_runtime, url))
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    hide_window(&mut cmd);
    let out = tokio::time::timeout(Duration::from_secs(60), cmd.output())
        .await
        .context("yt-dlp took too long")?
        .context("starting yt-dlp")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        bail!(
            "{}",
            err.lines()
                .rev()
                .find(|l| l.contains("ERROR"))
                .unwrap_or("yt-dlp failed")
                .trim()
        );
    }
    Ok(parse(&serde_json::from_slice(&out.stdout)?))
}

pub fn parse(v: &Value) -> StreamInfo {
    let s = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    StreamInfo {
        // YouTube Music and SoundCloud fill `track`/`artist` for songs;
        // plain videos only have the video title and channel.
        title: s("track").or_else(|| s("title")),
        artist: s("artist")
            .or_else(|| s("creator"))
            .or_else(|| s("uploader"))
            .or_else(|| s("channel")),
        duration: v.get("duration").and_then(Value::as_f64),
        thumbnail: s("thumbnail").filter(|t| t.starts_with("https://")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn song_fields_win_over_video_fields() {
        let i = parse(&json!({
            "title": "ARTIST - Song (Official Video)",
            "track": "Song",
            "artist": "Artist",
            "uploader": "ArtistVEVO",
            "duration": 201.5,
            "thumbnail": "https://i.ytimg.com/vi/x/maxresdefault.jpg",
        }));
        assert_eq!(i.title.as_deref(), Some("Song"));
        assert_eq!(i.artist.as_deref(), Some("Artist"));
        assert_eq!(i.duration, Some(201.5));
        let v = parse(&json!({"title": "A video", "uploader": "someone", "thumbnail": "http://x"}));
        assert_eq!(v.title.as_deref(), Some("A video"));
        assert_eq!(v.artist.as_deref(), Some("someone"));
        assert_eq!(v.thumbnail, None, "only https covers");
    }

    #[test]
    fn the_link_comes_last_after_a_separator() {
        let a = info_args(None, "https://soundcloud.com/a/b");
        let n = a.len();
        assert_eq!(a[n - 2], "--");
        assert_eq!(a[n - 1], "https://soundcloud.com/a/b");
        assert!(a.contains(&OsString::from("--ignore-config")));
    }
}
