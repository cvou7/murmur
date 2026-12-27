//! Backup files: whole copies of the app's database.
//!
//! A backup is the database as it was at one moment, made with SQLite's
//! `VACUUM INTO` from a separate read-only connection, so the app keeps
//! working while it's taken. Each backup carries a small `yayue_backup` table
//! saying when and why it was made, what's in it and a copy of the config
//! file. Backups live in `backups/app` beside the database. Only files in
//! that folder (and Murmur's own copies elsewhere) are ever removed.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Every backup file ends with this.
pub const EXTENSION: &str = "murmur-backup";
/// Backups made before the app was renamed keep working (the file format is unchanged).
const LEGACY_EXTENSION: &str = "yayue-backup";
/// The table inside a backup that describes it.
const META: &str = "yayue_backup";
/// The restore waiting for the next start, in the backups folder.
const PENDING: &str = "restore-pending.sqlite";
/// Biggest note kept with a backup.
pub const MAX_NOTE: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Made on the schedule. Only these are removed on their own.
    Automatic,
    /// Made with "Back up now".
    Manual,
    /// What was there just before a restore replaced it.
    BeforeRestore,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Automatic => "automatic",
            Kind::Manual => "manual",
            Kind::BeforeRestore => "before_restore",
        }
    }

    fn parse(s: &str) -> Kind {
        match s {
            "automatic" => Kind::Automatic,
            "before_restore" => Kind::BeforeRestore,
            _ => Kind::Manual,
        }
    }
}

