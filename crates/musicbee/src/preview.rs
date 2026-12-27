//! What an import would bring in, worked out without saving anything: the
//! songs in MusicBee's files matched to the library by file path.

use std::collections::HashMap;
use std::path::Path;

use murmur_core::files::path_key;
use rusqlite::Connection;
use serde::Serialize;

use crate::{m3u, xml};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Rating {
    pub track_id: i64,
    pub rating: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Count {
    pub track_id: i64,
    pub plays: u64,
    pub skips: u64,
    pub last_played: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Added {
    pub track_id: i64,
    /// MusicBee's date, only when it's earlier than Murmur's.
    pub date_added: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Playlist {
    pub name: String,
    pub folder: Option<String>,
    /// Library songs, in order.
    pub track_ids: Vec<i64>,
    /// Songs in the list that the library doesn't have.
    pub missing: usize,
    pub file: Option<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct Preview {
    pub xml: Option<String>,
    pub playlists_dir: Option<String>,
    /// Songs in MusicBee's library file.
    pub songs: usize,
    /// Of those, songs Murmur's library has (same file).
    pub matched: usize,
    /// Files MusicBee lists that the library doesn't have (first 200).
    pub not_found: Vec<String>,
    pub not_found_count: usize,
    pub ratings: Vec<Rating>,
    pub counts: Vec<Count>,
    pub dates: Vec<Added>,
    pub playlists: Vec<Playlist>,
    /// Auto playlists: listed, not imported.
    pub auto_playlists: Vec<String>,
    /// What couldn't be read, in words.
    pub problems: Vec<String>,
}

/// Library songs by file: path key → (id, added_at).
fn library(conn: &Connection) -> rusqlite::Result<HashMap<String, (i64, String)>> {
    let mut st =
        conn.prepare("SELECT id, file_path, added_at FROM tracks WHERE file_path IS NOT NULL")?;
    let rows = st.query_map([], |r| {
        Ok((path_key(&r.get::<_, String>(1)?), (r.get(0)?, r.get(2)?)))
    })?;
    rows.collect()
}

/// MusicBee writes "\u{FFFD}" for characters in a file name it can't put in
/// the XML. Such a song is found in its folder by the rest of its name, in
/// order, and the same size. Only reads the folder's listing.
fn find_mangled(path: &str, size: Option<u64>) -> Option<String> {
    const BAD: char = '\u{FFFD}';
    if !path.contains(BAD) {
        return None;
    }
    let size = size?;
    let (dir, name) = path.rsplit_once('\\')?;
    let parts: Vec<&str> = name.split(BAD).filter(|p| !p.is_empty()).collect();
    let mut hits = std::fs::read_dir(dir).ok()?.flatten().filter(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        let mut at = 0;
        let in_order = parts.iter().all(|p| match n[at..].find(p) {
            Some(i) => {
                at += i + p.len();
                true
            }
            None => false,
        });
        in_order && e.metadata().is_ok_and(|m| m.len() == size)
    });
    let hit = hits.next()?;
    // Two files that both fit: don't guess.
    if hits.next().is_some() {
        return None;
    }
    Some(hit.path().display().to_string())
}

fn name_of(p: &str) -> String {
    p.rsplit(['\\', '/']).next().unwrap_or(p).to_string()
}

pub fn build(
    conn: &Connection,
    xml_path: Option<&Path>,
    playlists_dir: Option<&Path>,
) -> rusqlite::Result<Preview> {
    let lib = library(conn)?;
    let mut out = Preview {
        xml: xml_path.map(|p| p.display().to_string()),
        playlists_dir: playlists_dir.map(|p| p.display().to_string()),
        ..Default::default()
    };
    let find = |p: &str| lib.get(&path_key(p));

    let mut xml_lists = Vec::new();
    if let Some(x) = xml_path {
        match xml::read(x) {
            Ok(l) => {
                out.songs = l.songs.len();
                for s in &l.songs {
                    let found = find(&s.path).or_else(|| {
                        find_mangled(&s.path, s.size).and_then(|p| lib.get(&path_key(&p)))
                    });
                    let Some((id, added)) = found else {
                        out.not_found_count += 1;
                        if out.not_found.len() < 200 {
                            out.not_found.push(s.path.clone());
                        }
                        continue;
                    };
                    out.matched += 1;
                    if let Some(r) = s.rating {
                        out.ratings.push(Rating {
                            track_id: *id,
                            rating: r,
                        });
                    }
                    if s.plays > 0 || s.skips > 0 {
                        out.counts.push(Count {
                            track_id: *id,
                            plays: s.plays,
                            skips: s.skips,
                            last_played: s.last_played.clone(),
                        });
                    }
                    if let Some(d) = &s.date_added {
                        // Both are `YYYY-MM-DDTHH:MM:SSZ`, so text order is time order.
                        if d.as_str() < added.as_str() {
                            out.dates.push(Added {
                                track_id: *id,
                                date_added: d.clone(),
                            });
                        }
                    }
                }
                xml_lists = l.playlists;
            }
            Err(e) => out.problems.push(format!("{}: {e}", x.display())),
        }
    }

    let mut from_folder = false;
    if let Some(dir) = playlists_dir {
        match m3u::read(dir) {
            Ok(f) => {
                from_folder = !f.playlists.is_empty();
                for p in f.playlists {
                    let mut ids = Vec::new();
                    let mut missing = 0;
                    for path in &p.paths {
                        match find(path) {
                            Some((id, _)) => ids.push(*id),
                            None => missing += 1,
                        }
                    }
                    out.playlists.push(Playlist {
                        name: p.name,
                        folder: p.folder,
                        track_ids: ids,
                        missing,
                        file: Some(p.file),
                    });
                }
                out.auto_playlists = f.auto.iter().map(|a| name_of(a)).collect();
                for u in f.unreadable {
                    out.problems.push(format!("{u}: couldn't be read"));
                }
            }
            Err(e) => out.problems.push(e),
        }
    }
    // No playlists folder: the library file's own playlists.
    if !from_folder {
        for p in xml_lists {
            if p.auto {
                out.auto_playlists.push(p.name);
                continue;
            }
            let mut ids = Vec::new();
            let mut missing = 0;
            for path in &p.paths {
                match find(path) {
                    Some((id, _)) => ids.push(*id),
                    None => missing += 1,
                }
            }
            out.playlists.push(Playlist {
                name: p.name,
                folder: None,
                track_ids: ids,
                missing,
                file: None,
            });
        }
    }
    Ok(out)
}
