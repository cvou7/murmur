//! What was found for each song, so it isn't asked for every time it plays.

use murmur_core::db::Migration;
use rusqlite::{params, Connection, OptionalExtension};

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "create song credits",
    sql: "
    CREATE TABLE song_credits (
        key        TEXT PRIMARY KEY,
        -- The names and link it was found with: a change looks again.
        asked      TEXT NOT NULL,
        answer     TEXT NOT NULL,
        checked_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
",
}];

/// The stored answer and its age in days.
pub fn get(conn: &Connection, key: &str, asked: &str) -> rusqlite::Result<Option<(String, f64)>> {
    conn.query_row(
        "SELECT answer, julianday('now') - julianday(checked_at) FROM song_credits
         WHERE key = ?1 AND asked = ?2",
        [key, asked],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

pub fn put(conn: &Connection, key: &str, asked: &str, answer: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO song_credits (key, asked, answer) VALUES (?1, ?2, ?3)
         ON CONFLICT (key) DO UPDATE SET asked = excluded.asked, answer = excluded.answer,
             checked_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
        params![key, asked, answer],
    )?;
    Ok(())
}