/// What a backup holds, for the list.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Counts {
    pub playlists: i64,
    pub songs: i64,
    pub rated: i64,
    pub plays: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Info {
    /// The file's name in the backups folder (or wherever it is).
    pub name: String,
    pub path: String,
    pub size: u64,
    /// UTC, `2026-12-14T15:30:00Z`.
    pub created_at: String,
    pub kind: Kind,
    pub note: Option<String>,
    /// The app's version that made it.
    pub app_version: String,
    pub counts: Counts,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// `backups/app` beside the database.
pub fn dir_for(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("backups")
        .join("app")
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `Murmur backup 2026-12-14 1530.murmur-backup`, or with " (2)" if taken.
fn free_name(dir: &Path, secs: i64) -> PathBuf {
    let iso = murmur_core::matching::iso(secs);
    // 2026-12-14T15:30:05Z -> 2026-12-14 153005
    let stamp = format!("{} {}", &iso[..10], iso[11..19].replace(':', ""));
    let first = dir.join(format!("Murmur backup {stamp}.{EXTENSION}"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(format!("Murmur backup {stamp} ({n}).{EXTENSION}")))
        .find(|p| !p.exists())
        .expect("some number is free")
}

fn table_exists(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |_| Ok(()),
    )
    .optional()
    .map(|r| r.is_some())
}

/// A count from a module's table, or 0 when that module never ran.
fn count(conn: &Connection, table: &str, sql: &str) -> i64 {
    match table_exists(conn, table) {
        Ok(true) => conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0),
        _ => 0,
    }
}

fn counts(conn: &Connection) -> Counts {
    Counts {
        playlists: count(conn, "playlists", "SELECT COUNT(*) FROM playlists"),
        songs: count(
            conn,
            "tracks",
            "SELECT COUNT(*) FROM tracks WHERE hidden = 0",
        ),
        rated: count(
            conn,
            "ratings",
            "SELECT COUNT(*) FROM ratings WHERE rating IS NOT NULL",
        ),
        plays: count(
            conn,
            "playback_plays",
            "SELECT COUNT(*) FROM playback_plays WHERE kind = 'play'",
        ),
    }
}

/// Makes a backup of the database at `db_path` in `dir`. `config` is the
/// config file's text, kept for reference.
pub fn snapshot(
    db_path: &Path,
    dir: &Path,
    kind: Kind,
    note: Option<&str>,
    config: Option<&str>,
) -> Result<Info> {
    std::fs::create_dir_all(dir)?;
    let secs = now_secs();
    // Made under a temporary name, so a half-made backup is never listed.
    let tmp = dir.join(format!(".making-{secs}-{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let made = (|| -> Result<()> {
        let src = Connection::open_with_flags(
            db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        src.busy_timeout(std::time::Duration::from_secs(10))?;
        src.execute("VACUUM INTO ?1", [tmp.to_string_lossy()])?;
        drop(src);
        let b = Connection::open(&tmp)?;
        murmur_core::archive::add_to_backup(&b, db_path)?;
        let c = counts(&b);
        b.execute_batch(&format!(
            "CREATE TABLE {META} (key TEXT PRIMARY KEY, value TEXT NOT NULL);"
        ))?;
        let mut put = b.prepare(&format!("INSERT INTO {META} (key, value) VALUES (?1, ?2)"))?;
        put.execute(params!["format", "yayue-backup"])?;
        put.execute(params!["version", "1"])?;
        put.execute(params!["created_at", murmur_core::matching::iso(secs)])?;
        put.execute(params!["kind", kind.as_str()])?;
        put.execute(params!["app_version", env!("CARGO_PKG_VERSION")])?;
        put.execute(params![
            "counts",
            serde_json::to_string(&c).expect("counts serialize")
        ])?;
        if let Some(n) = note.map(str::trim).filter(|n| !n.is_empty()) {
            put.execute(params![
                "note",
                n.chars().take(MAX_NOTE).collect::<String>()
            ])?;
        }
        if let Some(cfg) = config {
            put.execute(params!["config", cfg])?;
        }
        drop(put);
        b.close().map_err(|(_, e)| e)?;
        Ok(())
    })();
    if let Err(e) = made {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let target = free_name(dir, secs);
    if let Err(e) = std::fs::rename(&tmp, &target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    read_info(&target)
}

/// Reads what a backup file says about itself. Refuses anything that isn't
/// a Murmur backup.
pub fn read_info(path: &Path) -> Result<Info> {
    let not_ours = || Error::Invalid(format!("{} isn't a Murmur backup", path.display()));
    let meta = std::fs::metadata(path)?;
    if !meta.is_file() {
        return Err(not_ours());
    }
    let mut head = [0u8; 16];
    {
        use std::io::Read;
        let mut f = std::fs::File::open(path)?;
        if f.read_exact(&mut head).is_err() || &head != b"SQLite format 3\0" {
            return Err(not_ours());
        }
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    if !table_exists(&conn, META)? {
        return Err(not_ours());
    }
    let get = |k: &str| -> rusqlite::Result<Option<String>> {
        conn.query_row(
            &format!("SELECT value FROM {META} WHERE key = ?1"),
            [k],
            |r| r.get(0),
        )
        .optional()
    };
    if get("format")?.as_deref() != Some("yayue-backup") {
        return Err(not_ours());
    }
    Ok(Info {
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        path: path.display().to_string(),
        size: meta.len(),
        created_at: get("created_at")?.unwrap_or_default(),
        kind: Kind::parse(&get("kind")?.unwrap_or_default()),
        note: get("note")?,
        app_version: get("app_version")?.unwrap_or_default(),
        counts: get("counts")?
            .and_then(|c| serde_json::from_str(&c).ok())
            .unwrap_or_default(),
    })
}

/// A full check that the backup isn't damaged, before it's restored.
pub fn check_whole(path: &Path) -> Result<Info> {
    // A file cut short or scribbled over can fail to open at all, which is
    // about that file and not about the app's own library.
    whole(path).map_err(|e| match e {
        Error::Db(e) => Error::Invalid(format!(
            "{} is damaged ({e}), so it can't be restored",
            path.display()
        )),
        e => e,
    })
}

fn whole(path: &Path) -> Result<Info> {
    let info = read_info(path)?;
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let verdict: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if verdict != "ok" {
        return Err(Error::Invalid(format!(
            "{} is damaged ({verdict}), so it can't be restored",
            path.display()
        )));
    }
    let has_core = table_exists(&conn, "tracks")? && table_exists(&conn, "schema_migrations")?;
    if !has_core {
        return Err(Error::Invalid(format!(
            "{} has no library in it, so it can't be restored",
            path.display()
        )));
    }
    Ok(info)
}

/// The backups in `dir`, newest first. Files that aren't backups are skipped.
pub fn list(dir: &Path) -> Vec<Info> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Info> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_backup_name(p))
        .filter_map(|p| read_info(&p).ok())
        .collect();
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.name.cmp(&a.name)));
    out
}

fn is_backup_name(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        e.eq_ignore_ascii_case(EXTENSION) || e.eq_ignore_ascii_case(LEGACY_EXTENSION)
    })
}

/// Removes automatic backups beyond the newest `keep`. Returns the removed.
pub fn prune(dir: &Path, keep: usize) -> Vec<PathBuf> {
    let mut gone = Vec::new();
    for b in list(dir)
        .into_iter()
        .filter(|b| b.kind == Kind::Automatic)
        .skip(keep)
    {
        let p = PathBuf::from(&b.path);
        if std::fs::remove_file(&p).is_ok() {
            gone.push(p);
        }
    }
    gone
}

