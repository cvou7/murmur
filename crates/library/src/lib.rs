//! Library module.
//!
//! Reads the music files already in the user's folders into the library, so
//! Murmur knows the songs that never went through it: they show in Songs,
//! play from their files, and search recognizes them. The files are only ever
//! opened for reading: nothing is written, moved, renamed or deleted.
//!
//! the folders are watched while Murmur runs (new, changed,
//! moved and removed files), excluded folders and tiny files are skipped,
//! and the library check lists missing files and leftover ones ([`leftovers`]:
//! files that aren't in the library, which the user can send to the Recycle
//! Bin from there).
//!
//! Depends only on `murmur-core`: songs are added through the core's
//! `tracks`, where search and the other modules find them.

pub mod check;
pub mod config;
pub mod leftovers;
pub mod organize;
mod routes;
pub mod scan;
mod watch;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{settings, tracks, CoreContext, Database, Module};
use serde::Serialize;

pub use config::LibraryConfig;
pub use scan::{ScanOptions, ScanReport};

pub const NAME: &str = "library";
const LAST_SCAN_KEY: &str = "library.last_scan";
/// The folders as the user set them in Settings. Unset: the config's.
const FOLDERS_KEY: &str = "library.folders";

#[derive(Clone)]
pub struct Library {
    inner: Arc<Inner>,
}

struct Inner {
    db: Arc<Database>,
    opts: RwLock<ScanOptions>,
    /// Watch the folders (from the config).
    watch: bool,
    scanning: Mutex<bool>,
    /// Something changed while a scan ran: scan again when it ends.
    again: Mutex<bool>,
    watcher: Mutex<Option<watch::Watcher>>,
    /// Where leftover files go when the user deletes them.
    bin: Arc<dyn murmur_core::files::Bin>,
    /// Leftover files deleted since Murmur started, for Undo.
    deleted: Mutex<leftovers::Deleted>,
}

/// What Settings shows.
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub folders: Vec<String>,
    pub scanning: bool,
    pub last_scan: Option<ScanReport>,
}

impl Library {
    /// Starts the module and its first scan in the background.
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Library> {
        let cfg: LibraryConfig = ctx.config.module_section(NAME)?;
        let watch = cfg.watch;
        let saved: Option<Vec<PathBuf>> = settings::get(&ctx.db.conn(), FOLDERS_KEY).ok().flatten();
        let mut lib = Library::with_options(
            ctx.db.clone(),
            ScanOptions {
                folders: saved.unwrap_or(cfg.folders),
                exclude: cfg.exclude,
                min_size: cfg.min_size_kb * 1024,
            },
        )?;
        Arc::get_mut(&mut lib.inner).expect("not shared yet").watch = watch;
        lib.scan_in_background();
        lib.start_watching();
        Ok(lib)
    }

    /// The module without starting a scan (tests).
    pub fn new(db: Arc<Database>, folders: Vec<PathBuf>) -> Library {
        Library::with_options(
            db,
            ScanOptions {
                folders,
                ..Default::default()
            },
        )
        .expect("library tables")
    }

    pub fn with_options(db: Arc<Database>, opts: ScanOptions) -> anyhow::Result<Library> {
        db.migrate(NAME, scan::MIGRATIONS)?;
        db.migrate("library.leftovers", leftovers::MIGRATIONS)?;
        Ok(Library {
            inner: Arc::new(Inner {
                db,
                opts: RwLock::new(opts),
                watch: false,
                scanning: Mutex::new(false),
                again: Mutex::new(false),
                watcher: Mutex::new(None),
                bin: Arc::new(murmur_core::files::SystemBin),
                deleted: Default::default(),
            }),
        })
    }

    /// Another bin, before the module is shared (tests).
    pub fn with_bin(mut self, bin: Arc<dyn murmur_core::files::Bin>) -> Library {
        Arc::get_mut(&mut self.inner).expect("not shared yet").bin = bin;
        self
    }

    /// Watches the folders; a change starts a scan a few seconds later.
    fn start_watching(&self) {
        let mut slot = self.inner.watcher.lock().unwrap_or_else(|e| e.into_inner());
        // Dropping the old watcher stops it.
        *slot = None;
        if !self.inner.watch {
            return;
        }
        let me = self.clone();
        match watch::Watcher::start(&self.options().folders, move || me.changed()) {
            Ok(w) => *slot = Some(w),
            Err(e) => tracing::warn!("library folders aren't watched: {e}"),
        }
    }

