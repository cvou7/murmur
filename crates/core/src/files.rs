//! The one gate every change to a file on disk goes through.
//!
//! The rule: **Murmur only changes a file it made itself, and only while
//! nobody else has changed it since.** Files in the library folders (the
//! user's music, MusicBee's playlists) are never written, renamed or deleted.
//!
//! - New files are only ever created under a name that's free, never on top of
//!   another file ([`place_new`], [`create_new`]).
//! - Each file Murmur creates is recorded with its size and modified time.
//!   A later write is allowed only while both still match: once the user (or
//!   MusicBee, or any other program) changes the file, it's theirs, and
//!   Murmur leaves it alone.
//! - A write goes through a temporary copy next to the file that then
//!   replaces it, so a crash or a full disk never leaves half a file.
//! - Before changing a file that wasn't just made, its original is copied
//!   into Murmur's backups folder (next to the database), kept 30 days.
//! - Replacing a file Murmur didn't make (a playlist export over an existing
//!   playlist) needs the user's confirmation, and backs the old one up first.
//! - The deliberate exceptions, only when the user asks for them:
//!   auto-organize moves library files to new names on the same
//!   drive with [`move_file`], never replacing a file and never copying;
//!   the tag editor changes a song's tags with [`edit_song`],
//!   which always keeps a copy first and which [`put_back_song`] undoes; and
//!   "Remove from library" with its delete switch on sends a
//!   song's file to the Recycle Bin with [`recycle`], as do merging copies
//!   with its switch on and Delete in the Leftover files list. Nothing is ever deleted
//!   outright: a file that can't go to the Recycle Bin stays where it is.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};

use crate::db::Migration;

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "files Murmur made",
        sql: "
    CREATE TABLE owned_files (
        path_key    TEXT PRIMARY KEY,
        path        TEXT NOT NULL,
        size        INTEGER NOT NULL,
        modified_ns INTEGER NOT NULL,
        created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    ",
    },
    Migration {
        version: 2,
        name: "files removed from the library but kept on disk",
        sql: "
    -- A song removed from the library keeps its file where it is; its path
    -- is listed here so a library scan doesn't add it back. Dropping the
    -- file on the app again takes it off the list.
    CREATE TABLE left_out_files (
        path_key TEXT PRIMARY KEY
    );
    ",
    },
];

/// Why each of those files was left out, for the Leftover files list. Kept
/// apart: files left out before this was noted have no row here.
pub const LEFT_OUT_MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "why a file was left out of the library",
    sql: "
    CREATE TABLE left_out_reasons (
        path_key TEXT PRIMARY KEY,
        -- As it was written, since the key is all lower case.
        path     TEXT NOT NULL,
        why      TEXT NOT NULL,
        -- The song it's about, by library ID: merged into, or swapped for.
        song     INTEGER
    );
    ",
}];

/// Why a file on disk isn't in the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftOut {
    /// Its song was removed from the library.
    Removed,
    /// Its song was merged into this one.
    Merged(i64),
    /// This song plays another file now.
    Swapped(i64),
}

/// Remembers that the file at `path` was left out of the library on
/// purpose, so scans skip it. The file itself is never touched.
pub fn leave_out(conn: &Connection, path: &str, why: LeftOut) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO left_out_files (path_key) VALUES (?1)",
        [path_key(path)],
    )?;
    let (name, song) = match why {
        LeftOut::Removed => ("removed", None),
        LeftOut::Merged(id) => ("merged", Some(id)),
        LeftOut::Swapped(id) => ("swapped", Some(id)),
    };
    conn.execute(
        "INSERT OR REPLACE INTO left_out_reasons (path_key, path, why, song) VALUES (?1, ?2, ?3, ?4)",
        params![path_key(path), path, name, song],
    )?;
    Ok(())
}

/// Puts a file back on the list of files the library reads (it was dropped
/// on the app again).
pub fn take_back(conn: &Connection, path: &str) -> rusqlite::Result<()> {
    for table in ["left_out_files", "left_out_reasons"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE path_key = ?1"),
            [path_key(path)],
        )?;
    }
    Ok(())
}

