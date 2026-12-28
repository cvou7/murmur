//! The browsers the user connected.

use murmur_core::db::Migration;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "create extension browsers",
    sql: "
    CREATE TABLE extension_browsers (
        id           INTEGER PRIMARY KEY,
        name         TEXT NOT NULL,
        origin       TEXT NOT NULL,
        key          TEXT NOT NULL UNIQUE,
        connected_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
",
}];

/// A connected browser, as Settings lists it. Its key is never shown.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Browser {
    pub id: i64,
    pub name: String,
    pub connected_at: String,
}

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Browser>> {
    conn.prepare("SELECT id, name, connected_at FROM extension_browsers ORDER BY id")?
        .query_map([], |r| {
            Ok(Browser {
                id: r.get(0)?,
                name: r.get(1)?,
                connected_at: r.get(2)?,
            })
        })?
        .collect()
}

/// Remembers a browser. Chrome and Edge give the same unpacked extension the
/// same origin, so an origin can be listed more than once.
pub fn add(conn: &Connection, name: &str, origin: &str, key: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO extension_browsers (name, origin, key) VALUES (?1, ?2, ?3)",
        params![name, origin, key],
    )?;
    Ok(())
}

/// The origin a key was given to.
pub fn origin_of(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT origin FROM extension_browsers WHERE key = ?1",
        [key],
        |r| r.get(0),
    )
    .optional()
}

pub fn remove(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM extension_browsers WHERE id = ?1", [id])? > 0)
}
