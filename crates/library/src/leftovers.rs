//! Leftover files: music files on disk that aren't in the library. A song
//! that was removed, a copy merged into another song and a file swapped for
//! another one all leave their file where it was, and scans skip it.
//!
//! Listed from the library folders, plus Murmur's own downloads wherever they
//! are. A file the user dropped on the app from some other folder and took
//! out again isn't a leftover: it was theirs, and it's still where they had it.
//!
//! The user can send a file to the Recycle Bin, add it to the library again,
//! or say it's fine where it is. Every change first makes the list again and
//! takes only files on it, so a request can never name any other file.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use murmur_core::files::{self, stored_path, LeftOut};
use murmur_core::{merge, tracks};
use rusqlite::Connection;
use serde::Serialize;

use crate::{scan, Library};

pub const MIGRATIONS: &[murmur_core::Migration] = &[murmur_core::Migration {
    version: 1,
    name: "leftover files the user is fine with",
    sql: "
    CREATE TABLE library_leftovers_kept (
        path_key TEXT PRIMARY KEY
    );
    ",
}];

/// Why the file isn't in the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    Removed,
    Merged,
    Swapped,
    /// Left out before Murmur noted why.
    Earlier,
    /// Nobody left it out: the library just doesn't have it.
    NotAdded,
}

/// The song a merged or swapped file was about.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Song {
    pub id: i64,
    pub title: String,
    pub artist: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Leftover {
    pub path: String,
    pub size: u64,
    pub why: Why,
    /// None when that song has left the library since.
    pub song: Option<Song>,
    /// The user said to leave it where it is.
    pub kept: bool,
}

/// A file something couldn't be done with, and why.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Failed {
    pub path: String,
    pub why: String,
}