/// Why files were left out, where it's known: `path_key` to the reason.
pub fn left_out_reasons(
    conn: &Connection,
) -> rusqlite::Result<std::collections::HashMap<String, LeftOut>> {
    let mut st = conn.prepare("SELECT path_key, why, song FROM left_out_reasons")?;
    let rows = st.query_map([], |r| {
        let song: Option<i64> = r.get(2)?;
        let why = match (r.get::<_, String>(1)?.as_str(), song) {
            ("merged", Some(id)) => LeftOut::Merged(id),
            ("swapped", Some(id)) => LeftOut::Swapped(id),
            _ => LeftOut::Removed,
        };
        Ok((r.get(0)?, why))
    })?;
    rows.collect()
}

/// Left-out files that Murmur made itself (its downloads), with their real
/// paths: they're its own to list, wherever they are.
pub fn left_out_owned(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT o.path FROM left_out_files l JOIN owned_files o ON o.path_key = l.path_key",
    )?;
    let rows = st.query_map([], |r| r.get(0))?;
    rows.collect()
}

/// Whether a song in the library plays this very file, also when its path
/// goes through a linked folder or another drive letter.
pub fn in_library(conn: &Connection, p: &Path) -> rusqlite::Result<bool> {
    let want = key(p);
    let name = |s: &str| s.rsplit('\\').next().unwrap_or_default().to_string();
    let real = std::fs::canonicalize(p).ok();
    let mut st = conn.prepare("SELECT file_path FROM tracks WHERE file_path IS NOT NULL")?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let path: String = r.get(0)?;
        let k = path_key(&path);
        // A link to the folder leaves the file's own name as it is, so only
        // files called the same are worth asking the disk about.
        if k == want
            || (real.is_some()
                && name(&k) == name(&want)
                && std::fs::canonicalize(&path).ok() == real)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Every file left out of the library, as `path_key`s.
pub fn left_out(conn: &Connection) -> rusqlite::Result<std::collections::HashSet<String>> {
    let mut st = conn.prepare("SELECT path_key FROM left_out_files")?;
    let rows = st.query_map([], |r| r.get::<_, String>(0))?;
    rows.collect()
}

/// Backups older than this are removed (only Murmur's own backups).
const BACKUP_DAYS: u64 = 30;

#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("Murmur didn't make {0}, so it won't change it")]
    NotOwned(String),
    #[error("{0} was changed outside Murmur since Murmur made it, so Murmur won't change it")]
    ChangedOutside(String),
    #[error("{0} was changed since, so Murmur won't put the old tags back")]
    ChangedSince(String),
    #[error("The copy of {0} from before isn't kept any more")]
    NoCopy(String),
    #[error("{0} already exists")]
    NeedsConfirm(String),
    #[error("{0} is taken, so Murmur won't move a file there")]
    Taken(String),
    #[error("Couldn't move {0} to the Recycle Bin, so it was left where it is ({1})")]
    NotRecycled(String, String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
}

/// A path as the database keeps it: with backslashes on Windows, whichever
/// slash it came with. Elsewhere it's left alone, or the file wouldn't open.
pub fn stored_path(p: &Path) -> String {
    let p = p.display().to_string();
    if cfg!(windows) {
        p.replace('/', "\\")
    } else {
        p
    }
}

/// How two paths to the same file compare on Windows: either slash, any case.
pub fn path_key(p: &str) -> String {
    p.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

fn key(p: &Path) -> String {
    path_key(&p.display().to_string())
}

/// Size and modified time, as recorded.
fn stamp(p: &Path) -> std::io::Result<(i64, i64)> {
    let m = std::fs::metadata(p)?;
    let ns = m
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    Ok((m.len() as i64, ns))
}

fn record(conn: &Connection, p: &Path) -> Result<(), FileError> {
    let (size, ns) = stamp(p)?;
    conn.execute(
        "INSERT INTO owned_files (path_key, path, size, modified_ns) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (path_key) DO UPDATE SET path = ?2, size = ?3, modified_ns = ?4",
        params![key(p), p.display().to_string(), size, ns],
    )?;
    Ok(())
}

/// Records a file Murmur just made some other way (in its own folders).
pub fn record_made(conn: &Connection, p: &Path) -> Result<(), FileError> {
    record(conn, p)
}

/// Whether Murmur made this file and nobody has changed it since.
pub fn check_owned(conn: &Connection, p: &Path) -> Result<(), FileError> {
    let shown = p.display().to_string();
    let row: Option<(i64, i64)> = conn
        .query_row(
            "SELECT size, modified_ns FROM owned_files WHERE path_key = ?1",
            [key(p)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some(recorded) = row else {
        return Err(FileError::NotOwned(shown));
    };
    if stamp(p)? != recorded {
        return Err(FileError::ChangedOutside(shown));
    }
    Ok(())
}

/// Whether Murmur has this file on record at all (changed since or not).
pub fn is_recorded(conn: &Connection, p: &Path) -> bool {
    conn.query_row(
        "SELECT 1 FROM owned_files WHERE path_key = ?1",
        [key(p)],
        |_| Ok(()),
    )
    .optional()
    .ok()
    .flatten()
    .is_some()
}

pub fn is_owned(conn: &Connection, p: &Path) -> bool {
    check_owned(conn, p).is_ok()
}

/// `name` in `dir`, or "name (2)", "name (3)"… if taken.
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|c| !c.exists())
        .expect("some number is free")
}

/// Opens a brand-new file: fails rather than open one that exists, even if
/// another program makes it a moment after the name was checked.
fn open_new(p: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)
}

/// Creates a new file in `dir` under `name` (or a free variant of it) with
/// `bytes`, and records it as Murmur's.
pub fn create_new(
    conn: &Connection,
    dir: &Path,
    name: &str,
    bytes: &[u8],
) -> Result<PathBuf, FileError> {
    std::fs::create_dir_all(dir)?;
    loop {
        let target = free_name(dir, name);
        let mut f = match open_new(&target) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        };
        let written = f.write_all(bytes).and_then(|_| f.sync_all());
        drop(f);
        if let Err(e) = written {
            // Only the file just made here.
            let _ = std::fs::remove_file(&target);
            return Err(e.into());
        }
        record(conn, &target)?;
        return Ok(target);
    }
}

