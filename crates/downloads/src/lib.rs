//! Downloads module.
//!
//! Takes a YouTube, YouTube Music or SoundCloud link, downloads the song with
//! yt-dlp into the library folder in its source format, and records the job
//! and the track. Depends only on `murmur-core`.
//!
//! A job goes through two yt-dlp runs: first it reads the song's metadata
//! (no download) so the archive can be checked by source ID, then it downloads
//! from that saved metadata. The archive is the core `tracks` table, keyed by
//! `(source, source_id)`, so any URL form of a song maps to one track.

pub mod cleanup;
pub mod config;
pub mod jobs;
mod routes;
pub mod tools;
mod worker;
pub mod ytdlp;

/// Link rules live in the core so streams follow the same ones.
pub use murmur_core::other_copy::OtherCopies;
use murmur_core::source_url as url;

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::tracks::{self, Track};
use murmur_core::{CoreContext, Database, Module, Tools};
use tokio::sync::{broadcast, Notify, OnceCell};

pub use config::DownloadsConfig;
pub use jobs::{Job, Status};

pub const NAME: &str = "downloads";

/// What happens when the user adds a song to the library or a playlist
/// : ask "Download this song locally so it can never be lost?",
/// always download, or never. The UI asks; this module only keeps the choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnAdd {
    #[default]
    Ask,
    Always,
    Never,
}

/// The user's download settings, as the UI reads and writes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub on_add: OnAdd,
}

const ON_ADD_KEY: &str = "downloads.on_add";

#[derive(Clone)]
pub struct Downloads {
    inner: Arc<Inner>,
}

struct Inner {
    db: Arc<Database>,
    cfg: DownloadsConfig,
    /// Where per-job metadata files go while a job runs.
    work_dir: PathBuf,
    events: broadcast::Sender<Job>,
    wake: Notify,
    tools: Arc<Tools>,
    /// Empty until the first check is done.
    report: RwLock<tools::ToolReport>,
    checked: OnceCell<()>,
    copies: std::sync::OnceLock<OtherCopies>,
}

#[derive(Debug)]
pub enum Submitted {
    /// A new job was queued.
    Queued(Job),
    /// The same link is already queued or downloading.
    AlreadyQueued(Job),
    /// The song is already in the library; nothing is downloaded.
    AlreadyDownloaded(Track),
}

#[derive(Debug, thiserror::Error)]
pub enum SubmitError {
    #[error(transparent)]
    Url(#[from] url::UrlError),
    #[error("downloads can't run until these are fixed: {}", .0.join(" "))]
    ToolsMissing(Vec<String>),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
}

impl Downloads {
    /// Runs the module's migrations, recovers jobs cut off by a restart,
    /// starts checking the tools and starts the download workers.
    pub async fn start(ctx: &CoreContext) -> anyhow::Result<Downloads> {
        let cfg: DownloadsConfig = ctx.config.module_section(NAME)?;
        Self::start_with_tools(
            ctx.db.clone(),
            cfg,
            ctx.config.data_dir.join(NAME),
            ctx.tools.clone(),
        )
        .await
    }

    /// Tools from the config and PATH only, as tests use them.
    pub async fn start_with(
        db: Arc<Database>,
        cfg: DownloadsConfig,
        work_dir: PathBuf,
    ) -> anyhow::Result<Downloads> {
        Self::start_with_tools(db, cfg, work_dir, Tools::path_only()).await
    }

    pub async fn start_with_tools(
        db: Arc<Database>,
        cfg: DownloadsConfig,
        work_dir: PathBuf,
        tools: Arc<Tools>,
    ) -> anyhow::Result<Downloads> {
        db.migrate(NAME, jobs::MIGRATIONS)?;
        let recovered = jobs::recover_interrupted(&db.conn())?;
        if recovered.requeued + recovered.failed > 0 {
            tracing::info!(
                requeued = recovered.requeued,
                failed = recovered.failed,
                "recovered downloads interrupted by the last shutdown"
            );
        }
        std::fs::create_dir_all(&work_dir)?;
        adopt_dev_downloads(&db);

        let (events, _) = broadcast::channel(256);
        let workers = cfg.max_concurrent.max(1);
        let d = Downloads {
            inner: Arc::new(Inner {
                db,
                cfg,
                work_dir,
                events,
                wake: Notify::new(),
                tools,
                report: RwLock::new(tools::ToolReport::unchecked()),
                checked: OnceCell::new(),
                copies: Default::default(),
            }),
        };
        // Running each tool for its version takes seconds; don't hold up start-up.
        let first = d.clone();
        tokio::spawn(async move { first.tools_checked().await });
        for n in 0..workers {
            tokio::spawn(worker::run(d.clone(), n));
        }
        Ok(d)
    }

    /// Where copies of age-restricted songs are looked for. Set before the
    /// first such download; tests answer from their own.
    pub fn use_copies(&self, copies: OtherCopies) {
        let _ = self.inner.copies.set(copies);
    }

    fn copies(&self) -> &OtherCopies {
        self.inner
            .copies
            .get_or_init(|| OtherCopies::new(self.inner.db.clone()))
    }

