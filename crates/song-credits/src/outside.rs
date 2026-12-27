//! What the module asks the outside world: yt-dlp for the song's own page,
//! and MusicBrainz. Tests answer from saved values.

use std::ffi::OsString;
use std::sync::Arc;
use std::time::Duration;

use murmur_core::module::BoxFuture;
use murmur_core::process::hide_window;
use murmur_core::tools::Tool;
use murmur_core::{pacing, Tools};
use serde_json::Value;

pub trait Outside: Send + Sync {
    /// yt-dlp's details for one song page (no audio). `url` was cleaned by
    /// `source_url`.
    fn page(&self, url: String) -> BoxFuture<'_, anyhow::Result<Value>>;
    /// One MusicBrainz request (`path` under ws/2). `None` for 404.
    fn musicbrainz(
        &self,
        path: String,
        query: Vec<(&'static str, String)>,
    ) -> BoxFuture<'_, anyhow::Result<Option<Value>>>;
}

const MB_BASE: &str = "https://musicbrainz.org/ws/2/";
const USER_AGENT: &str = concat!(
    "Murmur/",
    env!("CARGO_PKG_VERSION"),
    " (personal music player)"
);
const TIMEOUT: Duration = Duration::from_secs(15);
const YT_DLP_TIMEOUT: Duration = Duration::from_secs(60);

pub struct Live {
    http: reqwest::Client,
    tools: Arc<Tools>,
}

impl Live {
    pub fn new(tools: Arc<Tools>) -> Live {
        Live {
            http: reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .timeout(TIMEOUT)
                .build()
                .expect("HTTP client builds"),
            tools,
        }
    }

    async fn json(
        &self,
        url: String,
        query: &[(&str, String)],
        service: &str,
    ) -> anyhow::Result<Option<Value>> {
        let res = self.http.get(url).query(query).send().await?;
        let status = res.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            anyhow::bail!("{service} answered {status}");
        }
        Ok(Some(res.json().await?))
    }
}

impl Outside for Live {
    fn page(&self, url: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move {
            let path = self
                .tools
                .find(Tool::YtDlp, None)
                .map_err(|e| anyhow::anyhow!(e))?
                .path;
            let mut args: Vec<OsString> = [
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
            args.push(url.into());
            let mut cmd = tokio::process::Command::new(&path);
            cmd.args(args)
                .env("PYTHONIOENCODING", "utf-8")
                .env("PYTHONUTF8", "1")
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true);
            hide_window(&mut cmd);
            let out = tokio::time::timeout(YT_DLP_TIMEOUT, cmd.output())
                .await
                .map_err(|_| anyhow::anyhow!("the site took too long to answer"))??;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                let line = err.lines().rev().find(|l| l.contains("ERROR"));
                anyhow::bail!("yt-dlp: {}", line.unwrap_or("it failed").trim());
            }
            Ok(serde_json::from_slice(&out.stdout)?)
        })
    }

    fn musicbrainz(
        &self,
        path: String,
        mut query: Vec<(&'static str, String)>,
    ) -> BoxFuture<'_, anyhow::Result<Option<Value>>> {
        Box::pin(async move {
            query.push(("fmt", "json".into()));
            let mut tries = 0;
            loop {
                pacing::MUSICBRAINZ.wait().await;
                let res = self
                    .json(format!("{MB_BASE}{path}"), &query, "MusicBrainz")
                    .await;
                match res {
                    // MusicBrainz answers 503 (or 502, 504) when it's busy.
                    Err(e)
                        if tries < 2
                            && ["502", "503", "504"]
                                .iter()
                                .any(|c| e.to_string().contains(c)) =>
                    {
                        tries += 1;
                        tokio::time::sleep(Duration::from_secs(2 * tries)).await;
                    }
                    r => return r,
                }
            }
        })
    }
}
