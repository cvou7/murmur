//! Playlist imports done, so one can be undone exactly: the playlist the UI
//! made and the streaming entries it added to the library for it.

use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "playlist imports",
    sql: "
    CREATE TABLE playlist_imports (
        id          INTEGER PRIMARY KEY,
        imported_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        -- JSON: what was saved, see Record.
        record      TEXT NOT NULL,
        undone_at   TEXT
    );
    ",
}];

/// A song that was left out, kept with what's needed to find it later.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LeftOut {
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
    /// Where it was in the source playlist (0-based).
    #[serde(default)]
    pub index: usize,
    #[serde(default)]
    pub artists: Vec<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub cover: Option<String>,
    /// Its own stream, as the UI read it.
    #[serde(default)]
    pub stream: Option<serde_json::Value>,
    #[serde(default)]
    pub protected: bool,
    #[serde(default)]
    pub unavailable: bool,
    /// The user chose "Leave out": not counted as missing.
    #[serde(default)]
    pub skipped: bool,
    /// What was there to pick from, as the UI showed it.
    #[serde(default)]
    pub options: Vec<serde_json::Value>,
}

/// Which library entry a song of the source playlist became.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Placed {
    pub index: usize,
    pub track_id: i64,
}

/// What one import saved.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Record {
    /// The playlist link it came from (cleaned).
    pub link: String,
    pub site: String,
    pub name: String,
    pub playlist_id: i64,
    /// Library entries added for this import (streaming only when added).
    #[serde(default)]
    pub added_track_ids: Vec<i64>,
    #[serde(default)]
    pub songs: usize,
    #[serde(default)]
    pub left_out: Vec<LeftOut>,
    /// The songs that went in, so one found later lands in its old place.
    #[serde(default)]
    pub placed: Vec<Placed>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Import {
    pub id: i64,
    pub imported_at: String,
    pub undone_at: Option<String>,
    pub record: Record,
}

pub fn save(conn: &Connection, rec: &Record) -> rusqlite::Result<Import> {
    let json = serde_json::to_string(rec).expect("record serializes");
    conn.execute("INSERT INTO playlist_imports (record) VALUES (?1)", [json])?;
    let id = conn.last_insert_rowid();
    Ok(get(conn, id)?.expect("just saved"))
}

pub fn get(conn: &Connection, id: i64) -> rusqlite::Result<Option<Import>> {
    conn.query_row(
        "SELECT id, imported_at, undone_at, record FROM playlist_imports WHERE id = ?1",
        [id],
        row,
    )
    .optional()
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Import> {
    let json: String = r.get(3)?;
    Ok(Import {
        id: r.get(0)?,
        imported_at: r.get(1)?,
        undone_at: r.get(2)?,
        record: serde_json::from_str(&json).unwrap_or_default(),
    })
}

/// The newest imports that aren't undone.
pub fn recent(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Import>> {
    let mut stmt = conn.prepare(
        "SELECT id, imported_at, undone_at, record FROM playlist_imports
         WHERE undone_at IS NULL ORDER BY id DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], row)?;
    rows.collect()
}

/// The newest import that made this playlist and isn't undone.
pub fn for_playlist(conn: &Connection, playlist_id: i64) -> rusqlite::Result<Option<Import>> {
    let mut stmt = conn.prepare(
        "SELECT id, imported_at, undone_at, record FROM playlist_imports
         WHERE undone_at IS NULL ORDER BY id DESC",
    )?;
    for import in stmt.query_map([], row)? {
        let import = import?;
        if import.record.playlist_id == playlist_id {
            return Ok(Some(import));
        }
    }
    Ok(None)
}

/// Takes a left-out song off the list: it was added to the playlist
/// (`track_id`), or the user doesn't want it (none). `added` says the
/// library entry is new, so undoing the import removes it too.
pub fn settle(
    conn: &Connection,
    id: i64,
    index: usize,
    title: &str,
    track_id: Option<i64>,
    added: bool,
) -> rusqlite::Result<Option<Import>> {
    let Some(mut import) = get(conn, id)? else {
        return Ok(None);
    };
    let rec = &mut import.record;
    let Some(at) = rec
        .left_out
        .iter()
        .position(|s| s.index == index && s.title == title)
    else {
        return Ok(Some(import));
    };
    rec.left_out.remove(at);
    if let Some(track_id) = track_id {
        rec.placed.push(Placed { index, track_id });
        rec.songs += 1;
        if added {
            rec.added_track_ids.push(track_id);
        }
    }
    let json = serde_json::to_string(rec).expect("record serializes");
    conn.execute(
        "UPDATE playlist_imports SET record = ?2 WHERE id = ?1",
        params![id, json],
    )?;
    Ok(Some(import))
}

/// Marks it undone. The UI removes the playlist and entries through their
/// own routes first.
pub fn undo(conn: &Connection, id: i64) -> rusqlite::Result<Option<Import>> {
    conn.execute(
        "UPDATE playlist_imports SET undone_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = ?1 AND undone_at IS NULL",
        params![id],
    )?;
    get(conn, id)
}
