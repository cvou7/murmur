//! Backup module.
//!
//! Copies of the app's whole database: playlists and folders, ratings, the
//! play log, settings, links, lyrics and everything else Murmur knows that
//! isn't in the music files. Made on a schedule and by hand, listed in
//! Settings, and restored at the next start of the backend (the app restarts
//! it). Depends only on `murmur-core`.

pub mod store;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use murmur_core::http::error;
use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{files, settings, CoreContext, Database, Module};
use serde::{Deserialize, Serialize};
use serde_json::json;

use store::{Info, Kind};

pub const NAME: &str = "backup";

const KEY: &str = "backup.settings";
/// How often the schedule looks whether a backup is due.
const TICK: Duration = Duration::from_secs(3600);
/// The first look after a start, so starting isn't slowed down.
const FIRST_LOOK: Duration = Duration::from_secs(60);
const MAX_KEEP: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    Daily,
    Weekly,
    Off,
}

impl Frequency {
    fn secs(self) -> Option<i64> {
        match self {
            Frequency::Daily => Some(24 * 3600),
            Frequency::Weekly => Some(7 * 24 * 3600),
            Frequency::Off => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub frequency: Frequency,
    /// Automatic backups kept; older ones are removed.
    pub keep: u32,
    /// A second folder that gets a copy of every new backup.
    pub copy_to: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            frequency: Frequency::Daily,
            keep: 10,
            copy_to: None,
        }
    }
}

#[derive(Clone)]
pub struct Backup {
    db: Arc<Database>,
    db_path: PathBuf,
    config_path: PathBuf,
    /// One backup at a time.
    busy: Arc<tokio::sync::Mutex<()>>,
    /// The last thing that went wrong, shown in Settings until a backup works.
    problem: Arc<Mutex<Option<String>>>,
}

/// Call before the database is opened: puts a restore that waits in place.
/// A failed restore is logged and the database is left as it was.
pub fn apply_pending_restore(db_path: &Path, config_path: &Path) {
    let config = std::fs::read_to_string(config_path).ok();
    match store::apply_pending(db_path, config.as_deref()) {
        Ok(Some(info)) => tracing::info!(made = %info.created_at, "restore done"),
        Ok(None) => {}
        Err(e) => tracing::error!("the restore didn't happen: {e}"),
    }
}

impl Backup {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Backup> {
        let b = Backup {
            db: ctx.db.clone(),
            db_path: ctx.config.database_path(),
            config_path: ctx.config.path.clone(),
            busy: Default::default(),
            problem: Default::default(),
        };
        let runner = b.clone();
        tokio::spawn(async move {
            tokio::time::sleep(FIRST_LOOK).await;
            loop {
                if let Err(e) = runner.backup_if_due().await {
                    tracing::warn!("automatic backup failed: {e}");
                }
                tokio::time::sleep(TICK).await;
            }
        });
        Ok(b)
    }

    fn dir(&self) -> PathBuf {
        store::dir_for(&self.db_path)
    }

