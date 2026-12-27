//! Imports done, so one can be undone exactly: which ratings and playlists
//! the UI saved through their modules, and the dates added changed here.

use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "musicbee imports",
    sql: "
    CREATE TABLE musicbee_imports (
        id          INTEGER PRIMARY KEY,
        imported_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        -- JSON: what was saved, see Record.
        record      TEXT NOT NULL,
        undone_at   TEXT
    );
    ",
}];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RatedSong {
    pub track_id: i64,
    pub rating: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DateChange {
    pub track_id: i64,
    pub date_added: String,
    /// Murmur's date before the import (filled in here).
    #[serde(default)]
    pub before: Option<String>,
}

/// What one import saved.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Record {
    /// Ratings the UI set (only songs that had none).
    #[serde(default)]
    pub ratings: Vec<RatedSong>,
    /// Playlists the UI made.
    #[serde(default)]
    pub playlist_ids: Vec<i64>,
    /// Playlist folders the UI made.
    #[serde(default)]
    pub folder_ids: Vec<i64>,
    /// Whether play counts were brought in (source `musicbee` in playback).
    #[serde(default)]
    pub counts: bool,
    #[serde(default)]
    pub dates: Vec<DateChange>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Import {
    pub id: i64,
    pub imported_at: String,
    pub undone_at: Option<String>,
    pub record: Record,
}

/// Changes the dates added (to MusicBee's, only when earlier) and saves the
/// import. Returns it.
pub fn save(conn: &mut Connection, mut rec: Record) -> rusqlite::Result<Import> {
    let tx = conn.transaction()?;
    let mut applied = Vec::new();
    for mut d in rec.dates {
        let before: Option<String> = tx
            .query_row(
                "SELECT added_at FROM tracks WHERE id = ?1",
                [d.track_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(before) = before else { continue };
        if d.date_added.as_str() >= before.as_str() {
            continue;
        }
        tx.execute(
            "UPDATE tracks SET added_at = ?2 WHERE id = ?1",
            params![d.track_id, d.date_added],
        )?;
        d.before = Some(before);
        applied.push(d);
    }
    rec.dates = applied;
    let json = serde_json::to_string(&rec).expect("record serializes");
    tx.execute("INSERT INTO musicbee_imports (record) VALUES (?1)", [json])?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(get(conn, id)?.expect("just saved"))
}

pub fn get(conn: &Connection, id: i64) -> rusqlite::Result<Option<Import>> {
    conn.query_row(
        "SELECT id, imported_at, undone_at, record FROM musicbee_imports WHERE id = ?1",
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

/// The newest import that isn't undone.
pub fn last(conn: &Connection) -> rusqlite::Result<Option<Import>> {
    conn.query_row(
        "SELECT id, imported_at, undone_at, record FROM musicbee_imports
         WHERE undone_at IS NULL ORDER BY id DESC LIMIT 1",
        [],
        row,
    )
    .optional()
}

/// Puts the dates back (unless changed since) and marks the import undone.
/// The UI undoes the ratings, playlists and counts through their modules.
pub fn undo(conn: &mut Connection, id: i64) -> rusqlite::Result<Option<Import>> {
    let Some(imp) = get(conn, id)? else {
        return Ok(None);
    };
    if imp.undone_at.is_some() {
        return Ok(Some(imp));
    }
    let tx = conn.transaction()?;
    for d in &imp.record.dates {
        if let Some(before) = &d.before {
            tx.execute(
                "UPDATE tracks SET added_at = ?2 WHERE id = ?1 AND added_at = ?3",
                params![d.track_id, before, d.date_added],
            )?;
        }
    }
    tx.execute(
        "UPDATE musicbee_imports SET undone_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
        [id],
    )?;
    tx.commit()?;
    get(conn, id)
}
