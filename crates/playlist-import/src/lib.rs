//! Playlist import module.
//!
//! Turns a public playlist link from YouTube / YouTube Music, SoundCloud,
//! Spotify or Apple Music into a Murmur playlist. This module reads the
//! playlist (yt-dlp for YouTube and SoundCloud, the public web page for
//! Spotify and Apple Music: no sign-in, no API) and matches each song to the
//! library, exactly. Finding streams for Spotify and Apple Music songs goes
//! through the search module's routes from the UI, which passes the results
//! back here to be judged by the same rule ([`judge`]); modules never call
//! each other.
//!
//! Nothing is saved until the user has reviewed it and pressed Import. The
//! playlist and library entries are made by the UI through their own routes,
//! then recorded here so Undo removes exactly that.

pub mod apple;
pub mod jobs;
pub mod judge;
pub mod link;
mod routes;
pub mod source;
pub mod spotify;
pub mod store;
pub mod ytdlp;

use std::ffi::OsString;
use std::sync::Arc;
use std::time::Duration;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::process::hide_window;
use murmur_core::tools::Tool;
use murmur_core::{CoreContext, Database, Module, Tools};
use serde::Deserialize;

use crate::source::{Fetch, Output};

pub const NAME: &str = "playlist_import";

/// The `[playlist_import]` section of the config file.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ImportConfig {
    /// yt-dlp reads YouTube and SoundCloud playlists.
    pub yt_dlp: String,
}

impl Default for ImportConfig {
    fn default() -> Self {
        ImportConfig {
            yt_dlp: "yt-dlp".into(),
        }
    }
}

/// Largest page read (Apple Music's pages for long playlists are big).
const MAX_PAGE: usize = 12 * 1024 * 1024;
const PAGE_TIMEOUT: Duration = Duration::from_secs(30);
/// A listing of a long playlist, or a batch of SoundCloud songs.
const YT_DLP_TIMEOUT: Duration = Duration::from_secs(180);
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/138.0 Safari/537.36";

struct Live {
    http: reqwest::Client,
    yt_dlp: String,
    tools: Arc<Tools>,
}

impl Fetch for Live {
    fn page(&self, url: String) -> BoxFuture<'_, anyhow::Result<String>> {
        Box::pin(async move {
            let res = self
                .http
                .get(&url)
                .header("Accept-Language", "en-US,en;q=0.8")
                .send()
                .await?;
            let status = res.status();
            if !status.is_success() {
                anyhow::bail!("the site answered {status}");
            }
            let bytes = res.bytes().await?;
            if bytes.len() > MAX_PAGE {
                anyhow::bail!("the page was larger than expected");
            }
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        })
    }

    fn yt_dlp(&self, args: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Output>> {
        Box::pin(async move {
            let path = self
                .tools
                .find(Tool::YtDlp, Some(&self.yt_dlp))
                .map_err(|e| {
                    anyhow::anyhow!("{e} It's needed to read YouTube and SoundCloud playlists.")
                })?
                .path;
            let mut cmd = tokio::process::Command::new(&path);
            cmd.args(args)
                .env("PYTHONIOENCODING", "utf-8")
                .env("PYTHONUTF8", "1")
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true);
            hide_window(&mut cmd);
            let out = tokio::time::timeout(YT_DLP_TIMEOUT, cmd.output())
                .await
                .map_err(|_| {
                    anyhow::anyhow!(
                        "yt-dlp took longer than {} seconds",
                        YT_DLP_TIMEOUT.as_secs()
                    )
                })?
                .map_err(|e| anyhow::anyhow!("yt-dlp could not be started: {e}"))?;
            let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
            // With --ignore-errors a run can fail for one song and still
            // print the rest: only a run with nothing printed failed.
            if !out.status.success() && stdout.trim().is_empty() {
                let line = stderr
                    .lines()
                    .rev()
                    .find(|l| l.contains("ERROR"))
                    .map(|l| l.trim().trim_start_matches("ERROR:").trim().to_string())
                    .unwrap_or_else(|| format!("yt-dlp exited with {}", out.status));
                self.tools.yt_dlp_failed(&path, &line);
                anyhow::bail!("{line}");
            }
            Ok(Output { stdout, stderr })
        })
    }
}

#[derive(Clone)]
pub struct PlaylistImport {
    db: Arc<Database>,
    fetch: Arc<dyn Fetch>,
    jobs: jobs::Jobs,
}

impl PlaylistImport {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<PlaylistImport> {
        let cfg: ImportConfig = ctx.config.module_section(NAME)?;
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(PAGE_TIMEOUT)
            .build()?;
        let live = Live {
            http,
            yt_dlp: cfg.yt_dlp,
            tools: ctx.tools.clone(),
        };
        Self::start_with(ctx.db.clone(), Arc::new(live))
    }

    pub fn start_with(db: Arc<Database>, fetch: Arc<dyn Fetch>) -> anyhow::Result<PlaylistImport> {
        db.migrate(NAME, store::MIGRATIONS)?;
        Ok(PlaylistImport {
            db,
            fetch,
            jobs: jobs::Jobs::default(),
        })
    }
}

impl Module for PlaylistImport {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async {
            ModuleHealth {
                ok: true,
                details: serde_json::json!({}),
            }
        })
    }
}
