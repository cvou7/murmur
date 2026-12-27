//! Murmur's own yt-dlp, kept up to date.
//!
//! yt-dlp breaks whenever YouTube or SoundCloud change, so the copy the
//! installer bundles would go stale. On first run it's copied to a folder
//! Murmur can write to, as `<data>/tools/yt-dlp/yt-dlp(.exe)`, and that copy
//! is the one used. Its path never changes, so a VPN or firewall rule made
//! for it keeps working after an update. Murmur updates it with yt-dlp's own `-U`, which only
//! installs official releases: on start-up at most once a day, and after a
//! failure a newer yt-dlp might fix (at most once an hour).
//!
//! An update never writes into the copy in use. It works on a copy in
//! `staging/`, and only when that copy reports a new version is the one in
//! use renamed aside (Windows allows that while it runs) and the new one
//! renamed into its place. If that fails, the old one is put back. Copies set
//! aside are removed on the next start, when nothing can still be running
//! them.
//!
//! A yt-dlp set in the config is never touched.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::module::BoxFuture;
use crate::process::hide_window;

/// Start-up checks happen at most this often.
pub const DAY: u64 = 86_400;
/// Checks after a failure happen at most this often.
pub const AFTER_FAILURE: u64 = 3_600;

const STATE_FILE: &str = "state.json";
const STAGING: &str = "staging";
/// Starts the name of a replaced copy, until it can be removed.
const OLD: &str = "old-";

/// Runs yt-dlp. The real one starts the program; tests use fake files.
pub trait Runner: Send + Sync {
    /// The version it prints, such as `2026.11.23`.
    fn version<'a>(&'a self, exe: &'a Path) -> BoxFuture<'a, Option<String>>;
    /// Updates the program in place with its own updater.
    fn update<'a>(&'a self, exe: &'a Path) -> BoxFuture<'a, Result<(), String>>;
}

pub struct Real;

impl Runner for Real {
    fn version<'a>(&'a self, exe: &'a Path) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            crate::tools::version_of(exe, "--version")
                .await
                .ok()
                .flatten()
        })
    }

    fn update<'a>(&'a self, exe: &'a Path) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let mut cmd = tokio::process::Command::new(exe);
            // Only these fixed arguments: `-U` installs official releases only.
            cmd.args(["--ignore-config", "--no-colors", "-U"])
                .env("PYTHONIOENCODING", "utf-8")
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true);
            hide_window(&mut cmd);
            let out = tokio::time::timeout(Duration::from_secs(300), cmd.output())
                .await
                .map_err(|_| "yt-dlp -U took more than 5 minutes".to_string())?
                .map_err(|e| format!("yt-dlp -U could not be started: {e}"))?;
            // 100 means "updated; run me again".
            match out.status.code() {
                Some(0) | Some(100) => Ok(()),
                _ => {
                    let err = String::from_utf8_lossy(&out.stderr);
                    Err(err
                        .lines()
                        .rev()
                        .find(|l| !l.trim().is_empty())
                        .unwrap_or("yt-dlp -U failed")
                        .trim()
                        .to_string())
                }
            }
        })
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct State {
    /// The version in use.
    active: Option<String>,
    /// Seconds since 1970 of the last update check, successful or not.
    last_check: Option<u64>,
    last_result: Option<String>,
    /// Size and time of the bundled copy last looked at, so start-up only
    /// runs it (a few seconds) when the installer brought a new one.
    bundled_stamp: Option<String>,
}

/// What `/health` shows about updates.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct UpdateStatus {
    /// Seconds since 1970.
    pub last_checked: Option<u64>,
    pub last_result: Option<String>,
    pub updating: bool,
}

pub struct ManagedYtDlp {
    root: PathBuf,
    state: Mutex<State>,
    updating: AtomicBool,
    runner: Arc<dyn Runner>,
}