/// A backup in `dir` by its file name. Only plain names of backup files.
pub fn by_name(dir: &Path, name: &str) -> Result<PathBuf> {
    let plain = !name.is_empty()
        && !name.contains(['/', '\\', ':'])
        && name != "."
        && name != ".."
        && is_backup_name(Path::new(name));
    if !plain {
        return Err(Error::Invalid("not a backup's name".into()));
    }
    let p = dir.join(name);
    if !p.is_file() {
        return Err(Error::Invalid(format!("there's no backup named {name}")));
    }
    Ok(p)
}

/// Removes one of the backups in `dir` (the app asks first).
pub fn remove(dir: &Path, name: &str) -> Result<()> {
    let p = by_name(dir, name)?;
    read_info(&p)?;
    std::fs::remove_file(&p)?;
    Ok(())
}

/// Sets `from` (checked whole) to replace the database at the next start.
pub fn stage_restore(dir: &Path, from: &Path) -> Result<Info> {
    let info = check_whole(from)?;
    std::fs::create_dir_all(dir)?;
    let pending = dir.join(PENDING);
    let tmp = dir.join(format!("{PENDING}.tmp"));
    let _ = std::fs::remove_file(&tmp);
    std::fs::copy(from, &tmp)?;
    std::fs::rename(&tmp, &pending)?;
    Ok(info)
}

/// Whether a restore waits for the next start.
pub fn restore_pending(dir: &Path) -> bool {
    dir.join(PENDING).is_file()
}

/// Called whenever the server starts, before the database is opened: if a
/// restore waits, the database as it is now is backed up ("Before restore"),
/// then the restore takes its place. Returns the restored backup's info.
pub fn apply_pending(db_path: &Path, config: Option<&str>) -> Result<Option<Info>> {
    let dir = dir_for(db_path);
    let pending = dir.join(PENDING);
    if !pending.is_file() {
        return Ok(None);
    }
    let info = match check_whole(&pending) {
        Ok(i) => i,
        Err(e) => {
            // Never leave a broken restore to be tried at every start.
            let _ = std::fs::remove_file(&pending);
            return Err(e);
        }
    };
    if db_path.is_file() {
        snapshot(db_path, &dir, Kind::BeforeRestore, None, config)?;
    }
    // The restored copy goes in under a temporary name beside the database
    // first, then replaces it, and the old database's journal files go: they
    // belong to the old database and would damage the new one.
    let staged = db_path.with_extension("db.restoring");
    let _ = std::fs::remove_file(&staged);
    std::fs::copy(&pending, &staged)?;
    {
        let c = Connection::open(&staged)?;
        c.execute_batch(&format!("DROP TABLE IF EXISTS {META};"))?;
        c.close().map_err(|(_, e)| e)?;
    }
    // On the disk before the database it replaces is gone.
    std::fs::OpenOptions::new()
        .write(true)
        .open(&staged)?
        .sync_all()?;
    for suffix in ["-wal", "-shm"] {
        let mut j = db_path.as_os_str().to_owned();
        j.push(suffix);
        let j = PathBuf::from(j);
        if j.exists() {
            std::fs::remove_file(&j)?;
        }
    }
    replace(&staged, db_path)?;
    std::fs::remove_file(&pending)?;
    tracing::info!(made = %info.created_at, "restored the app's data from a backup");
    Ok(Some(info))
}

/// Moves `from` over `to`. Windows' rename won't replace a file, so the old
/// one is moved aside first and removed once the new one is in place.
fn replace(from: &Path, to: &Path) -> std::io::Result<()> {
    if !to.exists() {
        return std::fs::rename(from, to);
    }
    let aside = to.with_extension("db.replaced");
    let _ = std::fs::remove_file(&aside);
    std::fs::rename(to, &aside)?;
    if let Err(e) = std::fs::rename(from, to) {
        let _ = std::fs::rename(&aside, to);
        return Err(e);
    }
    let _ = std::fs::remove_file(&aside);
    Ok(())
}