    /// Accepts a link and queues it, unless the song is already known.
    pub async fn submit(&self, raw_url: &str) -> Result<Submitted, SubmitError> {
        // Cleaning comes first: nothing else ever sees the raw URL.
        let clean = url::clean(raw_url)?;
        {
            let conn = self.inner.db.conn();
            let existing = tracks::find_song(
                &conn,
                clean.site.source(),
                clean.source_id.as_deref(),
                Some(&clean.url),
            )?;
            // A streaming-only library entry is downloaded like any new song,
            // and so is one whose file was deleted or moved away.
            if let Some(track) = existing.filter(|t| t.file_path.is_some() && !t.file_missing) {
                return Ok(Submitted::AlreadyDownloaded(track));
            }
            if let Some(job) = jobs::active_for_url(&conn, &clean.url)? {
                return Ok(Submitted::AlreadyQueued(job));
            }
        }
        if self.tool_paths().await.is_none() {
            return Err(SubmitError::ToolsMissing(self.tool_report().problems));
        }
        let job = jobs::create(&self.inner.db.conn(), &clean.url)?;
        tracing::info!(job = job.id, url = %job.url, "queued download");
        self.publish(job.clone());
        self.inner.wake.notify_one();
        Ok(Submitted::Queued(job))
    }

    pub fn settings(&self) -> rusqlite::Result<Settings> {
        let on_add = murmur_core::settings::get(&self.inner.db.conn(), ON_ADD_KEY)?;
        Ok(Settings {
            on_add: on_add.unwrap_or_default(),
        })
    }

    pub fn set_settings(&self, s: Settings) -> rusqlite::Result<Settings> {
        murmur_core::settings::set(&self.inner.db.conn(), ON_ADD_KEY, &s.on_add)?;
        Ok(s)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Job> {
        self.inner.events.subscribe()
    }

    pub fn job(&self, id: i64) -> rusqlite::Result<Option<Job>> {
        jobs::get(&self.inner.db.conn(), id)
    }

    /// Undoes a download's name cleanup, or applies or dismisses its suggestion.
    pub fn act_on_names(
        &self,
        job_id: i64,
        action: cleanup::Action,
    ) -> Result<(Job, murmur_core::tracks::Track), cleanup::ActionError> {
        let r = cleanup::act(&self.inner.db.conn(), job_id, action)?;
        self.publish(r.0.clone());
        Ok(r)
    }

    pub fn jobs(&self, limit: u32) -> rusqlite::Result<Vec<Job>> {
        jobs::list(&self.inner.db.conn(), limit)
    }

    /// Waits for the first check of the tools, running it if nothing has yet.
    pub async fn tools_checked(&self) {
        self.inner
            .checked
            .get_or_init(|| async {
                let report = tools::check(&self.inner.cfg, &self.inner.tools).await;
                log_tools(&report);
                *self.inner.report.write().unwrap_or_else(|e| e.into_inner()) = report;
            })
            .await;
    }

    /// The last check's result; see [`Self::tools_checked`].
    pub fn tool_report(&self) -> tools::ToolReport {
        self.inner
            .report
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Tool paths for a download. Checks again when something was missing,
    /// so installing a tool works without restarting the server. Found
    /// afresh each time, so a just-updated yt-dlp is used right away.
    pub(crate) async fn tool_paths(&self) -> Option<ytdlp::ToolPaths> {
        self.tools_checked().await;
        let current = self.tool_report();
        if current.ok {
            return tools::locate(&self.inner.cfg, &self.inner.tools).or(current.paths);
        }
        let fresh = tools::check(&self.inner.cfg, &self.inner.tools).await;
        if fresh.ok {
            tracing::info!("all download tools found now");
        }
        let paths = fresh.ok.then(|| fresh.paths.clone()).flatten();
        *self.inner.report.write().unwrap_or_else(|e| e.into_inner()) = fresh;
        paths
    }

    fn publish(&self, job: Job) {
        // No subscribers is fine.
        let _ = self.inner.events.send(job);
    }
}

fn log_tools(report: &tools::ToolReport) {
    for t in &report.tools {
        if t.found {
            tracing::info!(tool = %t.name, version = t.version.as_deref().unwrap_or("?"), "found");
        }
    }
    for p in &report.problems {
        tracing::warn!("{p}");
    }
}

impl Module for Downloads {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            // Re-checks the tools if any were missing.
            let _ = self.tool_paths().await;
            let report = self.tool_report();
            let lib = &self.inner.cfg.library_dir;
            let lib_exists = lib.is_dir();
            let mut problems = report.problems.clone();
            if !lib_exists {
                problems.push(format!(
                    "The library folder {} doesn't exist yet. It's created on the first download if its drive exists.",
                    lib.display()
                ));
            }
            ModuleHealth {
                ok: report.ok,
                details: serde_json::json!({
                    "tools": report.tools,
                    "problems": problems,
                    "library_dir": lib.display().to_string(),
                    "library_dir_exists": lib_exists,
                }),
            }
        })
    }
}

/// Development builds only: downloads made before Murmur recorded the files
/// it makes are recorded now, so their names can still be fixed.
/// Only files inside the repository's `.dev` folder; release builds start
/// with nothing recorded, so no file there is taken for Murmur's own.
fn adopt_dev_downloads(db: &Database) {
    let Some(dev) = murmur_core::config::dev_dir() else {
        return;
    };
    let dev_key = murmur_core::files::path_key(&dev.display().to_string());
    let conn = db.conn();
    let paths: Vec<String> = match conn
        .prepare(
            "SELECT file_path FROM tracks WHERE file_path IS NOT NULL AND raw_metadata IS NOT NULL",
        )
        .and_then(|mut st| st.query_map([], |r| r.get(0))?.collect())
    {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("could not read the downloads: {e}");
            return;
        }
    };
    for p in paths {
        let path = std::path::Path::new(&p);
        let inside = murmur_core::files::path_key(&p).starts_with(&format!("{dev_key}\\"));
        if inside && path.is_file() && !murmur_core::files::is_recorded(&conn, path) {
            let _ = murmur_core::files::record_made(&conn, path);
        }
    }
}
