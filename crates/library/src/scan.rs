//! Reading music folders into the library.
//!
//! A scan walks the folders, skips every file the library already has (by
//! path, so Murmur's own downloads aren't added twice), and reads the rest:
//! title, artists, album and length from the tags, and any YouTube or
//! SoundCloud link stored in them. Files are opened read-only.
//!
//! Each file's size and modified time are kept, so a scan also
//! notices a file changed in another program (its tags are read again), a
//! file that's gone (the song is marked missing, never removed), and a file
//! moved to another folder (the song follows it). Excluded folders and files
//! under the minimum size are skipped, as in MusicBee.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use rusqlite::params;

use murmur_core::tracks::{self, NewTrack};
use murmur_core::{source_url, tags, Database};
use serde::{Deserialize, Serialize};

/// The formats the library plays.
pub const EXTENSIONS: &[&str] = &["mp3", "flac", "wav", "ogg", "opus", "m4a"];

/// Songs are saved this many at a time.
const BATCH: usize = 200;

pub const MIGRATIONS: &[murmur_core::Migration] = &[murmur_core::Migration {
    version: 1,
    name: "files the scan has seen",
    sql: "
    CREATE TABLE library_files (
        track_id    INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        size        INTEGER NOT NULL,
        modified_ns INTEGER NOT NULL,
        -- 1 while the file isn't where the library expects it.
        missing     INTEGER NOT NULL DEFAULT 0
    );
    ",
}];

/// What a scan reads, and what it leaves out.
#[derive(Debug, Clone, Default)]
pub struct ScanOptions {
    pub folders: Vec<PathBuf>,
    /// Folders inside the library folders that are skipped.
    pub exclude: Vec<PathBuf>,
    /// Files smaller than this (bytes) are skipped.
    pub min_size: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScanReport {
    /// Music files in the folders.
    pub found: u64,
    /// Songs added to the library by this scan.
    pub added: u64,
    /// Files whose tags couldn't be read (added by their file name).
    pub unreadable: u64,
    /// Configured folders that don't exist or can't be opened.
    pub missing_folders: Vec<String>,
    /// Songs whose file changed since the last scan (tags read again).
    #[serde(default)]
    pub changed: u64,
    /// Songs whose file was moved (the song follows it).
    #[serde(default)]
    pub moved: u64,
    /// Songs whose file is gone.
    #[serde(default)]
    pub missing: u64,
    pub finished_at: String,
}

pub use murmur_core::files::path_key;

/// Size and modified time (nanoseconds since 1970).
fn stamp(p: &Path) -> Option<(i64, i64)> {
    let m = std::fs::metadata(p).ok()?;
    let ns = m
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    Some((m.len() as i64, ns))
}

fn under(p: &str, folder: &str) -> bool {
    let (p, f) = (path_key(p), path_key(folder));
    p.starts_with(&format!("{f}\\"))
}

fn is_music(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Every music file under `root`. Links to folders aren't followed, so a
/// loop can't make the walk endless.
pub(crate) fn walk(root: &Path, opts: &ScanOptions, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let excluded: Vec<String> = opts
        .exclude
        .iter()
        .map(|e| path_key(&e.display().to_string()))
        .collect();
    let mut stack = vec![root.to_path_buf()];
    let mut first = true;
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            // The folder itself missing is reported; a subfolder is skipped.
            Err(e) if first => return Err(e),
            Err(e) => {
                tracing::warn!(dir = %dir.display(), "skipped a folder that can't be read: {e}");
                continue;
            }
        };
        first = false;
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                if !excluded.contains(&path_key(&path.display().to_string())) {
                    stack.push(path);
                }
            } else if kind.is_file() && is_music(&path) {
                let big_enough =
                    opts.min_size == 0 || entry.metadata().is_ok_and(|m| m.len() >= opts.min_size);
                if big_enough {
                    out.push(path);
                }
            }
        }
    }
    Ok(())
}

/// What one file adds to the library.
fn read_song(path: &Path) -> (NewTrack, bool) {
    let shown_path = murmur_core::files::stored_path(path);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| shown_path.clone());
    let format = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    let (info, readable) = match tags::read(path) {
        Ok(i) => (i, true),
        Err(e) => {
            tracing::debug!(file = %shown_path, "tags not read: {e}");
            (tags::FileInfo::default(), false)
        }
    };
    // The first link to a song on a supported site ties the file to it.
    let link = info.links.iter().find_map(|l| source_url::clean(l).ok());
    let new = NewTrack {
        source: link
            .as_ref()
            .map(|c| c.site.source().to_string())
            .unwrap_or_else(|| "local".into()),
        source_id: link.as_ref().and_then(|c| c.source_id.clone()),
        source_url: link.map(|c| c.url),
        title: info.title.unwrap_or(stem),
        artist: info.artist,
        album: info.album,
        duration: info.duration,
        file_path: Some(shown_path),
        format,
        raw_metadata: None,
        cover_url: None,
    };
    (new, readable)
}

