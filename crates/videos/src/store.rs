//! What was found for a song, so it isn't asked about again and again.

use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension};

/// A song found to have no video is asked about again after this long.
const NONE_FOR: &str = "-30 days";
/// A found video is looked for again after this long.
const FOUND_FOR: &str = "-180 days";

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "create videos",
        // `song` is the song as it was asked about (its link and names), so an
        // edit to any of them asks again.
        sql: "
        CREATE TABLE videos (
            song       TEXT PRIMARY KEY,
            video_id   TEXT,
            checked_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX videos_by_id ON videos(video_id);
    ",
    },
    Migration {
        version: 2,
        name: "video timing",
        // Where the video's sound has the song, as JSON (see `align`).
        sql: "
        CREATE TABLE video_timing (
            song     TEXT NOT NULL,
            video_id TEXT NOT NULL,
            segments TEXT NOT NULL,
            PRIMARY KEY (song, video_id)
        );
    ",
    },
];

/// `Some(None)`: known to have no video. `None`: not known.
pub fn get(c: &Connection, song: &str) -> rusqlite::Result<Option<Option<String>>> {
    c.query_row(
        "SELECT video_id FROM videos WHERE song = ?1 AND checked_at >
         datetime('now', CASE WHEN video_id IS NULL THEN ?2 ELSE ?3 END)",
        params![song, NONE_FOR, FOUND_FOR],
        |r| r.get(0),
    )
    .optional()
}

pub fn put(c: &Connection, song: &str, video_id: Option<&str>) -> rusqlite::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO videos (song, video_id) VALUES (?1, ?2)",
        params![song, video_id],
    )
    .map(|_| ())
}

/// Whether `video_id` was found for some song: only those are played.
pub fn known(c: &Connection, video_id: &str) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS (SELECT 1 FROM videos WHERE video_id = ?1)",
        [video_id],
        |r| r.get(0),
    )
}

/// The video wouldn't open: ask again next time rather than offer it.
pub fn forget(c: &Connection, video_id: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM videos WHERE video_id = ?1", [video_id])
        .map(|_| ())
}

pub fn timing(c: &Connection, song: &str, video_id: &str) -> rusqlite::Result<Option<String>> {
    c.query_row(
        "SELECT segments FROM video_timing WHERE song = ?1 AND video_id = ?2",
        params![song, video_id],
        |r| r.get(0),
    )
    .optional()
}

pub fn put_timing(
    c: &Connection,
    song: &str,
    video_id: &str,
    segments: &str,
) -> rusqlite::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO video_timing (song, video_id, segments) VALUES (?1, ?2, ?3)",
        params![song, video_id, segments],
    )
    .map(|_| ())
}