fn exe_name() -> String {
    format!("yt-dlp{}", std::env::consts::EXE_SUFFIX)
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// True when the last check was at least `every` seconds ago, or never
/// happened. A clock that went backwards counts as due.
pub fn due(last: Option<u64>, now: u64, every: u64) -> bool {
    match last {
        None => true,
        Some(l) => l > now || now - l >= every,
    }
}

/// yt-dlp versions are dates, `2026.11.23`, nightlies add `.123456`.
fn parse_version(v: &str) -> Option<Vec<u64>> {
    v.trim().split('.').map(|p| p.parse().ok()).collect()
}

fn newer(candidate: &str, than: &str) -> bool {
    match (parse_version(candidate), parse_version(than)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Whether an error from yt-dlp looks like one a newer yt-dlp fixes: the
/// site changed and yt-dlp can't read it any more. Bot checks, private or
/// removed videos and network trouble don't count.
pub fn might_fix(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    if m.contains("not a bot") || m.contains("sign in to confirm") {
        return false;
    }
    [
        "unable to extract",
        "please report this issue",
        "nsig",
        "signature extraction",
        "challenge",
        "requested format is not available",
        "only images are available",
        "http error 403",
        "unable to download api page",
        "client id",
    ]
    .iter()
    .any(|s| m.contains(s))
}

/// A file's size and modification time, to notice when it changes.
fn stamp_of(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(format!("{}-{}", meta.len(), modified.as_nanos()))
}

impl ManagedYtDlp {
    /// Makes sure the updatable copy exists: copied from the bundled one on
    /// first run, or when a newer Murmur bundles a newer yt-dlp.
    pub async fn prepare(root: PathBuf, bundled: &Path, runner: Arc<dyn Runner>) -> ManagedYtDlp {
        if let Err(e) = std::fs::create_dir_all(&root) {
            tracing::warn!(dir = %root.display(), "can't create the folder for yt-dlp updates: {e}");
        }
        let state = std::fs::read(root.join(STATE_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice::<State>(&b).ok())
            .unwrap_or_default();
        let m = ManagedYtDlp {
            root,
            state: Mutex::new(state),
            updating: AtomicBool::new(false),
            runner,
        };
        m.keep_versioned_copy();
        let state = m.state();
        let in_place = m.current().is_some();
        let stamp = stamp_of(bundled);
        if in_place && stamp.is_some() && state.bundled_stamp == stamp {
            // Same installer as last time: nothing new to copy.
            m.remove_old();
            return m;
        }
        let active = state.active;
        match m.runner.version(bundled).await {
            Some(v) if !in_place || active.as_deref().is_none_or(|a| newer(&v, a)) => {
                match m.install(bundled, &v) {
                    Ok(()) => tracing::info!(version = %v, "copied the bundled yt-dlp"),
                    Err(e) => tracing::warn!("couldn't copy the bundled yt-dlp: {e}"),
                }
            }
            Some(_) => {}
            None => {
                tracing::warn!(path = %bundled.display(), "the bundled yt-dlp didn't report a version")
            }
        }
        m.set_state(|s| s.bundled_stamp = stamp);
        m.remove_old();
        m
    }

    fn state(&self) -> State {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set_state(&self, f: impl FnOnce(&mut State)) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut s);
        let tmp = self.root.join(format!("{STATE_FILE}.tmp"));
        let saved = serde_json::to_vec_pretty(&*s)
            .map_err(|e| e.to_string())
            .and_then(|b| std::fs::write(&tmp, b).map_err(|e| e.to_string()))
            .and_then(|()| {
                std::fs::rename(&tmp, self.root.join(STATE_FILE)).map_err(|e| e.to_string())
            });
        if let Err(e) = saved {
            tracing::warn!("couldn't save yt-dlp update state: {e}");
        }
    }

    /// Where the copy in use always is.
    fn exe(&self) -> PathBuf {
        self.root.join(exe_name())
    }

    /// The copy in use, if there is one.
    pub fn current(&self) -> Option<PathBuf> {
        self.state().active?;
        let p = self.exe();
        p.is_file().then_some(p)
    }

    /// Murmur 1.0 kept the copy in a folder named after its version. Moves
    /// that copy, which may be newer than the bundled one, to the fixed path.
    fn keep_versioned_copy(&self) {
        let Some(active) = self.state().active else {
            return;
        };
        if self.exe().is_file() || parse_version(&active).is_none() {
            return;
        }
        let old = self.root.join(&active).join(exe_name());
        if old.is_file() {
            if let Err(e) = self.install(&old, &active) {
                tracing::warn!("couldn't move yt-dlp to its new place: {e}");
            }
        }
    }

    pub fn active_version(&self) -> Option<String> {
        self.state().active
    }

    pub fn update_status(&self) -> UpdateStatus {
        let s = self.state();
        UpdateStatus {
            last_checked: s.last_check,
            last_result: s.last_result,
            updating: self.updating.load(Ordering::SeqCst),
        }
    }

    /// Copies `exe` into a fresh staging folder.
    fn stage(&self, exe: &Path) -> Result<PathBuf, String> {
        let staging = self.root.join(STAGING);
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir_all(&staging)
            .map_err(|e| format!("creating {}: {e}", staging.display()))?;
        let to = staging.join(exe_name());
        std::fs::copy(exe, &to).map_err(|e| format!("copying yt-dlp: {e}"))?;
        Ok(to)
    }

    /// Puts the staged copy, reporting `version`, at the fixed path and
    /// makes it the active one. The copy there until now is set aside.
    fn promote(&self, version: &str) -> Result<(), String> {
        if parse_version(version).is_none() {
            return Err(format!("yt-dlp reported an unexpected version `{version}`"));
        }
        let staged = self.root.join(STAGING).join(exe_name());
        // On the disk before it's used: a power cut must not leave half a
        // program as the active one.
        std::fs::OpenOptions::new()
            .write(true)
            .open(&staged)
            .and_then(|f| f.sync_all())
            .map_err(|e| format!("saving the new yt-dlp: {e}"))?;
        let target = self.exe();
        let aside = self.root.join(format!(
            "{OLD}{}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
            exe_name()
        ));
        let replaced = target.is_file();
        if replaced {
            std::fs::rename(&target, &aside)
                .map_err(|e| format!("setting the old yt-dlp aside: {e}"))?;
        }
        if let Err(e) = std::fs::rename(&staged, &target) {
            if replaced {
                if let Err(back) = std::fs::rename(&aside, &target) {
                    tracing::warn!("couldn't put the old yt-dlp back: {back}");
                }
            }
            return Err(format!("moving the new yt-dlp into place: {e}"));
        }
        let _ = std::fs::remove_dir_all(self.root.join(STAGING));
        self.set_state(|s| s.active = Some(version.to_string()));
        Ok(())
    }

    fn install(&self, exe: &Path, version: &str) -> Result<(), String> {
        self.stage(exe)?;
        self.promote(version)
    }

    /// Removes replaced copies, and the version folders Murmur 1.0 made. Run
    /// at start-up, when no yt-dlp or mpv can still be using them.
    fn remove_old(&self) {
        if self.current().is_none() {
            return;
        }
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return;
        };
        for e in entries.flatten() {
            if e.path().is_dir() {
                let _ = std::fs::remove_dir_all(e.path());
            } else if e.file_name().to_string_lossy().starts_with(OLD) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }

    /// Checks for a new yt-dlp and switches to it when there is one.
    /// Returns the new version, or `None` when already up to date.
    pub async fn update(&self) -> Result<Option<String>, String> {
        if self.updating.swap(true, Ordering::SeqCst) {
            return Err("an update is already running".into());
        }
        let result = self.update_inner().await;
        let text = match &result {
            Ok(Some(v)) => format!("updated to {v}"),
            Ok(None) => "up to date".to_string(),
            Err(e) => format!("failed: {e}"),
        };
        self.set_state(|s| {
            s.last_check = Some(now());
            s.last_result = Some(text);
        });
        self.updating.store(false, Ordering::SeqCst);
        result
    }

    async fn update_inner(&self) -> Result<Option<String>, String> {
        let current = self
            .current()
            .ok_or_else(|| "there is no copy of yt-dlp to update".to_string())?;
        let staged = self.stage(&current)?;
        self.runner.update(&staged).await?;
        let version = self
            .runner
            .version(&staged)
            .await
            .ok_or_else(|| "the updated yt-dlp didn't report a version".to_string())?;
        if self.active_version().as_deref() == Some(version.as_str()) {
            let _ = std::fs::remove_dir_all(self.root.join(STAGING));
            return Ok(None);
        }
        self.promote(&version)?;
        Ok(Some(version))
    }

    /// Whether a start-up check is due now.
    pub fn due_on_start(&self, now: u64) -> bool {
        due(self.state().last_check, now, DAY)
    }

    fn spawn_update(self: &Arc<Self>, why: &'static str) {
        let m = self.clone();
        tokio::spawn(async move {
            tracing::info!("checking for a newer yt-dlp ({why})");
            match m.update().await {
                Ok(Some(v)) => tracing::info!(version = %v, "yt-dlp updated"),
                Ok(None) => tracing::info!("yt-dlp is up to date"),
                Err(e) => tracing::warn!("yt-dlp update failed: {e}"),
            }
        });
    }

    /// Starts the start-up check in the background, if one is due.
    pub fn update_on_start(self: &Arc<Self>) {
        if self.due_on_start(now()) {
            self.spawn_update("daily check");
        }
    }

    /// After a failure: updates in the background when the failing yt-dlp
    /// is this one, a newer one might fix the error (`None`: the error isn't
    /// known), and there was no check within the last hour.
    pub fn failed(self: &Arc<Self>, used: &Path, message: Option<&str>) {
        if !used.starts_with(&self.root) || !message.is_none_or(might_fix) {
            return;
        }
        if due(self.state().last_check, now(), AFTER_FAILURE) {
            self.spawn_update("after a failure a newer yt-dlp might fix");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A "yt-dlp" that is a text file holding its version. Updating it
    /// writes the version from `latest`.
    struct Fake {
        latest: Mutex<String>,
    }

    impl Fake {
        fn new(latest: &str) -> Arc<Fake> {
            Arc::new(Fake {
                latest: Mutex::new(latest.into()),
            })
        }
    }

    impl Runner for Fake {
        fn version<'a>(&'a self, exe: &'a Path) -> BoxFuture<'a, Option<String>> {
            Box::pin(async move { std::fs::read_to_string(exe).ok() })
        }
        fn update<'a>(&'a self, exe: &'a Path) -> BoxFuture<'a, Result<(), String>> {
            Box::pin(async move {
                let v = self.latest.lock().unwrap().clone();
                std::fs::write(exe, v).map_err(|e| e.to_string())
            })
        }
    }

    fn bundled(dir: &Path, version: &str) -> PathBuf {
        let p = dir.join("bundled").join(exe_name());
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, version).unwrap();
        p
    }

    /// What the replaced copies still on disk hold.
    fn set_aside(root: &Path) -> Vec<String> {
        std::fs::read_dir(root)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(OLD))
            .map(|e| std::fs::read_to_string(e.path()).unwrap())
            .collect()
    }

    #[test]
    fn once_a_day() {
        assert!(due(None, 1_000, DAY));
        assert!(!due(Some(1_000), 1_000 + DAY - 1, DAY));
        assert!(due(Some(1_000), 1_000 + DAY, DAY));
        // The clock went backwards: check rather than wait.
        assert!(due(Some(5_000), 1_000, DAY));
    }

    #[test]
    fn versions_compare_as_dates() {
        assert!(newer("2026.11.23", "2026.9.1"));
        assert!(newer("2026.11.23.1", "2026.11.23"));
        assert!(!newer("2026.11.23", "2026.11.23"));
        assert!(!newer("garbage", "2026.11.23"));
    }

    #[test]
    fn only_site_changes_trigger_an_update() {
        assert!(might_fix("ERROR: [youtube] abc: Unable to extract nsig"));
        assert!(might_fix("ERROR: Requested format is not available"));
        assert!(!might_fix(
            "ERROR: [youtube] abc: Sign in to confirm you're not a bot"
        ));
        assert!(!might_fix("ERROR: [youtube] abc: Video unavailable"));
    }

    #[tokio::test]
    async fn copied_on_first_run() {
        let dir = tempfile::tempdir().unwrap();
        let b = bundled(dir.path(), "2026.11.23");
        let root = dir.path().join("data/tools/yt-dlp");
        let m = ManagedYtDlp::prepare(root.clone(), &b, Fake::new("x")).await;
        let cur = m.current().unwrap();
        assert_eq!(cur, root.join(exe_name()));
        assert_eq!(std::fs::read_to_string(cur).unwrap(), "2026.11.23");
        // The bundled original is never changed.
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "2026.11.23");
        // Never checked yet, so a start-up check is due.
        assert!(m.due_on_start(now()));
    }

    #[tokio::test]
    async fn an_updated_copy_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let b = bundled(dir.path(), "2026.11.23");
        let root = dir.path().join("data/tools/yt-dlp");
        let fake = Fake::new("2026.12.01");
        let m = ManagedYtDlp::prepare(root.clone(), &b, fake.clone()).await;
        let before = m.current().unwrap();
        assert_eq!(m.update().await.unwrap().as_deref(), Some("2026.12.01"));
        // Same path after the update, new program.
        assert_eq!(m.current().unwrap(), before);
        assert_eq!(std::fs::read_to_string(&before).unwrap(), "2026.12.01");
        // The old copy stays until the next start, in case it's still running.
        assert_eq!(set_aside(&root), ["2026.11.23"]);
        assert!(!m.due_on_start(now()));

        let m = ManagedYtDlp::prepare(root.clone(), &b, fake).await;
        assert_eq!(m.active_version().as_deref(), Some("2026.12.01"));
        assert_eq!(std::fs::read_to_string(before).unwrap(), "2026.12.01");
        assert!(
            set_aside(&root).is_empty(),
            "replaced copies are removed on start"
        );
        assert!(!m.due_on_start(now()), "checked less than a day ago");
    }

    #[tokio::test]
    async fn a_copy_in_a_version_folder_moves_to_the_fixed_path() {
        let dir = tempfile::tempdir().unwrap();
        let b = bundled(dir.path(), "2026.11.23");
        let root = dir.path().join("data/tools/yt-dlp");
        // As Murmur 1.0 left it, updated once since it was installed.
        std::fs::create_dir_all(root.join("2026.12.01")).unwrap();
        std::fs::write(root.join("2026.12.01").join(exe_name()), "2026.12.01").unwrap();
        let state = State {
            active: Some("2026.12.01".into()),
            bundled_stamp: stamp_of(&b),
            ..State::default()
        };
        std::fs::write(root.join(STATE_FILE), serde_json::to_vec(&state).unwrap()).unwrap();

        let m = ManagedYtDlp::prepare(root.clone(), &b, Fake::new("x")).await;
        let cur = m.current().unwrap();
        assert_eq!(cur, root.join(exe_name()));
        assert_eq!(std::fs::read_to_string(cur).unwrap(), "2026.12.01");
        assert!(!root.join("2026.12.01").exists());
    }

    #[tokio::test]
    async fn an_unchanged_bundled_copy_is_not_run_again() {
        struct MustNotRun;
        impl Runner for MustNotRun {
            fn version<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, Option<String>> {
                panic!("the bundled yt-dlp was run again")
            }
            fn update<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, Result<(), String>> {
                panic!("not expected")
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let b = bundled(dir.path(), "2026.11.23");
        let root = dir.path().join("data/tools/yt-dlp");
        ManagedYtDlp::prepare(root.clone(), &b, Fake::new("x")).await;
        let m = ManagedYtDlp::prepare(root, &b, Arc::new(MustNotRun)).await;
        assert_eq!(m.active_version().as_deref(), Some("2026.11.23"));
    }

    #[tokio::test]
    async fn up_to_date_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let b = bundled(dir.path(), "2026.11.23");
        let root = dir.path().join("data/tools/yt-dlp");
        let m = ManagedYtDlp::prepare(root.clone(), &b, Fake::new("2026.11.23")).await;
        let before = m.current().unwrap();
        assert_eq!(m.update().await.unwrap(), None);
        assert_eq!(m.current().unwrap(), before);
        assert!(!root.join(STAGING).exists());
        assert_eq!(m.update_status().last_result.as_deref(), Some("up to date"));
    }

    #[tokio::test]
    async fn a_newer_bundled_copy_replaces_an_older_managed_one() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data/tools/yt-dlp");
        let b = bundled(dir.path(), "2026.01.01");
        ManagedYtDlp::prepare(root.clone(), &b, Fake::new("x")).await;
        let b = bundled(dir.path(), "2026.11.23");
        let m = ManagedYtDlp::prepare(root, &b, Fake::new("x")).await;
        assert_eq!(m.active_version().as_deref(), Some("2026.11.23"));
    }

    #[tokio::test]
    async fn a_failed_update_keeps_the_current_copy() {
        struct Broken;
        impl Runner for Broken {
            fn version<'a>(&'a self, exe: &'a Path) -> BoxFuture<'a, Option<String>> {
                Box::pin(async move { std::fs::read_to_string(exe).ok() })
            }
            fn update<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, Result<(), String>> {
                Box::pin(async { Err("network down".to_string()) })
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let b = bundled(dir.path(), "2026.11.23");
        let m = ManagedYtDlp::prepare(dir.path().join("y"), &b, Arc::new(Broken)).await;
        assert!(m.update().await.is_err());
        assert_eq!(m.active_version().as_deref(), Some("2026.11.23"));
        assert!(m.current().is_some());
        // A failed check still counts, so start-ups don't retry all day.
        assert!(!m.due_on_start(now()));
    }
}