/// Copies a finished file from Murmur's own work folder into `dir`, under its
/// name or a free variant, and records the copy as Murmur's. Never writes over
/// an existing file. The work copy is left for the caller to remove.
pub fn place_new(conn: &Connection, from: &Path, dir: &Path) -> Result<PathBuf, FileError> {
    let name = from
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| std::io::Error::other("the downloaded file has no name"))?;
    std::fs::create_dir_all(dir)?;
    // Copied under a name the library doesn't read, and given its own name
    // only once it's whole and on the disk: a power cut never leaves half a
    // song in the library. Callers hold the database, so one copies at a time.
    let tmp = dir.join(PLACING);
    loop {
        let target = free_name(dir, &name);
        // A leftover from a crash is Murmur's own temporary file.
        if tmp.symlink_metadata().is_ok() {
            std::fs::remove_file(&tmp)?;
        }
        let mut out = open_new(&tmp)?;
        let copied = std::fs::File::open(from)
            .and_then(|mut src| std::io::copy(&mut src, &mut out))
            .and_then(|_| out.sync_all());
        drop(out);
        let placed = copied.and_then(|()| match rename_no_replace(&tmp, &target) {
            // A drive without hard links (not Windows): the name was free.
            #[cfg(not(windows))]
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists && !target.exists() => {
                std::fs::rename(&tmp, &target)
            }
            r => r,
        });
        match placed {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e.into());
            }
        }
        record(conn, &target)?;
        return Ok(target);
    }
}

/// A new download while it's being copied into its folder.
const PLACING: &str = "new-song.murmur-tmp";

/// Where backups go: a `backups` folder next to the database.
fn backups_dir(conn: &Connection) -> PathBuf {
    match conn.path().filter(|p| !p.is_empty()) {
        Some(db) => Path::new(db)
            .parent()
            .map(|d| d.join("backups"))
            .unwrap_or_else(|| PathBuf::from("backups")),
        None => std::env::temp_dir().join("murmur-backups"),
    }
}

/// Copies `p` into the backups folder, under a dated name. Returns the copy.
pub fn backup(conn: &Connection, p: &Path) -> Result<PathBuf, FileError> {
    let dir = backups_dir(conn);
    std::fs::create_dir_all(&dir)?;
    prune_backups(&dir);
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let target = free_name(&dir, &format!("{secs} {name}"));
    let mut out = open_new(&target)?;
    let mut src = std::fs::File::open(p)?;
    std::io::copy(&mut src, &mut out)?;
    out.sync_all()?;
    Ok(target)
}