/// Adds one file's song: a streaming entry for the same song gets the file;
/// a song that already has another file stays, and this file is added as a
/// song of its own (a second copy on disk).
fn save(conn: &rusqlite::Connection, mut new: NewTrack) -> rusqlite::Result<(Option<i64>, bool)> {
    if new.source != "local" {
        let existing = tracks::find_song(
            conn,
            &new.source,
            new.source_id.as_deref(),
            new.source_url.as_deref(),
        )?;
        match existing {
            Some(t) if t.file_path.is_none() => {
                tracks::attach_file(conn, t.id, &new)?;
                return Ok((Some(t.id), true));
            }
            Some(_) => {
                new.source = "local".into();
                new.source_id = None;
            }
            None => {}
        }
    }
    let (t, inserted) = tracks::insert_or_get(conn, &new)?;
    // A song kept under another file isn't this file's.
    let ours = t.file_path.as_deref().map(path_key) == new.file_path.as_deref().map(path_key);
    Ok((ours.then_some(t.id), inserted))
}

/// Reads one file that was just put in a library folder (a file dropped on
/// the app) and adds its song, so it can play right away. A file with no
/// tags is titled by its file name and gets no artist. Returns the song's ID.
pub fn add_file(db: &Database, path: &Path) -> rusqlite::Result<i64> {
    let (new, _) = read_song(path);
    let st = stamp(path);
    let conn = db.conn();
    // Dropping a file that was removed from the library brings it back.
    murmur_core::files::take_back(&conn, &path.display().to_string())?;
    let (id, _) = save(&conn, new)?;
    // A file whose song is kept under another file isn't added.
    let id = id.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
    if let Some(st) = st {
        set_stamp(&conn, id, st)?;
    }
    Ok(id)
}

/// Why a song's file couldn't be swapped for another.
#[derive(Debug, PartialEq)]
pub enum SwapError {
    /// The song isn't in the library, or has no file to swap.
    NoSong,
    /// The new file can't stand in for the song's own, and why.
    Unfit(String),
    /// Another song plays that file.
    Taken,
    Db(String),
}

impl From<rusqlite::Error> for SwapError {
    fn from(e: rusqlite::Error) -> Self {
        SwapError::Db(e.to_string())
    }
}

/// How far apart two files of the same song can be in length, in seconds.
const SAME_LENGTH: f64 = 2.0;

/// Makes `path` the song's file, in place of the one it has. The song keeps
/// its ID, and with it its names, rating, plays, playlist places, lyrics and
/// the day it was added. Both files stay as they are: the old one is only
/// left out of the library, so a scan doesn't add it as another song.
/// Swapping back is the same call with the old path. Returns the old path.
pub fn swap_file(db: &Database, id: i64, path: &Path) -> Result<String, SwapError> {
    let unfit = |m: &str| SwapError::Unfit(m.to_string());
    if !path.is_absolute() || !path.is_file() || !is_music(path) {
        return Err(unfit("that isn't a music file"));
    }
    let info = tags::read(path).map_err(|_| unfit("that file can't be read"))?;
    let length = info
        .duration
        .ok_or_else(|| unfit("that file has no length"))?;
    let st = stamp(path).ok_or_else(|| unfit("that file can't be read"))?;
    let new = murmur_core::files::stored_path(path);
    let format = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());

    let mut conn = db.conn();
    let tx = conn.transaction()?;
    let song = tracks::get(&tx, id)?.ok_or(SwapError::NoSong)?;
    let old = song.file_path.ok_or(SwapError::NoSong)?;
    if path_key(&old) == path_key(&new) {
        return Err(unfit("that is the song's file already"));
    }
    if song
        .duration
        .is_some_and(|d| (d - length).abs() > SAME_LENGTH)
    {
        return Err(unfit("that file isn't as long as the song"));
    }
    let others: Vec<String> = tx
        .prepare("SELECT file_path FROM tracks WHERE file_path IS NOT NULL AND id <> ?1")?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if others.iter().any(|p| path_key(p) == path_key(&new)) {
        return Err(SwapError::Taken);
    }
    if !tracks::move_file(&tx, id, &old, &new)? {
        return Err(SwapError::NoSong);
    }
    tx.execute(
        "UPDATE tracks SET format = ?2, duration = ?3 WHERE id = ?1",
        params![id, format, length],
    )?;
    set_stamp(&tx, id, st)?;
    murmur_core::files::take_back(&tx, &new)?;
    // Unless another song plays the old file: then scans still want it.
    if !others.iter().any(|p| path_key(p) == path_key(&old)) {
        murmur_core::files::leave_out(&tx, &old, murmur_core::files::LeftOut::Swapped(id))?;
    }
    tx.commit()?;
    Ok(old)
}