    fn options(&self) -> ScanOptions {
        self.inner
            .opts
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Saves a dropped file's bytes in the first library folder, under
    /// `Dropped/`, and adds its song. Never overwrites: a name that's taken
    /// gets a number. Returns the song's ID.
    pub fn import_dropped(&self, name: &str, bytes: &[u8]) -> Result<i64, String> {
        // Only the file name counts; no folder from the request is used.
        let name = name.rsplit(['/', '\\']).next().unwrap_or("");
        let path = std::path::Path::new(name);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !scan::EXTENSIONS.contains(&ext.as_str()) {
            return Err(format!(
                "\"{name}\" isn't a music file Murmur plays (mp3, flac, wav, ogg, opus, m4a)."
            ));
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if stem.is_empty() || stem.starts_with('.') {
            return Err("That file has no usable name.".into());
        }
        let folder = self
            .options()
            .folders
            .first()
            .cloned()
            .ok_or("No library folder is set, so there's nowhere to put the file.")?
            .join("Dropped");
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let mut n = 1;
        let (mut file, target) = loop {
            let candidate = if n == 1 {
                folder.join(format!("{stem}.{ext}"))
            } else {
                folder.join(format!("{stem} ({n}).{ext}"))
            };
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(f) => break (f, candidate),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(e.to_string()),
            }
        };
        std::io::Write::write_all(&mut file, bytes).map_err(|e| e.to_string())?;
        drop(file);
        scan::add_file(&self.inner.db, &target).map_err(|e| e.to_string())
    }

    /// Adds files where they are (dropped on the app: the shell knows their
    /// real paths). Nothing is copied, moved or written. Only existing
    /// music files with an absolute path are taken; the rest count as
    /// skipped. Returns the song IDs and how many were skipped.
    pub fn add_in_place(&self, paths: &[String]) -> (Vec<i64>, usize) {
        let mut ids = Vec::new();
        let mut skipped = 0;
        for p in paths {
            let path = std::path::Path::new(p);
            let ok = path.is_absolute()
                && path.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| scan::EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
            match ok.then(|| scan::add_file(&self.inner.db, path)) {
                Some(Ok(id)) => ids.push(id),
                _ => skipped += 1,
            }
        }
        (ids, skipped)
    }

    /// Swaps a song's file for another one ([`scan::swap_file`]). None while
    /// a scan or an organize run is busy with the files.
    pub fn swap_file(&self, id: i64, path: &str) -> Option<Result<String, scan::SwapError>> {
        let _hold = self.hold()?;
        Some(scan::swap_file(
            &self.inner.db,
            id,
            std::path::Path::new(path),
        ))
    }

    /// The auto-organize module, which moves this library's files.
    pub fn organizer(&self) -> anyhow::Result<organize::Organizer> {
        organize::Organizer::new(self.clone())
    }

    /// Marks the library busy (as a scan does) while organize moves files,
    /// so a scan never runs in the middle. None while a scan runs.
    pub(crate) fn hold(&self) -> Option<Hold> {
        let mut s = self.scanning();
        if *s {
            return None;
        }
        *s = true;
        Some(Hold { lib: self.clone() })
    }

    /// Songs with a file in `folder` (or a folder inside it).
    pub fn songs_in_folder(&self, folder: &str) -> rusqlite::Result<Vec<i64>> {
        let conn = self.inner.db.conn();
        let mut st =
            conn.prepare("SELECT id, file_path FROM tracks WHERE file_path IS NOT NULL")?;
        let rows: Vec<(i64, String)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let f = scan::path_key(folder);
        let prefix = format!("{f}\\");
        Ok(rows
            .into_iter()
            .filter(|(_, p)| scan::path_key(p).starts_with(&prefix))
            .map(|(id, _)| id)
            .collect())
    }

    /// Sets the folders (from Settings), saves them, and scans. Each must be
    /// a full path to a folder that exists. Songs from a folder taken off
    /// the list stay in the library, or are hidden with `hide_removed`
    /// ; a folder added (back) shows its hidden songs again.
    /// Nothing on disk changes either way.
    pub fn set_folders(&self, folders: Vec<String>, hide_removed: bool) -> Result<Status, String> {
        let mut out: Vec<PathBuf> = Vec::new();
        for f in folders {
            let mut f = f.trim().to_string();
            // "D:\Music\" is "D:\Music"; a drive's root keeps its slash.
            while f.len() > 3 && (f.ends_with('\\') || f.ends_with('/')) {
                f.pop();
            }
            if f.is_empty() {
                continue;
            }
            let p = PathBuf::from(&f);
            if f.len() > 1024 || !p.is_absolute() {
                return Err(format!("{f} isn't a full path to a folder"));
            }
            if !p.is_dir() {
                return Err(format!("{f} doesn't exist or isn't a folder"));
            }
            let key = scan::path_key(&f);
            if !out
                .iter()
                .any(|o| scan::path_key(&o.display().to_string()) == key)
            {
                out.push(p);
            }
        }
        let before = self.options().folders;
        let keys = |v: &[PathBuf]| -> Vec<String> {
            v.iter()
                .map(|f| scan::path_key(&f.display().to_string()))
                .collect()
        };
        let (old_keys, new_keys) = (keys(&before), keys(&out));
        // Shown again: songs in a folder on the new list.
        for f in out
            .iter()
            .filter(|f| !old_keys.contains(&scan::path_key(&f.display().to_string())))
        {
            let ids = self
                .songs_in_folder(&f.display().to_string())
                .map_err(|e| e.to_string())?;
            tracks::set_hidden(&self.inner.db.conn(), &ids, false).map_err(|e| e.to_string())?;
        }
        if hide_removed {
            for f in before
                .iter()
                .filter(|f| !new_keys.contains(&scan::path_key(&f.display().to_string())))
            {
                // A song still inside another listed folder stays shown.
                let ids: Vec<i64> = self
                    .songs_in_folder(&f.display().to_string())
                    .map_err(|e| e.to_string())?;
                let mut keep = std::collections::HashSet::new();
                for o in &out {
                    keep.extend(
                        self.songs_in_folder(&o.display().to_string())
                            .map_err(|e| e.to_string())?,
                    );
                }
                let hide: Vec<i64> = ids.into_iter().filter(|i| !keep.contains(i)).collect();
                let n = tracks::set_hidden(&self.inner.db.conn(), &hide, true)
                    .map_err(|e| e.to_string())?;
                tracing::info!(folder = %f.display(), hidden = n, "songs of a removed library folder hidden");
            }
        }
        settings::set(&self.inner.db.conn(), FOLDERS_KEY, &out).map_err(|e| e.to_string())?;
        self.inner
            .opts
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .folders = out;
        self.start_watching();
        if !self.scan_in_background() {
            *self.inner.again.lock().unwrap_or_else(|e| e.into_inner()) = true;
        }
        Ok(self.status())
    }

    /// Something changed in the folders.
    fn changed(&self) {
        if !self.scan_in_background() {
            *self.inner.again.lock().unwrap_or_else(|e| e.into_inner()) = true;
        }
    }

    pub fn db(&self) -> &Database {
        &self.inner.db
    }

    fn scanning(&self) -> std::sync::MutexGuard<'_, bool> {
        self.inner
            .scanning
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> Status {
        Status {
            folders: self
                .options()
                .folders
                .iter()
                .map(|f| f.display().to_string())
                .collect(),
            scanning: *self.scanning(),
            last_scan: settings::get(&self.inner.db.conn(), LAST_SCAN_KEY)
                .ok()
                .flatten(),
        }
    }

    /// Starts a scan unless one is running. Returns whether it started.
    pub fn scan_in_background(&self) -> bool {
        {
            let mut s = self.scanning();
            if *s {
                return false;
            }
            *s = true;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            me.run_scan();
        });
        true
    }