/// Removes backups older than 30 days: only files in the backups folder.
fn prune_backups(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let max = std::time::Duration::from_secs(BACKUP_DAYS * 24 * 3600);
    for e in entries.flatten() {
        let old = e
            .metadata()
            .ok()
            .filter(|m| m.is_file())
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > max);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Removes a file Murmur made, only while nobody has changed it since (old
/// backup copies Murmur put in a folder the user chose).
pub fn remove_owned(conn: &Connection, p: &Path) -> Result<(), FileError> {
    check_owned(conn, p)?;
    std::fs::remove_file(p)?;
    conn.execute("DELETE FROM owned_files WHERE path_key = ?1", [key(p)])?;
    Ok(())
}

/// Whether a write keeps a copy of the file as it was first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backup {
    Yes,
    /// Only for a file Murmur made moments ago in the same job.
    No,
}

/// Changes a file Murmur made: `edit` gets a temporary copy next to it, which
/// then replaces the file. Refused unless Murmur made the file and nobody has
/// changed it since.
pub fn edit_owned(
    conn: &Connection,
    p: &Path,
    backup_first: Backup,
    edit: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), FileError> {
    check_owned(conn, p)?;
    let was = stamp(p)?;
    if backup_first == Backup::Yes {
        backup(conn, p)?;
    }
    replace_via_temp(p, |tmp| {
        std::fs::copy(p, tmp)?;
        edit(tmp).map_err(std::io::Error::other)
    })?;
    record(conn, p)?;
    follow(conn, p, was);
    Ok(())
}

/// After Murmur's own change to a song's file: see
/// [`crate::song_edits::file_followed`]. The file is already written, so a
/// problem here only costs Undo of an organize run.
fn follow(conn: &Connection, p: &Path, was: (i64, i64)) {
    let done = stamp(p).map_err(FileError::from).and_then(|now| {
        Ok(crate::song_edits::file_followed(
            conn,
            &stored_path(p),
            was,
            now,
        )?)
    });
    if let Err(e) = done {
        tracing::warn!(file = %p.display(), "organize runs don't know Murmur changed the file: {e}");
    }
}

/// Writes a song's title and artist into a file Murmur made (see
/// [`crate::tags`]). `None` removes the artist.
pub fn write_names(
    conn: &Connection,
    p: &Path,
    title: &str,
    artist: Option<&str>,
    backup_first: Backup,
) -> Result<(), FileError> {
    edit_owned(conn, p, backup_first, |tmp| {
        crate::tags::write_names(tmp, title, artist)
    })
}

/// Writes a song's title, artist, album and date into a file Murmur made
/// (Look up metadata). See [`crate::tags::Details`].
pub fn write_details(
    conn: &Connection,
    p: &Path,
    details: &crate::tags::Details<'_>,
    backup_first: Backup,
) -> Result<(), FileError> {
    edit_owned(conn, p, backup_first, |tmp| {
        crate::tags::write_details(tmp, details)
    })
}

/// What [`edit_song`] did: where the copy from before is, and the file's size
/// and modified time after, to tell later whether anything changed it since.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditedSong {
    pub backup: PathBuf,
    /// Size and modified time before.
    pub was: (i64, i64),
    pub size: i64,
    pub modified_ns: i64,
}

/// Only a plain file: replacing a link would leave the real file behind.
fn check_plain(p: &Path) -> Result<(), FileError> {
    if p.symlink_metadata()?.file_type().is_file() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("{} isn't a plain file", p.display())).into())
    }
}

/// Changes a song's tags because the user pressed Save in the tag editor:
/// the one way a file Murmur didn't make is written. The file as it was is
/// copied to the backups folder first, always; the change is made on a
/// temporary copy and checked there; only then does it take the file's place.
/// A file Murmur made stays on record as Murmur's, and no other file becomes
/// Murmur's by being edited.
pub fn edit_song(
    conn: &Connection,
    p: &Path,
    changes: &crate::tagedit::Changes,
) -> Result<EditedSong, FileError> {
    check_plain(p)?;
    let ours = is_owned(conn, p);
    let was = stamp(p)?;
    let kept = backup(conn, p)?;
    replace_via_temp(p, |tmp| {
        std::fs::copy(p, tmp)?;
        crate::tagedit::write(tmp, changes).map_err(std::io::Error::other)
    })?;
    if ours {
        record(conn, p)?;
    }
    follow(conn, p, was);
    let (size, modified_ns) = stamp(p)?;
    Ok(EditedSong {
        backup: kept,
        was,
        size,
        modified_ns,
    })
}

/// Whether the file is still exactly as [`edit_song`] left it, and the copy
/// from before is still kept.
pub fn can_put_back(p: &Path, edit: &EditedSong) -> bool {
    edit.backup.is_file() && stamp(p).is_ok_and(|s| s == (edit.size, edit.modified_ns))
}