/// A new file: its song, whether its tags were readable, and its stamp.
type Read = (NewTrack, bool, Option<(i64, i64)>);

/// A song the library has a file for, as the scan compares it.
struct Known {
    track_id: i64,
    path: String,
    /// Size and modified time from the last scan, if it saw the file.
    stamp: Option<(i64, i64)>,
    missing: bool,
    /// Murmur downloaded it (its names are kept by the downloads module).
    downloaded: bool,
    title: String,
    duration: Option<f64>,
}

fn known_files(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<Known>> {
    let mut st = conn.prepare(
        "SELECT t.id, t.file_path, f.size, f.modified_ns, COALESCE(f.missing, 0),
                t.raw_metadata IS NOT NULL, t.title, t.duration
         FROM tracks t LEFT JOIN library_files f ON f.track_id = t.id
         WHERE t.file_path IS NOT NULL",
    )?;
    let rows = st.query_map([], |r| {
        let size: Option<i64> = r.get(2)?;
        let ns: Option<i64> = r.get(3)?;
        Ok(Known {
            track_id: r.get(0)?,
            path: r.get(1)?,
            stamp: size.zip(ns),
            missing: r.get::<_, i64>(4)? != 0,
            downloaded: r.get(5)?,
            title: r.get(6)?,
            duration: r.get(7)?,
        })
    })?;
    rows.collect()
}

fn set_stamp(
    conn: &rusqlite::Connection,
    track_id: i64,
    stamp: (i64, i64),
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO library_files (track_id, size, modified_ns, missing) VALUES (?1, ?2, ?3, 0)
         ON CONFLICT (track_id) DO UPDATE SET size = ?2, modified_ns = ?3, missing = 0",
        params![track_id, stamp.0, stamp.1],
    )?;
    Ok(())
}

fn set_missing(conn: &rusqlite::Connection, track_id: i64, missing: bool) -> rusqlite::Result<()> {
    let changed = conn.execute(
        "UPDATE library_files SET missing = ?2 WHERE track_id = ?1",
        params![track_id, missing as i64],
    )?;
    if changed == 0 && missing {
        conn.execute(
            "INSERT INTO library_files (track_id, size, modified_ns, missing) VALUES (?1, -1, 0, 1)",
            [track_id],
        )?;
    }
    Ok(())
}

/// Whether a new file is the same song as a missing one: same size, same
/// title, and the same length when both are known.
fn same_song(k: &Known, new: &NewTrack, size: i64) -> bool {
    let same_size = k.stamp.is_some_and(|(s, _)| s == size);
    let same_title = names_key(&k.title) == names_key(&new.title);
    let same_length = match (k.duration, new.duration) {
        (Some(a), Some(b)) => (a - b).abs() <= 1.0,
        _ => true,
    };
    same_size && same_title && same_length
}

/// A renamed file with no title tag is titled by its new name, so `same_song`
/// can't see it. Its size, modified time (which a rename keeps, to the
/// nanosecond) and length still say it's the one.
fn same_file(k: &Known, new: &NewTrack, stamp: Option<(i64, i64)>) -> bool {
    let same_length =
        matches!((k.duration, new.duration), (Some(a), Some(b)) if (a - b).abs() <= 1.0);
    k.stamp.is_some() && k.stamp == stamp && same_length
}

