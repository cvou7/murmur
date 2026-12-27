//! What was found for a song, so it isn't asked about again and again.

use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension};

/// A song found to have no video is asked about again after this long.
const NONE_FOR: &str = "-7 days";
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
    Migration {
        version: 3,
        name: "picked videos and visualizers",
        // What was found before is asked about again: the rules changed.
        sql: "
        ALTER TABLE videos ADD COLUMN visualizer INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE videos ADD COLUMN picked INTEGER NOT NULL DEFAULT 0;
        DELETE FROM videos;
    ",
    },
    Migration {
        version: 4,
        name: "ask again where none was found",
        sql: "DELETE FROM videos WHERE video_id IS NULL;",
    },
];

/// A song's video.
#[derive(Debug, Clone, PartialEq)]
pub struct Video {
    pub id: String,
    /// The artist's visualizer, there being no video.
    pub visualizer: bool,
    /// Chosen by the user: it stays until they say otherwise.
    pub picked: bool,
}

/// `Some(None)`: known to have no video. `None`: not known.
pub fn get(c: &Connection, song: &str) -> rusqlite::Result<Option<Option<Video>>> {
    c.query_row(
        "SELECT video_id, visualizer, picked FROM videos WHERE song = ?1 AND (picked OR checked_at >
         datetime('now', CASE WHEN video_id IS NULL THEN ?2 ELSE ?3 END))",
        params![song, NONE_FOR, FOUND_FOR],
        |r| {
            let id: Option<String> = r.get(0)?;
            let (visualizer, picked) = (r.get(1)?, r.get(2)?);
            Ok(id.map(|id| Video {
                id,
                visualizer,
                picked,
            }))
        },
    )
    .optional()
}

pub fn put(c: &Connection, song: &str, video: Option<&Video>) -> rusqlite::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO videos (song, video_id, visualizer, picked) VALUES (?1, ?2, ?3, ?4)",
        params![
            song,
            video.map(|v| &v.id),
            video.is_some_and(|v| v.visualizer),
            video.is_some_and(|v| v.picked)
        ],
    )
    .map(|_| ())
}

/// Forgets what's known of one song, a pick too.
pub fn drop_song(c: &Connection, song: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM videos WHERE song = ?1", [song])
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

/// The video wouldn't open: ask again next time rather than offer it. A
/// pick is the user's, and stays.
pub fn forget(c: &Connection, video_id: &str) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM videos WHERE video_id = ?1 AND NOT picked",
        [video_id],
    )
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