/// The config text kept in a backup, for reference.
pub fn config_text(path: &Path) -> Option<String> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    conn.query_row(
        &format!("SELECT value FROM {META} WHERE key = 'config'"),
        [],
        |r| r.get(0),
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_db(dir: &Path) -> PathBuf {
        let p = dir.join("murmur.db");
        let db = murmur_core::Database::open(&p).unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO tracks (source, title) VALUES ('local', 'One');
                 INSERT INTO tracks (source, title) VALUES ('local', 'Two');",
            )
            .unwrap();
        p
    }

    #[test]
    fn a_backup_is_made_while_the_app_has_the_database_open() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("murmur.db");
        let db = murmur_core::Database::open(&p).unwrap();
        db.conn()
            .execute(
                "INSERT INTO tracks (source, title) VALUES ('local', 'Open')",
                [],
            )
            .unwrap();
        let dir = dir_for(&p);
        let b = snapshot(
            &p,
            &dir,
            Kind::Manual,
            Some("  before tags "),
            Some("[server]"),
        )
        .unwrap();
        assert_eq!(b.kind, Kind::Manual);
        assert_eq!(b.note.as_deref(), Some("before tags"));
        assert_eq!(b.counts.songs, 1);
        assert!(b.name.ends_with(".murmur-backup"));
        // The app keeps writing while and after it's taken.
        db.conn()
            .execute(
                "INSERT INTO tracks (source, title) VALUES ('local', 'After')",
                [],
            )
            .unwrap();
        assert_eq!(list(&dir).len(), 1);
        assert_eq!(config_text(Path::new(&b.path)).as_deref(), Some("[server]"));
        // No temporary files left behind.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn only_automatic_backups_are_pruned() {
        let d = tempfile::tempdir().unwrap();
        let p = app_db(d.path());
        let dir = dir_for(&p);
        let manual = snapshot(&p, &dir, Kind::Manual, None, None).unwrap();
        for _ in 0..4 {
            snapshot(&p, &dir, Kind::Automatic, None, None).unwrap();
        }
        let gone = prune(&dir, 2);
        assert_eq!(gone.len(), 2);
        let left = list(&dir);
        assert_eq!(left.len(), 3);
        assert!(left.iter().any(|b| b.name == manual.name));
    }

    #[test]
    fn foreign_and_damaged_files_are_refused() {
        let d = tempfile::tempdir().unwrap();
        let text = d.path().join("x.murmur-backup");
        std::fs::write(&text, b"hello").unwrap();
        assert!(matches!(read_info(&text), Err(Error::Invalid(_))));
        // Another SQLite database is not a backup.
        let other = d.path().join("other.murmur-backup");
        Connection::open(&other)
            .unwrap()
            .execute_batch("CREATE TABLE t (x);")
            .unwrap();
        assert!(matches!(read_info(&other), Err(Error::Invalid(_))));
        assert!(stage_restore(&d.path().join("b"), &other).is_err());
        // Names from a request stay in the folder.
        assert!(by_name(d.path(), "../x.murmur-backup").is_err());
        assert!(by_name(d.path(), "C:\\x.murmur-backup").is_err());
        assert!(by_name(d.path(), "murmur.db").is_err());
        assert!(by_name(d.path(), "x.murmur-backup").is_ok());
        // Backups made before the rename still count.
        std::fs::write(d.path().join("old.yayue-backup"), b"x").unwrap();
        assert!(by_name(d.path(), "old.yayue-backup").is_ok());
    }

    #[test]
    fn a_restore_replaces_the_database_at_start_and_keeps_what_was_there() {
        let d = tempfile::tempdir().unwrap();
        let p = app_db(d.path());
        let dir = dir_for(&p);
        let b = snapshot(&p, &dir, Kind::Manual, None, None).unwrap();
        {
            let db = murmur_core::Database::open(&p).unwrap();
            db.conn()
                .execute("DELETE FROM tracks WHERE title = 'Two'", [])
                .unwrap();
            db.conn()
                .execute(
                    "INSERT INTO tracks (source, title) VALUES ('local', 'Three')",
                    [],
                )
                .unwrap();
        }
        stage_restore(&dir, Path::new(&b.path)).unwrap();
        assert!(restore_pending(&dir));
        let restored = apply_pending(&p, None).unwrap().unwrap();
        assert_eq!(restored.created_at, b.created_at);
        assert!(!restore_pending(&dir));
        let db = murmur_core::Database::open(&p).unwrap();
        let titles: Vec<String> = db
            .conn()
            .prepare("SELECT title FROM tracks ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(titles, ["One", "Two"]);
        assert!(!table_exists(&db.conn(), META).unwrap());
        // What was there before is a backup of its own.
        let before: Vec<Info> = list(&dir)
            .into_iter()
            .filter(|i| i.kind == Kind::BeforeRestore)
            .collect();
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].counts.songs, 2);
        // Nothing to do on the next start.
        assert!(apply_pending(&p, None).unwrap().is_none());
    }

    #[test]
    fn a_backup_cut_short_is_called_damaged() {
        let d = tempfile::tempdir().unwrap();
        let p = app_db(d.path());
        let dir = dir_for(&p);
        let b = snapshot(&p, &dir, Kind::Manual, None, None).unwrap();
        let bytes = std::fs::read(&b.path).unwrap();
        let cut = d.path().join("cut.murmur-backup");
        std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
        let said = check_whole(&cut).unwrap_err().to_string();
        assert!(said.contains("is damaged"), "{said}");
    }
}
