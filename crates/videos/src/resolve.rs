//! A video's picture and sound addresses, read with yt-dlp.
//!
//! yt-dlp gets a link this module built from a video id and fixed options,
//! nothing from a request. The addresses it answers with are only ever
//! fetched when they're YouTube's own video servers.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use murmur_core::module::BoxFuture;
use murmur_core::process::hide_window;
use murmur_core::ready::opens_in;
use murmur_core::tools::{Tool, Tools};
use serde_json::Value;

use crate::proxy;

/// Up to 1080p as separate picture and sound, in formats a web view plays
/// (H.264 and AAC); else one file with both.
const FORMAT: &str = "bv*[height<=1080][vcodec^=avc1][protocol=https]+ba[ext=m4a][protocol=https]/b[height<=1080][ext=mp4][protocol=https]";

/// One address to fetch, with the headers yt-dlp says to send.
#[derive(Debug, Clone, PartialEq)]
pub struct Stream {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Streams {
    pub video: Stream,
    /// None when `video` carries its own sound.
    pub audio: Option<Stream>,
}

pub trait Resolver: Send + Sync {
    fn streams(&self, video_id: String) -> BoxFuture<'_, Result<Streams>>;
    /// YouTube refused an address of this video: read them another way next.
    fn refused(&self, _video_id: &str) {}
}

/// `fast` asks as YouTube's Vision Pro app: no script to solve and no wait
/// before the addresses work. It can't get every video.
pub fn args(js_runtime: Option<OsString>, video_id: &str, fast: bool) -> Vec<OsString> {
    let mut a: Vec<OsString> = [
        "--ignore-config",
        "--no-playlist",
        "--no-colors",
        "--no-warnings",
        "--encoding",
        "utf-8",
        "--skip-download",
        "--dump-single-json",
        "--format",
        FORMAT,
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    if fast {
        a.push("--extractor-args".into());
        a.push("youtube:player_client=visionos".into());
    }
    if let Some(js) = js_runtime {
        a.push("--js-runtimes".into());
        a.push(js);
    }
    a.push("--".into());
    a.push(format!("https://www.youtube.com/watch?v={video_id}").into());
    a
}

fn stream(f: &Value) -> Result<Stream> {
    let url = f
        .get("url")
        .and_then(Value::as_str)
        .context("yt-dlp gave no address")?;
    let ours = reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str()
                .is_some_and(|h| h.ends_with(".googlevideo.com"))
    });
    if !ours {
        bail!("yt-dlp gave an address that isn't YouTube's video server");
    }
    let headers = f
        .get("http_headers")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default();
    Ok(Stream {
        url: url.to_string(),
        headers,
    })
}

pub fn parse(v: &Value) -> Result<Streams> {
    match v.get("requested_formats").and_then(Value::as_array) {
        Some(f) if f.len() == 2 => Ok(Streams {
            video: stream(&f[0])?,
            audio: Some(stream(&f[1])?),
        }),
        _ => Ok(Streams {
            video: stream(v)?,
            audio: None,
        }),
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// The config's paths, when set.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct VideosConfig {
    pub yt_dlp: Option<String>,
    pub node: Option<String>,
}

pub struct YtDlp {
    pub tools: Arc<Tools>,
    pub config: VideosConfig,
    pub http: reqwest::Client,
    /// Videos whose fast addresses were refused.
    pub slow: Mutex<HashSet<String>>,
}

impl YtDlp {
    fn program(&self) -> Result<std::path::PathBuf> {
        self.tools
            .find(Tool::YtDlp, self.config.yt_dlp.as_deref())
            .map(|l| l.path)
            .map_err(anyhow::Error::msg)
    }

    /// The fast way first. The usual way when that fails, gives only the
    /// poorer single file, or an address that doesn't open.
    async fn find(&self, program: &Path, video_id: &str) -> Result<Streams> {
        if lock(&self.slow).contains(video_id) {
            return self.run(program, video_id, false).await;
        }
        match self.run(program, video_id, true).await {
            Ok(s) if self.both_open(&s).await => Ok(s),
            // A bot check is about the connection: asking again only adds to it.
            Err(e) if format!("{e:#}").contains("not a bot") => Err(e),
            _ => self.run(program, video_id, false).await,
        }
    }

    /// Whether the picture and the sound apart from it both open.
    async fn both_open(&self, s: &Streams) -> bool {
        match &s.audio {
            Some(a) => {
                proxy::opens(&self.http, &s.video).await && proxy::opens(&self.http, a).await
            }
            None => false,
        }
    }

    async fn run(&self, program: &Path, video_id: &str, fast: bool) -> Result<Streams> {
        let js = self
            .tools
            .js_runtime(self.config.node.as_deref())
            .ok()
            .map(|l| l.js_runtime_arg());
        let mut cmd = tokio::process::Command::new(program);
        cmd.args(args(js, video_id, fast))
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
        let answer: Value = serde_json::from_slice(&out.stdout)?;
        let streams = parse(&answer)?;
        tokio::time::sleep(opens_in(&answer)).await;
        Ok(streams)
    }
}

impl Resolver for YtDlp {
    fn streams(&self, video_id: String) -> BoxFuture<'_, Result<Streams>> {
        Box::pin(async move {
            let program = self.program()?;
            let r = self.find(&program, &video_id).await;
            if let Err(e) = &r {
                self.tools.yt_dlp_failed(&program, &format!("{e:#}"));
            }
            r
        })
    }

    fn refused(&self, video_id: &str) {
        lock(&self.slow).insert(video_id.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_link_is_built_here_and_comes_last() {
        let a = args(None, "dQw4w9WgXcQ", true);
        let n = a.len();
        assert_eq!(a[n - 2], "--");
        assert_eq!(a[n - 1], "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
        assert_eq!(a[0], "--ignore-config");
    }

    #[test]
    fn only_youtubes_video_servers_are_fetched() {
        let f = |url: &str| json!({ "url": url, "http_headers": { "User-Agent": "x" } });
        let good = "https://rr1---sn-a.googlevideo.com/videoplayback?x=1";
        let s = parse(&json!({ "requested_formats": [f(good), f(good)] })).unwrap();
        assert!(s.audio.is_some());
        assert_eq!(s.video.headers, [("User-Agent".into(), "x".into())]);
        assert!(parse(&f(good)).unwrap().audio.is_none());
        for bad in [
            "http://rr1.googlevideo.com/x",
            "https://googlevideo.com.evil.example/x",
            "https://127.0.0.1/x",
            "file:///etc/passwd",
        ] {
            assert!(parse(&f(bad)).is_err(), "{bad}");
        }
    }
}
