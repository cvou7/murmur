//! Possible matches the user said aren't the same song.

use std::collections::HashSet;

use murmur_core::Migration;
use rusqlite::{params, Connection};

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "possible matches the owner rejected",
        sql: "
        CREATE TABLE match_rejections (
            source   TEXT NOT NULL,
            item_key TEXT NOT NULL,
            track_id INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
            PRIMARY KEY (source, item_key, track_id)
        );
    ",
    },
    Migration {
        version: 2,
        name: "album pages kept for reopening",
        sql: "
        CREATE TABLE search_saved_pages (
            key      TEXT PRIMARY KEY,
            body     TEXT NOT NULL,
            saved_at INTEGER NOT NULL
        );
    ",
    },
    Migration {
        version: 3,
        name: "how many songs each opened release has",
        sql: "
        CREATE TABLE search_release_counts (
            key    TEXT PRIMARY KEY,
            tracks INTEGER NOT NULL
        );
    ",
    },
];

/// A result is remembered by its ID, or by its link when it has none.
pub fn item_key(source_id: &str, url: &str) -> String {
    if source_id.is_empty() {
        url.to_string()
    } else {
        source_id.to_string()
    }
}

pub fn reject(
    conn: &Connection,
    source: &str,
    item_key: &str,
    track_id: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO match_rejections (source, item_key, track_id) VALUES (?1, ?2, ?3)",
        params![source, item_key, track_id],
    )?;
    Ok(())
}

/// Every rejected pair, as (source, item key, track id).
pub fn rejected(conn: &Connection) -> rusqlite::Result<HashSet<(String, String, i64)>> {
    let mut stmt = conn.prepare("SELECT source, item_key, track_id FROM match_rejections")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    rows.collect()
}