/// Undo of [`edit_song`]: the file gets its bytes from before back, every one
/// of them, and its modified time, so an edit before this one can be undone
/// too. Refused when anything changed the file since. Returns the file's size
/// and modified time now.
pub fn put_back_song(
    conn: &Connection,
    p: &Path,
    edit: &EditedSong,
) -> Result<(i64, i64), FileError> {
    check_plain(p)?;
    if stamp(p)? != (edit.size, edit.modified_ns) {
        return Err(FileError::ChangedSince(p.display().to_string()));
    }
    if !edit.backup.is_file() {
        return Err(FileError::NoCopy(p.display().to_string()));
    }
    let ours = is_owned(conn, p);
    replace_via_temp(p, |tmp| {
        std::fs::copy(&edit.backup, tmp)?;
        let was = UNIX_EPOCH + std::time::Duration::from_nanos(edit.was.1.max(0) as u64);
        std::fs::OpenOptions::new()
            .write(true)
            .open(tmp)?
            .set_modified(was)
    })?;
    if ours {
        record(conn, p)?;
    }
    follow(conn, p, (edit.size, edit.modified_ns));
    Ok(stamp(p)?)
}

/// Renames `from` to `to`, failing if anything is at `to` (even if it
/// appears a moment after the check) and never copying across drives.
#[cfg(windows)]
fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() };
    let (f, t) = (wide(from), wide(to));
    // Flags 0: no MOVEFILE_REPLACE_EXISTING, no MOVEFILE_COPY_ALLOWED.
    let ok =
        unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileExW(f.as_ptr(), t.as_ptr(), 0) };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Elsewhere (tests, development on Linux): a hard link fails if the name is
/// taken, then the old name goes. Same drive only, like the Windows move.
#[cfg(not(windows))]
fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::hard_link(from, to)?;
    if let Err(e) = std::fs::remove_file(from) {
        let _ = std::fs::remove_file(to);
        return Err(e);
    }
    Ok(())
}

/// Moves a library file to a new name on the same drive (auto-organize: when
/// the user runs it, or once they've turned it on). Refused when anything is at `to`:
/// a file is never replaced. Missing folders on the way are made and
/// returned, outermost first, so Undo can take them away again. A file
/// Murmur made stays on record as Murmur's in its new place.
pub fn move_file(conn: &Connection, from: &Path, to: &Path) -> Result<Vec<PathBuf>, FileError> {
    if to.symlink_metadata().is_ok() {
        return Err(FileError::Taken(to.display().to_string()));
    }
    if !from.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{} isn't there any more", from.display()),
        )
        .into());
    }
    let mut made: Vec<PathBuf> = Vec::new();
    let mut missing: Vec<&Path> = Vec::new();
    let mut dir = to.parent();
    while let Some(d) = dir {
        if d.as_os_str().is_empty() || d.exists() {
            break;
        }
        missing.push(d);
        dir = d.parent();
    }
    for d in missing.into_iter().rev() {
        if let Err(e) = std::fs::create_dir(d) {
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                undo_folders(&made);
                return Err(e.into());
            }
        } else {
            made.push(d.to_path_buf());
        }
    }
    if let Err(e) = rename_no_replace(from, to) {
        undo_folders(&made);
        return Err(match e.kind() {
            std::io::ErrorKind::AlreadyExists => FileError::Taken(to.display().to_string()),
            _ => e.into(),
        });
    }
    conn.execute(
        "UPDATE owned_files SET path_key = ?2, path = ?3 WHERE path_key = ?1",
        params![key(from), key(to), to.display().to_string()],
    )?;
    Ok(made)
}

/// Shows a file in the system's file manager. Nothing is opened or changed.
pub fn reveal(path: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer wants backslashes, and answers with exit code 1 even when it worked.
        let p = path.replace('/', "\\");
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{p}\""))
            .spawn()?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .args(["-R", path])
            .spawn()?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = std::path::Path::new(path)
            .parent()
            .map(|d| d.to_path_buf())
            .unwrap_or_default();
        std::process::Command::new("xdg-open").arg(dir).spawn()?;
        Ok(())
    }
}

