//! What was found for each song, so it isn't asked for every time it plays,
//! and the producers the user added.

use murmur_core::db::Migration;
use murmur_core::names::compact;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

pub const MIGRATIONS: &[Migration] = &[
    Migration {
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
    },
    Migration {
        version: 2,
        name: "producers of library songs",
        sql: "
    -- Added by the user.
    CREATE TABLE song_producers_by_hand (
        id       INTEGER PRIMARY KEY,
        track_id INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
        key      TEXT NOT NULL,
        name     TEXT NOT NULL,
        mbid     TEXT,
        added_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        UNIQUE (track_id, key)
    );
    -- The producers a song's own details name, and what they were read from.
    CREATE TABLE song_credits_at_hand (
        track_id    INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        seen        TEXT NOT NULL,
        modified_ns INTEGER NOT NULL,
        found       TEXT NOT NULL
    );
    -- Everything known put together. Auto playlists read this one too.
    CREATE TABLE song_producers (
        track_id INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
        key      TEXT NOT NULL,
        name     TEXT NOT NULL,
        mbid     TEXT,
        PRIMARY KEY (track_id, key)
    );
    CREATE INDEX song_producers_key ON song_producers (key);
",
    },
];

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

/// The last answer under a key, and what it was asked with.
pub fn latest(conn: &Connection, key: &str) -> rusqlite::Result<Option<(String, String)>> {
    conn.query_row(
        "SELECT answer, asked FROM song_credits WHERE key = ?1",
        [key],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// A producer the user added to a song.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hand {
    pub id: i64,
    pub track_id: i64,
    #[serde(skip)]
    pub key: String,
    pub name: String,
    pub mbid: Option<String>,
}

fn hand(r: &Row<'_>) -> rusqlite::Result<Hand> {
    Ok(Hand {
        id: r.get(0)?,
        track_id: r.get(1)?,
        key: r.get(2)?,
        name: r.get(3)?,
        mbid: r.get(4)?,
    })
}

pub fn by_hand(conn: &Connection, track_id: i64) -> rusqlite::Result<Vec<Hand>> {
    conn.prepare_cached(
        "SELECT id, track_id, key, name, mbid FROM song_producers_by_hand
         WHERE track_id = ?1 ORDER BY id",
    )?
    .query_map([track_id], hand)?
    .collect()
}

/// `None` when the user had added them already.
pub fn add_by_hand(
    conn: &Connection,
    track_id: i64,
    name: &str,
    mbid: Option<&str>,
) -> rusqlite::Result<Option<Hand>> {
    conn.query_row(
        "INSERT INTO song_producers_by_hand (track_id, key, name, mbid) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (track_id, key) DO NOTHING
         RETURNING id, track_id, key, name, mbid",
        params![track_id, compact(name), name, mbid],
        hand,
    )
    .optional()
}

/// Returns the song it was on.
pub fn remove_by_hand(conn: &Connection, id: i64) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "DELETE FROM song_producers_by_hand WHERE id = ?1 RETURNING track_id",
        [id],
        |r| r.get(0),
    )
    .optional()
}