    fn settings(&self) -> Settings {
        settings::get(&self.db.conn(), KEY)
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    async fn backup_if_due(&self) -> Result<(), String> {
        let s = self.settings();
        let Some(every) = s.frequency.secs() else {
            return Ok(());
        };
        let dir = self.dir();
        let newest = tokio::task::spawn_blocking(move || {
            store::list(&dir)
                .into_iter()
                .find(|b| b.kind == Kind::Automatic)
                .map(|b| b.created_at)
        })
        .await
        .map_err(|e| e.to_string())?;
        let due = match newest {
            None => true,
            Some(at) => {
                let now = murmur_core::matching::iso(now_secs());
                let cutoff = murmur_core::matching::iso(now_secs() - every + 600);
                at < cutoff || at > now
            }
        };
        if due {
            self.make(Kind::Automatic, None).await?;
        }
        Ok(())
    }

    /// Makes a backup, copies it to the second folder and prunes.
    async fn make(&self, kind: Kind, note: Option<String>) -> Result<Info, String> {
        let _one = self.busy.lock().await;
        let me = self.clone();
        let r = tokio::task::spawn_blocking(move || me.make_now(kind, note.as_deref()))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
        *self.problem.lock().unwrap_or_else(|e| e.into_inner()) = r.as_ref().err().cloned();
        r
    }

    fn make_now(&self, kind: Kind, note: Option<&str>) -> Result<Info, String> {
        let config = std::fs::read_to_string(&self.config_path).ok();
        let dir = self.dir();
        let info = store::snapshot(&self.db_path, &dir, kind, note, config.as_deref())
            .map_err(|e| format!("The backup couldn't be made: {e}"))?;
        tracing::info!(backup = %info.name, "backed up the app's data");
        let s = self.settings();
        store::prune(&dir, s.keep as usize);
        if let Some(other) = s.copy_to.as_deref().filter(|c| !c.is_empty()) {
            self.copy_out(Path::new(other), Path::new(&info.path), s.keep as usize)
                .map_err(|e| {
                    format!("The backup was made, but copying it to {other} failed: {e}")
                })?;
        }
        Ok(info)
    }

    /// Copies a new backup into the user's second folder (never over a file)
    /// and removes Murmur's own older automatic copies there.
    fn copy_out(&self, folder: &Path, from: &Path, keep: usize) -> Result<(), String> {
        if !folder.is_dir() {
            return Err("that folder isn't there".into());
        }
        let conn = self.db.conn();
        files::place_new(&conn, from, folder).map_err(|e| e.to_string())?;
        let ours: Vec<Info> = store::list(folder)
            .into_iter()
            .filter(|b| b.kind == Kind::Automatic && files::is_owned(&conn, Path::new(&b.path)))
            .collect();
        for b in ours.into_iter().skip(keep) {
            if let Err(e) = files::remove_owned(&conn, Path::new(&b.path)) {
                tracing::warn!("left an old backup copy in place: {e}");
            }
        }
        Ok(())
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Module for Backup {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> Router {
        Router::new()
            .route("/", get(overview))
            .route("/settings", put(set_settings))
            .route("/now", post(back_up_now))
            .route("/check", post(check_file))
            .route("/restore", post(restore))
            .route("/export", post(export))
            .route("/files/{name}", delete(remove))
            .with_state(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let problem = self
                .problem
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            ModuleHealth {
                ok: problem.is_none(),
                details: json!({ "problems": problem.into_iter().collect::<Vec<_>>() }),
            }
        })
    }
}

fn bad(e: impl ToString) -> Response {
    error(StatusCode::BAD_REQUEST, e.to_string())
}

async fn overview(State(b): State<Backup>) -> Response {
    let dir = b.dir();
    let list = tokio::task::spawn_blocking({
        let dir = dir.clone();
        move || store::list(&dir)
    })
    .await
    .unwrap_or_default();
    let problem = b.problem.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Json(json!({
        "settings": b.settings(),
        "folder": dir.display().to_string(),
        "backups": list,
        "restore_pending": store::restore_pending(&dir),
        "problem": problem,
    }))
    .into_response()
}

async fn set_settings(
    State(b): State<Backup>,
    body: Result<Json<Settings>, JsonRejection>,
) -> Response {
    let mut s = match body {
        Ok(Json(s)) => s,
        Err(e) => return bad(e),
    };
    if s.keep == 0 || s.keep > MAX_KEEP {
        return bad(format!("keep between 1 and {MAX_KEEP} backups"));
    }
    s.copy_to = s
        .copy_to
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty());
    if let Some(c) = &s.copy_to {
        let p = Path::new(c);
        if c.len() > 1024 || !p.is_absolute() || !p.is_dir() {
            return bad("that folder isn't there");
        }
        if p.starts_with(b.dir()) {
            return bad("pick a folder outside Murmur's own backups folder");
        }
    }
    if let Err(e) = settings::set(&b.db.conn(), KEY, &s) {
        return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    Json(s).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Now {
    note: Option<String>,
}

async fn back_up_now(State(b): State<Backup>, body: Result<Json<Now>, JsonRejection>) -> Response {
    let note = match body {
        Ok(Json(n)) => n.note,
        Err(e) => return bad(e),
    };
    match b.make(Kind::Manual, note).await {
        Ok(info) => (StatusCode::CREATED, Json(info)).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

/// A backup named from the list, or a file anywhere ("Restore from file…").
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Which {
    name: Option<String>,
    path: Option<String>,
}

fn which(b: &Backup, w: Which) -> Result<PathBuf, String> {
    match (w.name, w.path) {
        (Some(n), None) => store::by_name(&b.dir(), &n).map_err(|e| e.to_string()),
        (None, Some(p)) => {
            let p = PathBuf::from(p);
            if !p.is_absolute() || !p.is_file() {
                return Err("that file isn't there".into());
            }
            Ok(p)
        }
        _ => Err("give a backup's name or a file's path".into()),
    }
}

/// `POST /check`: what a backup holds, checked whole, before restoring it.
async fn check_file(State(b): State<Backup>, body: Result<Json<Which>, JsonRejection>) -> Response {
    let p = match body
        .map_err(|e| e.to_string())
        .and_then(|Json(w)| which(&b, w))
    {
        Ok(p) => p,
        Err(e) => return bad(e),
    };
    match tokio::task::spawn_blocking(move || store::check_whole(&p)).await {
        Ok(Ok(info)) => Json(info).into_response(),
        Ok(Err(e)) => bad(e),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `POST /restore`: sets the backup to replace the app's data at the next
/// start. The app then restarts the backend.
async fn restore(State(b): State<Backup>, body: Result<Json<Which>, JsonRejection>) -> Response {
    let p = match body
        .map_err(|e| e.to_string())
        .and_then(|Json(w)| which(&b, w))
    {
        Ok(p) => p,
        Err(e) => return bad(e),
    };
    let dir = b.dir();
    let _one = b.busy.lock().await;
    match tokio::task::spawn_blocking(move || store::stage_restore(&dir, &p)).await {
        Ok(Ok(info)) => Json(json!({ "staged": info })).into_response(),
        Ok(Err(e)) => bad(e),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Export {
    name: String,
    path: String,
    #[serde(default)]
    replace: bool,
}

/// `POST /export`: saves a copy of a backup where the user chose, through
/// the file gate (a file Murmur didn't make is replaced only when confirmed).
async fn export(State(b): State<Backup>, body: Result<Json<Export>, JsonRejection>) -> Response {
    let e = match body {
        Ok(Json(e)) => e,
        Err(e) => return bad(e),
    };
    let from = match store::by_name(&b.dir(), &e.name) {
        Ok(p) => p,
        Err(err) => return bad(err),
    };
    let target = PathBuf::from(&e.path);
    let ext_ok = target
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| x.eq_ignore_ascii_case(store::EXTENSION));
    if e.path.len() > 1024 || !target.is_absolute() || !ext_ok || target.is_dir() {
        return bad("save backups as .murmur-backup files");
    }
    if !target.parent().is_some_and(|d| d.is_dir()) {
        return bad("the folder to save in doesn't exist");
    }
    let db = b.db.clone();
    let r = tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(&from).map_err(files::FileError::from)?;
        files::write_chosen(&db.conn(), &target, &bytes, e.replace)
    })
    .await;
    match r {
        Ok(Ok(())) => Json(json!({ "path": e.path })).into_response(),
        Ok(Err(files::FileError::NeedsConfirm(p))) => error(StatusCode::CONFLICT, p),
        Ok(Err(err)) => error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
        Err(err) => error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    }
}

/// `DELETE /files/{name}`: removes one of Murmur's own backups (the app asks first).
async fn remove(State(b): State<Backup>, UrlPath(name): UrlPath<String>) -> Response {
    match store::remove(&b.dir(), &name) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(store::Error::Invalid(m)) => bad(m),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
