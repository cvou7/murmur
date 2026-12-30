//! Discovery's own tables.

use std::collections::HashSet;

use murmur_core::names::MatchKey;
use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension};

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "cached answers and artists not wanted",
        sql: "
        CREATE TABLE discovery_cache (
            key        TEXT PRIMARY KEY,
            value      TEXT NOT NULL,
            fetched_at INTEGER NOT NULL
        );
        -- Artists the user said they're not interested in, by folded name.
        CREATE TABLE discovery_dismissed (
            artist TEXT PRIMARY KEY
        );
    ",
    },
    Migration {
        version: 2,
        name: "mixes",
        sql: "
        CREATE TABLE discovery_mixes (
            id      INTEGER PRIMARY KEY,
            name    TEXT NOT NULL,
            -- How much of the mix is the user's library, 0 to 100.
            mix_in  INTEGER NOT NULL DEFAULT 0,
            made_at INTEGER
        );
        CREATE TABLE discovery_seeds (
            id        INTEGER PRIMARY KEY,
            mix_id    INTEGER NOT NULL REFERENCES discovery_mixes (id) ON DELETE CASCADE,
            kind      TEXT NOT NULL CHECK (kind IN ('artist', 'song')),
            -- The artist's name, or the song's title.
            name      TEXT NOT NULL,
            artist    TEXT,
            url       TEXT,
            site      TEXT,
            page_id   TEXT,
            cover_url TEXT,
            track_id  INTEGER
        );
        CREATE TABLE discovery_songs (
            mix_id       INTEGER NOT NULL REFERENCES discovery_mixes (id) ON DELETE CASCADE,
            -- The song's link, or `track:<id>` for a library file without one.
            key          TEXT NOT NULL,
            position     INTEGER NOT NULL,
            url          TEXT,
            track_id     INTEGER,
            title        TEXT NOT NULL,
            artist       TEXT,
            duration     REAL,
            cover_url    TEXT,
            reason       TEXT NOT NULL,
            pinned       INTEGER NOT NULL DEFAULT 0,
            -- 1: the user took it out. 2: they skipped or rated it low.
            -- Either way it isn't offered to this mix again.
            removed      INTEGER NOT NULL DEFAULT 0,
            added_at     INTEGER NOT NULL,
            PRIMARY KEY (mix_id, key)
        );
    ",
    },
    Migration {
        version: 3,
        name: "releases seen in the feed",
        sql: "
        CREATE TABLE discovery_releases (
            -- `<site>:<release id>`, or the song's link for a loose upload.
            key        TEXT PRIMARY KEY,
            first_seen INTEGER NOT NULL,
            hidden     INTEGER NOT NULL DEFAULT 0
        );
    ",
    },
    Migration {
        version: 4,
        name: "mixes Murmur makes on its own",
        sql: "
        -- Which automatic mix this is (`weekly`, `top1`...); null for the user's.
        ALTER TABLE discovery_mixes ADD COLUMN auto TEXT;
        CREATE UNIQUE INDEX discovery_mixes_auto ON discovery_mixes (auto);
    ",
    },
    Migration {
        version: 5,
        name: "the artist's page of a mix's song",
        sql: "
        ALTER TABLE discovery_songs ADD COLUMN artist_site TEXT;
        ALTER TABLE discovery_songs ADD COLUMN artist_id TEXT;
    ",
    },
    Migration {
        version: 6,
        name: "songs that aren't for the owner",
        sql: "
        CREATE TABLE discovery_not_for_me (
            url      TEXT PRIMARY KEY,
            title    TEXT NOT NULL,
            artist   TEXT,
            duration REAL
        );
    ",
    },
    Migration {
        version: 7,
        name: "forget radios that may be random songs",
        // Random answers used to be kept as radios, and can't be told apart
        // now. Everything here is asked again when it's next needed.
        sql: "
        DELETE FROM discovery_cache WHERE key LIKE 'radio:%' OR key LIKE 'rec:%';
    ",
    },
    Migration {
        version: 8,
        name: "recommended songs that stay until refreshed",
        sql: "
        CREATE TABLE discovery_recommended (
            -- `<playlist id>:<when it was made>`: an id can be used again.
            list  TEXT PRIMARY KEY,
            songs TEXT NOT NULL,
            -- How many times it has been refreshed, and the links shown before.
            round INTEGER NOT NULL,
            seen  TEXT NOT NULL
        );
    ",
    },
];

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn cached(conn: &Connection, key: &str) -> rusqlite::Result<Option<(String, i64)>> {
    conn.query_row(
        "SELECT value, fetched_at FROM discovery_cache WHERE key = ?1",
        [key],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

pub fn cache(conn: &Connection, key: &str, value: &str, at: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO discovery_cache (key, value, fetched_at) VALUES (?1, ?2, ?3)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value, fetched_at = excluded.fetched_at",
        params![key, value, at],
    )?;
    Ok(())
}

/// A playlist's recommended songs as they were last gathered.
pub fn recommended(
    conn: &Connection,
    list: &str,
) -> rusqlite::Result<Option<(String, i64, String)>> {
    conn.query_row(
        "SELECT songs, round, seen FROM discovery_recommended WHERE list = ?1",
        [list],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()
}

pub fn keep_recommended(
    conn: &Connection,
    list: &str,
    songs: &str,
    round: i64,
    seen: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO discovery_recommended (list, songs, round, seen) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (list) DO UPDATE
         SET songs = excluded.songs, round = excluded.round, seen = excluded.seen",
        params![list, songs, round, seen],
    )?;
    Ok(())
}

pub fn forget(conn: &Connection, key: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM discovery_cache WHERE key = ?1", [key])?;
    Ok(())
}

pub fn dismiss(conn: &Connection, artist: &str, dismissed: bool) -> rusqlite::Result<()> {
    let sql = if dismissed {
        "INSERT OR IGNORE INTO discovery_dismissed (artist) VALUES (?1)"
    } else {
        "DELETE FROM discovery_dismissed WHERE artist = ?1"
    };
    conn.execute(sql, [artist])?;
    Ok(())
}

pub fn dismissed(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    conn.prepare("SELECT artist FROM discovery_dismissed")?
        .query_map([], |r| r.get(0))?
        .collect()
}

/// "Not for me" on a suggested song, or taking that back.
pub fn not_for_me(
    conn: &Connection,
    url: &str,
    title: &str,
    artist: Option<&str>,
    duration: Option<f64>,
    on: bool,
) -> rusqlite::Result<()> {
    if on {
        conn.execute(
            "INSERT OR REPLACE INTO discovery_not_for_me (url, title, artist, duration)
             VALUES (?1, ?2, ?3, ?4)",
            params![url, title, artist, duration],
        )?;
    } else {
        conn.execute("DELETE FROM discovery_not_for_me WHERE url = ?1", [url])?;
    }
    Ok(())
}

/// The songs not to suggest again: each one's link and names.
pub fn unwanted(conn: &Connection) -> rusqlite::Result<Vec<(String, MatchKey)>> {
    conn.prepare("SELECT url, title, artist, duration FROM discovery_not_for_me")?
        .query_map([], |r| {
            let title: String = r.get(1)?;
            let artist: Option<String> = r.get(2)?;
            Ok((
                r.get(0)?,
                MatchKey::new(&title, artist.as_deref(), r.get(3)?),
            ))
        })?
        .collect()
}
