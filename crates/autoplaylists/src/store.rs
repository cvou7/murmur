//! Saved auto playlists: a name and its rules, kept as JSON.

use murmur_core::db::Migration;
use murmur_core::pictures::{picture_type, MAX_PICTURE};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::rules::{self, Error, Spec};

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "create auto playlists",
        sql: "
    CREATE TABLE auto_playlists (
        id         INTEGER PRIMARY KEY,
        name       TEXT NOT NULL,
        -- The rules, sort and limit as JSON (rules::Spec).
        spec       TEXT NOT NULL,
        created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
",
    },
    Migration {
        version: 2,
        name: "auto playlist pictures",
        sql: "
    CREATE TABLE auto_playlist_images (
        auto_id INTEGER PRIMARY KEY REFERENCES auto_playlists(id) ON DELETE CASCADE,
        mime    TEXT NOT NULL,
        data    BLOB NOT NULL,
        version INTEGER NOT NULL
    );
",
    },
];

/// Longest name kept, as for playlists.
pub const MAX_NAME: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Saved {
    pub id: i64,
    pub name: String,
    #[serde(flatten)]
    pub spec: Spec,
    /// A picture the user chose, as a number that changes whenever it does
    /// (for its address); none means the cover is built from the songs.
    pub picture: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

type Result<T> = std::result::Result<T, Error>;

pub fn clean_name(name: &str) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(Error::Invalid("an auto playlist needs a name".into()));
    }
    Ok(name.chars().take(MAX_NAME).collect())
}

type Row = (i64, String, String, String, String, Option<i64>);

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
    ))
}

fn saved((id, name, spec, created_at, updated_at, picture): Row) -> Result<Saved> {
    let spec: Spec = serde_json::from_str(&spec)
        .map_err(|e| Error::Db(format!("auto playlist {id} has unreadable rules: {e}")))?;
    Ok(Saved {
        id,
        name,
        spec,
        picture,
        created_at,
        updated_at,
    })
}

const SELECT: &str = "SELECT a.id, a.name, a.spec, a.created_at, a.updated_at, i.version
    FROM auto_playlists a LEFT JOIN auto_playlist_images i ON i.auto_id = a.id";

pub fn list(conn: &Connection) -> Result<Vec<Saved>> {
    let mut st = conn.prepare(&format!("{SELECT} ORDER BY lower(a.name), a.id"))?;
    let rows = st
        .query_map([], row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(saved).collect()
}

pub fn get(conn: &Connection, id: i64) -> Result<Saved> {
    let r = conn
        .query_row(&format!("{SELECT} WHERE a.id = ?1"), [id], row)
        .optional()?;
    saved(r.ok_or_else(|| Error::NotFound(format!("no auto playlist {id}")))?)
}

/// Sets the list's own picture, replacing any it had. `stamp` (the time)
/// makes a version no earlier picture had, even one since removed, so a web
/// view never shows an old picture it kept.
pub fn set_picture(conn: &Connection, id: i64, bytes: &[u8], stamp: i64) -> Result<Saved> {
    get(conn, id)?;
    if bytes.is_empty() || bytes.len() > MAX_PICTURE {
        return Err(Error::Invalid(format!(
            "a picture must be between 1 byte and {} MB",
            MAX_PICTURE / 1024 / 1024
        )));
    }
    let mime = picture_type(bytes)
        .ok_or_else(|| Error::Invalid("that isn't a PNG, JPEG, WebP or GIF picture".into()))?;
    conn.execute(
        "INSERT INTO auto_playlist_images (auto_id, mime, data, version) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (auto_id) DO UPDATE SET mime = ?2, data = ?3, version = max(?4, version + 1)",
        params![id, mime, bytes, stamp],
    )?;
    get(conn, id)
}

/// The list's own picture and its type, if it has one.
pub fn picture(conn: &Connection, id: i64) -> Result<Option<(String, Vec<u8>)>> {
    get(conn, id)?;
    Ok(conn
        .query_row(
            "SELECT mime, data FROM auto_playlist_images WHERE auto_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// Goes back to the cover built from the songs.
pub fn clear_picture(conn: &Connection, id: i64) -> Result<Saved> {
    get(conn, id)?;
    conn.execute("DELETE FROM auto_playlist_images WHERE auto_id = ?1", [id])?;
    get(conn, id)
}

pub fn create(conn: &Connection, name: &str, spec: &Spec) -> Result<Saved> {
    let name = clean_name(name)?;
    rules::check(spec)?;
    let json = serde_json::to_string(spec).map_err(|e| Error::Db(e.to_string()))?;
    conn.execute(
        "INSERT INTO auto_playlists (name, spec) VALUES (?1, ?2)",
        params![name, json],
    )?;
    get(conn, conn.last_insert_rowid())
}

pub fn update(conn: &Connection, id: i64, name: &str, spec: &Spec) -> Result<Saved> {
    get(conn, id)?;
    let name = clean_name(name)?;
    rules::check(spec)?;
    let json = serde_json::to_string(spec).map_err(|e| Error::Db(e.to_string()))?;
    conn.execute(
        "UPDATE auto_playlists SET name = ?2, spec = ?3,
                updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
        params![id, name, json],
    )?;
    get(conn, id)
}

pub fn delete(conn: &Connection, id: i64) -> Result<()> {
    get(conn, id)?;
    conn.execute("DELETE FROM auto_playlists WHERE id = ?1", [id])?;
    Ok(())
}