fn names_key(s: &str) -> String {
    s.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Scans the folders: new files are read and added, changed files read
/// again, moved files followed, and gone files marked missing. Files are
/// only ever read.
pub fn scan(db: &Database, opts: &ScanOptions) -> ScanReport {
    let mut report = ScanReport::default();
    let known = match known_files(&db.conn()) {
        Ok(k) => k,
        Err(e) => {
            tracing::error!("could not read the library: {e}");
            return report;
        }
    };
    let mut files = Vec::new();
    for f in &opts.folders {
        if let Err(e) = walk(f, opts, &mut files) {
            tracing::warn!(folder = %f.display(), "library folder not read: {e}");
            report.missing_folders.push(f.display().to_string());
        }
    }
    report.found = files.len() as u64;

    let by_key: HashMap<String, &Known> = known.iter().map(|k| (path_key(&k.path), k)).collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut new_files: Vec<PathBuf> = Vec::new();
    // (track, stamp now, read the tags again)
    let mut updates: Vec<(i64, (i64, i64), Option<PathBuf>)> = Vec::new();
    // Files taken out of the library on purpose stay out (never deleted).
    let left_out = murmur_core::files::left_out(&db.conn()).unwrap_or_default();
    for p in files {
        let key = path_key(&p.display().to_string());
        if !seen.insert(key.clone()) {
            continue;
        }
        let Some(now) = stamp(&p) else { continue };
        match by_key.get(&key) {
            None if left_out.contains(&key) => {}
            None => new_files.push(p),
            Some(k) if k.stamp == Some(now) && !k.missing => {}
            Some(k) => {
                // Changed in another program: read again, unless it's one of
                // Murmur's downloads (whose names the downloads module keeps).
                let reread = (k.stamp.is_some_and(|s| s.0 >= 0 && s != now) && !k.downloaded)
                    .then(|| p.clone());
                updates.push((k.track_id, now, reread));
            }
        }
    }

    // Gone: a file the library knows that isn't on disk. A folder that's
    // missing altogether (a drive not plugged in) marks nothing.
    let gone: Vec<&Known> = known
        .iter()
        .filter(|k| !seen.contains(&path_key(&k.path)))
        .filter(|k| !report.missing_folders.iter().any(|f| under(&k.path, f)))
        .filter(|k| !Path::new(&k.path).exists())
        .collect();

    {
        let mut conn = db.conn();
        let saved = (|| -> rusqlite::Result<()> {
            let tx = conn.transaction()?;
            for (id, now, reread) in &updates {
                if let Some(p) = reread {
                    let (song, readable) = read_song(p);
                    // Half written, locked or damaged: the song keeps the
                    // names it has, and the next scan reads it again.
                    if !readable {
                        report.unreadable += 1;
                        set_missing(&tx, *id, false)?;
                        continue;
                    }
                    tx.execute(
                        "UPDATE tracks SET title = ?2, artist = ?3, album = ?4,
                                duration = COALESCE(?5, duration) WHERE id = ?1",
                        params![id, song.title, song.artist, song.album, song.duration],
                    )?;
                    report.changed += 1;
                }
                set_stamp(&tx, *id, *now)?;
            }
            tx.commit()
        })();
        if let Err(e) = saved {
            tracing::error!("could not save changed songs: {e}");
        }
    }

    let mut still_gone: HashSet<i64> = gone.iter().map(|k| k.track_id).collect();
    for chunk in new_files.chunks(BATCH) {
        // Read the tags without holding the database.
        let songs: Vec<Read> = chunk
            .iter()
            .map(|p| {
                let (s, ok) = read_song(p);
                (s, ok, stamp(p))
            })
            .collect();
        let mut conn = db.conn();
        let saved = (|| -> rusqlite::Result<(u64, u64, u64)> {
            let tx = conn.transaction()?;
            let (mut added, mut unreadable, mut moved) = (0, 0, 0);
            for (song, readable, st) in songs {
                if !readable {
                    unreadable += 1;
                }
                let size = st.map(|s| s.0).unwrap_or(-1);
                // A song whose file went missing, found in its new place.
                let was = gone
                    .iter()
                    .find(|k| still_gone.contains(&k.track_id) && same_song(k, &song, size))
                    .or_else(|| {
                        let mut same = gone.iter().filter(|k| {
                            still_gone.contains(&k.track_id) && same_file(k, &song, st)
                        });
                        same.next().filter(|_| same.next().is_none())
                    });
                if let Some(k) = was {
                    still_gone.remove(&k.track_id);
                    tx.execute(
                        "UPDATE tracks SET file_path = ?2 WHERE id = ?1",
                        params![k.track_id, song.file_path],
                    )?;
                    if let Some(st) = st {
                        set_stamp(&tx, k.track_id, st)?;
                    }
                    moved += 1;
                    continue;
                }
                let (id, inserted) = save(&tx, song)?;
                if inserted {
                    added += 1;
                }
                if let (Some(id), Some(st)) = (id, st) {
                    set_stamp(&tx, id, st)?;
                }
            }
            tx.commit()?;
            Ok((added, unreadable, moved))
        })();
        match saved {
            Ok((a, u, m)) => {
                report.added += a;
                report.unreadable += u;
                report.moved += m;
            }
            Err(e) => tracing::error!("could not save scanned songs: {e}"),
        }
    }

    {
        let conn = db.conn();
        for k in &known {
            let unplugged = report.missing_folders.iter().any(|f| under(&k.path, f));
            let found_again = seen.contains(&path_key(&k.path));
            let is_gone = still_gone.contains(&k.track_id);
            if !unplugged && !found_again && is_gone != k.missing {
                if let Err(e) = set_missing(&conn, k.track_id, is_gone) {
                    tracing::error!("could not mark a missing file: {e}");
                }
            }
        }
        report.missing = still_gone.len() as u64;
    }
    report.finished_at = now();
    report
}

fn now() -> String {
    // SQLite's clock, so the format matches the rest of the database.
    let db = rusqlite::Connection::open_in_memory().expect("in-memory database");
    db.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| {
        r.get(0)
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_compare_like_windows_does() {
        assert_eq!(
            path_key("D:/Music/Library/Rap/A.flac"),
            path_key(r"d:\music\library\rap\a.FLAC")
        );
    }
}
