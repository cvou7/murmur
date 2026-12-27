//! The `tag_edits` table: what each save changed, and how to take it back.

use std::path::PathBuf;

use murmur_core::files::EditedSong;
use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "tag edits",
    sql: "
    CREATE TABLE tag_edits (
        id          INTEGER PRIMARY KEY,
        track_id    INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
        -- Songs saved together are undone together.
        batch       TEXT NOT NULL,
        -- JSON: the song's details in the app before and after.
        before      TEXT NOT NULL,
        after       TEXT NOT NULL,
        -- The copy of the file from before, and the file's size and modified
        -- time before and as the edit left it. Empty when only the app's
        -- details changed (the file already said it).
        backup      TEXT,
        was_size    INTEGER,
        was_ns      INTEGER,
        size        INTEGER,
        modified_ns INTEGER,
        edited_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    CREATE INDEX tag_edits_track ON tag_edits (track_id);
    CREATE INDEX tag_edits_batch ON tag_edits (batch);
",
}];

/// A song's details in the app, as far as a tag edit changes them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// The release date kept for the song.
    pub released: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    pub id: i64,
    pub track_id: i64,
    pub batch: String,
    pub before: Shown,
    pub after: Shown,
    pub file: Option<EditedSong>,
    pub edited_at: String,
}

const COLS: &str =
    "id, track_id, batch, before, after, backup, was_size, was_ns, size, modified_ns, edited_at";

fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Edit> {
    let json = |s: String| serde_json::from_str::<Shown>(&s).unwrap_or_default();
    let file = match r.get::<_, Option<String>>(5)? {
        Some(backup) => Some(EditedSong {
            backup: PathBuf::from(backup),
            was: (r.get(6)?, r.get(7)?),
            size: r.get(8)?,
            modified_ns: r.get(9)?,
        }),
        None => None,
    };
    Ok(Edit {
        id: r.get(0)?,
        track_id: r.get(1)?,
        batch: r.get(2)?,
        before: json(r.get(3)?),
        after: json(r.get(4)?),
        file,
        edited_at: r.get(10)?,
    })
}

pub fn add(
    conn: &Connection,
    track_id: i64,
    batch: &str,
    before: &Shown,
    after: &Shown,
    file: Option<&EditedSong>,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO tag_edits (track_id, batch, before, after, backup, was_size, was_ns, size, modified_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            track_id,
            batch,
            serde_json::to_string(before).expect("json"),
            serde_json::to_string(after).expect("json"),
            file.map(|f| f.backup.display().to_string()),
            file.map(|f| f.was.0),
            file.map(|f| f.was.1),
            file.map(|f| f.size),
            file.map(|f| f.modified_ns),
        ],
    )?;
    Ok(())
}

/// The song's latest edit that wasn't undone.
pub fn latest(conn: &Connection, track_id: i64) -> rusqlite::Result<Option<Edit>> {
    conn.query_row(
        &format!("SELECT {COLS} FROM tag_edits WHERE track_id = ?1 ORDER BY id DESC LIMIT 1"),
        [track_id],
        from_row,
    )
    .optional()
}

pub fn in_batch(conn: &Connection, batch: &str) -> rusqlite::Result<Vec<Edit>> {
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM tag_edits WHERE batch = ?1 ORDER BY id"
    ))?;
    let rows = st.query_map([batch], from_row)?;
    rows.collect()
}

/// An edit that was undone is forgotten.
pub fn forget(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM tag_edits WHERE id = ?1", [id])?;
    Ok(())
}

pub fn count(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM tag_edits", [], |r| r.get(0))
}