    /// Scans now, on this thread (tests, and the background scan).
    pub fn scan_now(&self) -> ScanReport {
        *self.scanning() = true;
        self.run_scan()
    }

    fn run_scan(&self) -> ScanReport {
        let report = scan::scan(&self.inner.db, &self.options());
        tracing::info!(
            found = report.found,
            added = report.added,
            changed = report.changed,
            moved = report.moved,
            missing = report.missing,
            unreadable = report.unreadable,
            "library scan finished"
        );
        if let Err(e) = settings::set(&self.inner.db.conn(), LAST_SCAN_KEY, &report) {
            tracing::error!("could not save the scan's result: {e}");
        }
        *self.scanning() = false;
        let again =
            std::mem::take(&mut *self.inner.again.lock().unwrap_or_else(|e| e.into_inner()));
        if again {
            self.scan_in_background();
        }
        report
    }
}

/// The library is busy with an organize run until this is dropped.
pub(crate) struct Hold {
    lib: Library,
}

impl Drop for Hold {
    fn drop(&mut self) {
        *self.lib.scanning() = false;
        // Changes the watcher saw meanwhile (the moves themselves) get a scan.
        let again = std::mem::take(
            &mut *self
                .lib
                .inner
                .again
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        if again {
            self.lib.scan_in_background();
        }
    }
}

impl Module for Library {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let s = self.status();
            let problems: Vec<String> = s
                .last_scan
                .as_ref()
                .map(|r| {
                    r.missing_folders
                        .iter()
                        .map(|f| format!("The library folder {f} can't be read."))
                        .collect()
                })
                .unwrap_or_default();
            ModuleHealth {
                ok: problems.is_empty(),
                details: serde_json::json!({ "status": s, "problems": problems }),
            }
        })
    }
}