/// Where a file goes when the user deletes it: the system's Recycle Bin
/// (the Trash on Linux), so it can always be got back. Tests use their own.
pub trait Bin: Send + Sync {
    /// Moves the file into the bin. Never deletes it outright: when the bin
    /// can't take it (a network drive, a file too big for it), it stays put
    /// and this fails.
    fn recycle(&self, p: &Path) -> Result<(), String>;
    /// Puts the file most recently binned from `p` back there. `Ok(false)`
    /// when it isn't in the bin any more (emptied, or put back by hand).
    fn put_back(&self, p: &Path) -> Result<bool, String>;
}

/// The system's Recycle Bin.
pub struct SystemBin;

impl Bin for SystemBin {
    fn recycle(&self, p: &Path) -> Result<(), String> {
        // trash 5.4 recycles on Windows with ITransferSource::RecycleItem,
        // which only ever recycles: unlike IFileOperation::DeleteItem it
        // never falls back to deleting for good.
        ::trash::delete(p).map_err(|e| e.to_string())
    }

    #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
    fn put_back(&self, p: &Path) -> Result<bool, String> {
        let want = key(p);
        let newest = ::trash::os_limited::list()
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|i| key(&i.original_path()) == want)
            .max_by_key(|i| i.time_deleted);
        let Some(item) = newest else {
            return Ok(false);
        };
        if p.symlink_metadata().is_ok() {
            return Err(format!("{} is taken again", p.display()));
        }
        ::trash::os_limited::restore_all([item]).map_err(|e| e.to_string())?;
        Ok(true)
    }

    /// macOS has no way to put a file back from code; it stays in the Trash.
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    fn put_back(&self, _p: &Path) -> Result<bool, String> {
        Ok(false)
    }
}

/// Sends a song's file to the bin, when the user asked for it (Remove from
/// library or a merge with the delete switch on, or Leftover files). Only a plain file: never a folder or
/// a link. Murmur's record of a file it made stays, so a file Undo puts back
/// is still Murmur's (the bin keeps its size and modified time).
pub fn recycle(bin: &dyn Bin, p: &Path) -> Result<(), FileError> {
    let shown = p.display().to_string();
    let meta = p.symlink_metadata()?;
    if !meta.file_type().is_file() {
        return Err(FileError::NotRecycled(
            shown,
            "it isn't a plain file".into(),
        ));
    }
    bin.recycle(p)
        .map_err(|e| FileError::NotRecycled(shown.clone(), e))?;
    if p.symlink_metadata().is_ok() {
        // The bin said yes but the file is still there: leave it be.
        return Err(FileError::NotRecycled(shown, "it's still there".into()));
    }
    Ok(())
}

/// Removes folders just made, innermost first, while they're empty.
fn undo_folders(made: &[PathBuf]) {
    for d in made.iter().rev() {
        let _ = std::fs::remove_dir(d);
    }
}

/// Removes a folder only if it's empty (the system refuses otherwise).
/// Returns whether it was removed.
pub fn remove_empty_folder(p: &Path) -> bool {
    std::fs::remove_dir(p).is_ok()
}

/// Makes a folder again (Undo of an organize run), with the ones above it.
pub fn make_folder(p: &Path) -> Result<(), FileError> {
    std::fs::create_dir_all(p).map_err(Into::into)
}