/// What was deleted, by the token Undo takes.
#[derive(Default)]
pub struct Deleted {
    last: i64,
    files: HashMap<i64, Vec<PathBuf>>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct DeleteReport {
    /// None when no file went.
    pub undo: Option<i64>,
    pub deleted: usize,
    pub failed: Vec<Failed>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct AddReport {
    pub track_ids: Vec<i64>,
    pub failed: Vec<Failed>,
}

const GONE: &str = "It isn't a leftover file any more";

fn song(conn: &Connection, id: i64) -> rusqlite::Result<Option<Song>> {
    Ok(merge::resolve(conn, id)?.map(|t| Song {
        id: t.id,
        title: t.title,
        artist: t.artist,
    }))
}

fn kept(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut st = conn.prepare("SELECT path_key FROM library_leftovers_kept")?;
    let rows = st.query_map([], |r| r.get(0))?;
    rows.collect()
}

impl Library {
    /// Every leftover file, by path. Walks the folders: run it off the async
    /// threads.
    pub fn leftovers(&self) -> rusqlite::Result<Vec<Leftover>> {
        let opts = self.options();
        let mut found = Vec::new();
        for f in &opts.folders {
            // A folder that can't be read (a drive not plugged in) has none.
            let _ = scan::walk(f, &opts, &mut found);
        }
        // While a scan runs, a file it's about to add isn't left over.
        let scanning = self.status().scanning;
        // Asked after the walk: a song saved meanwhile is in the library.
        let conn = self.db().conn();
        let known: HashSet<String> = tracks::file_paths(&conn)?
            .iter()
            .map(|p| files::path_key(p))
            .collect();
        let left_out = files::left_out(&conn)?;
        let mut why: HashMap<String, LeftOut> = merge::merged_files(&conn)?
            .into_iter()
            .map(|(key, id)| (key, LeftOut::Merged(id)))
            .collect();
        why.extend(files::left_out_reasons(&conn)?);
        let kept = kept(&conn)?;
        found.extend(files::left_out_owned(&conn)?.into_iter().map(PathBuf::from));

        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for p in found {
            let path = stored_path(&p);
            let key = files::path_key(&path);
            if known.contains(&key) || !seen.insert(key.clone()) {
                continue;
            }
            let Some(meta) = p.symlink_metadata().ok().filter(|m| m.is_file()) else {
                continue;
            };
            let (why, about) = match (left_out.contains(&key), why.get(&key)) {
                (false, _) if scanning => continue,
                (false, _) => (Why::NotAdded, None),
                (true, None) => (Why::Earlier, None),
                (true, Some(LeftOut::Removed)) => (Why::Removed, None),
                (true, Some(LeftOut::Merged(id))) => (Why::Merged, song(&conn, *id)?),
                (true, Some(LeftOut::Swapped(id))) => (Why::Swapped, song(&conn, *id)?),
            };
            out.push(Leftover {
                kept: kept.contains(&key),
                size: meta.len(),
                path,
                why,
                song: about,
            });
        }
        out.sort_by_cached_key(|l| l.path.to_lowercase());
        Ok(out)
    }

    /// The asked files that are on the list now, and the ones that aren't.
    fn listed(&self, paths: &[String]) -> Result<(Vec<String>, Vec<Failed>), String> {
        let now: HashSet<String> = self
            .leftovers()
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|l| l.path)
            .collect();
        let (yes, no): (Vec<String>, Vec<String>) =
            paths.iter().cloned().partition(|p| now.contains(p));
        let failed = no
            .into_iter()
            .map(|path| Failed {
                path,
                why: GONE.into(),
            })
            .collect();
        Ok((yes, failed))
    }

    /// Sends leftover files to the Recycle Bin (the user confirmed it). One
    /// that can't go stays where it is.
    pub fn delete_leftovers(&self, paths: &[String]) -> Result<DeleteReport, String> {
        // Listed before the library is held, which reads as a scan.
        let (paths, failed) = self.listed(paths)?;
        let _hold = self.hold().ok_or(BUSY)?;
        let mut report = DeleteReport {
            failed,
            ..Default::default()
        };
        let mut gone = Vec::new();
        for path in paths {
            // Asked again right before, with the database held: another song
            // may have been given this file since.
            let conn = self.db().conn();
            let r = match files::in_library(&conn, Path::new(&path)) {
                Ok(true) => Err("A song in your library plays it".to_string()),
                Ok(false) => files::recycle(self.inner.bin.as_ref(), Path::new(&path))
                    .map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            match r {
                Ok(()) => gone.push(PathBuf::from(path)),
                Err(why) => report.failed.push(Failed { path, why }),
            }
        }
        report.deleted = gone.len();
        if !gone.is_empty() {
            let mut d = self.deleted();
            // From the clock, so a token from before a restart never fits.
            let now = std::time::UNIX_EPOCH
                .elapsed()
                .map_or(0, |t| t.as_millis() as i64);
            d.last = now.max(d.last + 1);
            let token = d.last;
            d.files.insert(token, gone);
            report.undo = Some(token);
        }
        Ok(report)
    }

    fn deleted(&self) -> std::sync::MutexGuard<'_, Deleted> {
        self.inner.deleted.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes the files of one delete out of the Recycle Bin again. Returns
    /// how many came back and how many couldn't; None when it's not known.
    pub fn undo_delete(&self, token: i64) -> Option<(usize, usize)> {
        let gone = self.deleted().files.remove(&token)?;
        let all = gone.len();
        let back = gone
            .iter()
            .filter(|p| {
                self.inner.bin.put_back(p).unwrap_or_else(|e| {
                    tracing::warn!("couldn't take {} out of the Recycle Bin: {e}", p.display());
                    false
                })
            })
            .count();
        Some((back, all - back))
    }

    /// Adds leftover files to the library again, where they are.
    pub fn add_leftovers(&self, paths: &[String]) -> Result<AddReport, String> {
        let (paths, failed) = self.listed(paths)?;
        let _hold = self.hold().ok_or(BUSY)?;
        let mut report = AddReport {
            failed,
            ..Default::default()
        };
        for path in paths {
            match scan::add_file(self.db(), Path::new(&path)) {
                Ok(id) => {
                    // Left out again some day, it's asked about again.
                    let _ = self.db().conn().execute(
                        "DELETE FROM library_leftovers_kept WHERE path_key = ?1",
                        [files::path_key(&path)],
                    );
                    report.track_ids.push(id)
                }
                Err(e) => {
                    tracing::warn!("couldn't add {path} again: {e}");
                    report.failed.push(Failed {
                        path,
                        why: "Its song couldn't be added".into(),
                    });
                }
            }
        }
        Ok(report)
    }

    /// Marks files as fine where they are, or takes that back.
    pub fn leave_leftovers(&self, paths: &[String], leave: bool) -> Result<usize, String> {
        let (paths, _) = self.listed(paths)?;
        let conn = self.db().conn();
        let sql = if leave {
            "INSERT OR IGNORE INTO library_leftovers_kept (path_key) VALUES (?1)"
        } else {
            "DELETE FROM library_leftovers_kept WHERE path_key = ?1"
        };
        for p in &paths {
            conn.execute(sql, [files::path_key(p)])
                .map_err(|e| e.to_string())?;
        }
        Ok(paths.len())
    }

    /// Shows a leftover file in the system's file manager.
    pub fn reveal_leftover(&self, path: &str) -> Result<(), String> {
        let (yes, _) = self.listed(&[path.to_string()])?;
        let path = yes.first().ok_or(GONE)?;
        files::reveal(path).map_err(|e| e.to_string())
    }
}

/// What the routes answer while a scan or an organize run has the files.
pub const BUSY: &str = "the library is busy; try again in a moment";