/// Makes the temporary file with `fill`, then moves it over `p`.
fn replace_via_temp(
    p: &Path,
    fill: impl FnOnce(&Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut tmp_name = p.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".murmur-tmp");
    let tmp = p.with_file_name(tmp_name);
    let result = (|| {
        // A leftover from a crash is Murmur's own temporary file.
        if tmp.exists() {
            std::fs::remove_file(&tmp)?;
        }
        fill(&tmp)?;
        std::fs::OpenOptions::new()
            .write(true)
            .open(&tmp)?
            .sync_all()?;
        std::fs::rename(&tmp, p)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Writes `bytes` to `p` (a file the user picked, such as a playlist export):
/// a new file is simply made; a file Murmur made before is replaced; any other
/// file is replaced only with `confirmed`, after a backup.
pub fn write_chosen(
    conn: &Connection,
    p: &Path,
    bytes: &[u8],
    confirmed: bool,
) -> Result<(), FileError> {
    if !p.exists() {
        let mut f = match open_new(p) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(FileError::NeedsConfirm(p.display().to_string()))
            }
            Err(e) => return Err(e.into()),
        };
        let written = f.write_all(bytes).and_then(|_| f.sync_all());
        drop(f);
        if let Err(e) = written {
            let _ = std::fs::remove_file(p);
            return Err(e.into());
        }
        return record(conn, p);
    }
    match check_owned(conn, p) {
        Ok(()) => {}
        Err(FileError::NotOwned(_) | FileError::ChangedOutside(_)) if confirmed => {
            backup(conn, p)?;
        }
        Err(FileError::NotOwned(s) | FileError::ChangedOutside(s)) => {
            return Err(FileError::NeedsConfirm(s))
        }
        Err(e) => return Err(e),
    }
    replace_via_temp(p, |tmp| {
        let mut f = open_new(tmp)?;
        f.write_all(bytes)
    })?;
    record(conn, p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    fn db() -> Database {
        Database::open_in_memory().unwrap()
    }

    #[test]
    fn new_files_never_land_on_existing_ones() {
        let d = tempfile::tempdir().unwrap();
        let theirs = d.path().join("A - B [x].opus");
        std::fs::write(&theirs, b"user's file").unwrap();
        let work = tempfile::tempdir().unwrap();
        let from = work.path().join("A - B [x].opus");
        std::fs::write(&from, b"new download").unwrap();
        let db = db();
        // Left by a copy a power cut interrupted.
        std::fs::write(d.path().join(PLACING), b"half").unwrap();
        let placed = place_new(&db.conn(), &from, d.path()).unwrap();
        assert!(!d.path().join(PLACING).exists());
        assert_eq!(placed, d.path().join("A - B [x] (2).opus"));
        assert_eq!(std::fs::read(&theirs).unwrap(), b"user's file");
        assert_eq!(std::fs::read(&placed).unwrap(), b"new download");
        assert!(is_owned(&db.conn(), &placed));
        assert!(!is_owned(&db.conn(), &theirs));
    }

    #[test]
    fn files_murmur_didnt_make_are_never_edited() {
        let d = tempfile::tempdir().unwrap();
        let theirs = d.path().join("song.mp3");
        std::fs::write(&theirs, b"user's file").unwrap();
        let db = db();
        let r = edit_owned(&db.conn(), &theirs, Backup::Yes, |_| panic!("must not run"));
        assert!(matches!(r, Err(FileError::NotOwned(_))));
        assert_eq!(std::fs::read(&theirs).unwrap(), b"user's file");
    }

    #[test]
    fn a_file_changed_outside_murmur_becomes_the_owners() {
        let d = tempfile::tempdir().unwrap();
        let db = db();
        let p = create_new(&db.conn(), d.path(), "song.opus", b"v1").unwrap();
        edit_owned(&db.conn(), &p, Backup::No, |t| {
            std::fs::write(t, b"v2").map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"v2");
        // Another program changes it.
        std::fs::write(&p, b"edited in MusicBee").unwrap();
        let r = edit_owned(&db.conn(), &p, Backup::No, |_| panic!("must not run"));
        assert!(matches!(r, Err(FileError::ChangedOutside(_))));
        assert_eq!(std::fs::read(&p).unwrap(), b"edited in MusicBee");
    }

    #[test]
    fn a_failed_edit_leaves_the_file_as_it_was() {
        let d = tempfile::tempdir().unwrap();
        let db = db();
        let p = create_new(&db.conn(), d.path(), "song.opus", b"v1").unwrap();
        let r = edit_owned(&db.conn(), &p, Backup::No, |_| {
            Err("tag write failed".into())
        });
        assert!(r.is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"v1");
        assert_eq!(
            std::fs::read_dir(d.path()).unwrap().count(),
            1,
            "no temp file left"
        );
        assert!(is_owned(&db.conn(), &p));
    }

    #[test]
    fn edits_back_up_the_file_first() {
        let d = tempfile::tempdir().unwrap();
        let dbdir = tempfile::tempdir().unwrap();
        let db = Database::open(&dbdir.path().join("murmur.db")).unwrap();
        let p = create_new(&db.conn(), d.path(), "song.opus", b"v1").unwrap();
        edit_owned(&db.conn(), &p, Backup::Yes, |t| {
            std::fs::write(t, b"v2").map_err(|e| e.to_string())
        })
        .unwrap();
        let backups: Vec<_> = std::fs::read_dir(dbdir.path().join("backups"))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(std::fs::read(backups[0].path()).unwrap(), b"v1");
    }

    #[test]
    fn replacing_a_file_murmur_didnt_make_needs_confirmation() {
        let d = tempfile::tempdir().unwrap();
        let dbdir = tempfile::tempdir().unwrap();
        let db = Database::open(&dbdir.path().join("murmur.db")).unwrap();
        let list = d.path().join("Gym.m3u");
        std::fs::write(&list, b"MusicBee's list").unwrap();
        let r = write_chosen(&db.conn(), &list, b"Murmur's list", false);
        assert!(matches!(r, Err(FileError::NeedsConfirm(_))));
        assert_eq!(std::fs::read(&list).unwrap(), b"MusicBee's list");

        write_chosen(&db.conn(), &list, b"Murmur's list", true).unwrap();
        assert_eq!(std::fs::read(&list).unwrap(), b"Murmur's list");
        let backup = std::fs::read_dir(dbdir.path().join("backups"))
            .unwrap()
            .flatten()
            .next()
            .unwrap();
        assert_eq!(std::fs::read(backup.path()).unwrap(), b"MusicBee's list");

        // Murmur's own export is replaced without asking again.
        write_chosen(&db.conn(), &list, b"Murmur's list v2", false).unwrap();
        assert_eq!(std::fs::read(&list).unwrap(), b"Murmur's list v2");
    }

    #[test]
    fn moves_never_replace_a_file() {
        let d = tempfile::tempdir().unwrap();
        let db = db();
        let from = d.path().join("rap").join("song.mp3");
        std::fs::create_dir_all(from.parent().unwrap()).unwrap();
        std::fs::write(&from, b"song").unwrap();
        let other = d.path().join("A").join("song.mp3");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        std::fs::write(&other, b"another song").unwrap();
        let r = move_file(&db.conn(), &from, &other);
        assert!(matches!(r, Err(FileError::Taken(_))));
        assert_eq!(std::fs::read(&other).unwrap(), b"another song");
        assert_eq!(std::fs::read(&from).unwrap(), b"song");

        let to = d.path().join("B").join("Album").join("01 song.mp3");
        let made = move_file(&db.conn(), &from, &to).unwrap();
        assert_eq!(
            made,
            vec![d.path().join("B"), d.path().join("B").join("Album")]
        );
        assert!(!from.exists());
        assert_eq!(std::fs::read(&to).unwrap(), b"song");
        assert!(remove_empty_folder(&d.path().join("rap")));
        assert!(
            !remove_empty_folder(&d.path().join("A")),
            "a folder with a file stays"
        );
    }

    #[test]
    fn a_moved_download_stays_murmur_s() {
        let d = tempfile::tempdir().unwrap();
        let db = db();
        let p = create_new(&db.conn(), d.path(), "song.opus", b"v1").unwrap();
        let to = d.path().join("X").join("song.opus");
        move_file(&db.conn(), &p, &to).unwrap();
        assert!(is_owned(&db.conn(), &to));
        assert!(!is_recorded(&db.conn(), &p));
    }

    #[test]
    fn new_chosen_files_are_made() {
        let d = tempfile::tempdir().unwrap();
        let db = db();
        let list = d.path().join("New.m3u8");
        write_chosen(&db.conn(), &list, b"x", false).unwrap();
        assert_eq!(std::fs::read(&list).unwrap(), b"x");
        assert!(is_owned(&db.conn(), &list));
    }

    #[test]
    fn a_tag_edit_keeps_a_copy_and_goes_back_byte_for_byte() {
        use crate::tagedit::{Changes, Field};
        let db = db();
        let conn = db.conn();
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("theirs.wav");
        crate::tags::tests::write_wav(&p);
        let original = std::fs::read(&p).unwrap();
        let change: Changes = [(Field::Title, Some("New".to_string()))].into();

        // The user's own file, which every other writer refuses.
        assert!(!is_owned(&conn, &p));
        let edit = edit_song(&conn, &p, &change).unwrap();
        assert_eq!(std::fs::read(&edit.backup).unwrap(), original);
        assert_eq!(crate::tags::read(&p).unwrap().title.as_deref(), Some("New"));
        assert!(!is_owned(&conn, &p), "editing doesn't make it Murmur's");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);

        assert!(can_put_back(&p, &edit));
        put_back_song(&conn, &p, &edit).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), original);

        // Changed by something else since: left alone.
        let edit = edit_song(&conn, &p, &change).unwrap();
        std::fs::write(&p, b"someone else's").unwrap();
        assert!(matches!(
            put_back_song(&conn, &p, &edit),
            Err(FileError::ChangedSince(_))
        ));
        assert_eq!(std::fs::read(&p).unwrap(), b"someone else's");

        // Not music: refused, and nothing changes.
        assert!(edit_song(&conn, &p, &change).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"someone else's");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }
}
