//! The module's tables: fingerprints, pairs the user said aren't the same,
//! and what YouTube Music said about saved music videos.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::UNIX_EPOCH;

use murmur_core::{tracks, Migration};
use rusqlite::{params, Connection, OptionalExtension};

use crate::matching::Song;
use crate::video::{Checked, Suggestion};

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "fingerprints, dismissed pairs, checked videos",
    sql: "
    CREATE TABLE duplicate_prints (
        track_id    INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        -- The file it was made from: a changed file is listened to again.
        size        INTEGER NOT NULL,
        modified_ns INTEGER NOT NULL,
        -- Names the fingerprint by its content; empty when there's none.
        hash        TEXT NOT NULL,
        print       BLOB NOT NULL
    );
    -- Fingerprints that are the same recording, by their hashes, so it holds
    -- whatever happens to the songs.
    CREATE TABLE duplicate_sounds (
        a TEXT NOT NULL,
        b TEXT NOT NULL,
        PRIMARY KEY (a, b)
    );
    -- Pairs the user said are not the same song.
    CREATE TABLE duplicate_dismissed (
        a INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
        b INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
        PRIMARY KEY (a, b)
    );
    -- What YouTube Music said about a saved YouTube link.
    CREATE TABLE duplicate_videos (
        track_id   INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        video_id   TEXT NOT NULL,
        is_video   INTEGER NOT NULL,
        -- JSON: the song it's a video of; empty when none was found.
        song       TEXT,
        -- 1 when the user keeps the video.
        kept       INTEGER NOT NULL DEFAULT 0,
        checked_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
",
}];

/// A file's size and modified time, to notice when it changes.
pub fn stamp(path: &Path) -> Option<(i64, i64)> {
    let m = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let ns = m
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i64);
    Some((m.len() as i64, ns))
}

/// Every song that can have a copy, with its fingerprint's hash.
pub fn songs(conn: &Connection) -> rusqlite::Result<Vec<Song>> {
    let mut st = conn.prepare(
        "SELECT t.id, t.title, t.artist, t.album, t.duration, t.source_url, t.file_path,
                NULLIF(p.hash, '')
           FROM tracks t LEFT JOIN duplicate_prints p ON p.track_id = t.id
          WHERE t.hidden = 0 AND t.source <> ?1 ORDER BY t.id",
    )?;
    let rows = st.query_map([tracks::UNAVAILABLE], |r| {
        Ok(Song {
            id: r.get(0)?,
            title: r.get(1)?,
            artist: r.get(2)?,
            album: r.get(3)?,
            duration: r.get(4)?,
            url: r.get(5)?,
            file_path: r.get(6)?,
            print: r.get(7)?,
        })
    })?;
    rows.collect()
}

pub fn dismissed(conn: &Connection) -> rusqlite::Result<HashSet<(i64, i64)>> {
    let mut st = conn.prepare("SELECT a, b FROM duplicate_dismissed")?;
    // A merge can leave a pair the other way round.
    let rows = st.query_map([], |r| {
        let (a, b): (i64, i64) = (r.get(0)?, r.get(1)?);
        Ok((a.min(b), a.max(b)))
    })?;
    rows.collect()
}

/// Notes (or forgets) that no two of these songs are the same.
pub fn dismiss(conn: &Connection, pairs: &[(i64, i64)], on: bool) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    for &(x, y) in pairs {
        let (a, b) = (x.min(y), x.max(y));
        if on {
            tx.execute(
                "INSERT OR IGNORE INTO duplicate_dismissed (a, b)
                 SELECT ?1, ?2 WHERE (SELECT COUNT(*) FROM tracks WHERE id IN (?1, ?2)) = 2",
                params![a, b],
            )?;
        } else {
            tx.execute(
                "DELETE FROM duplicate_dismissed WHERE (a = ?1 AND b = ?2) OR (a = ?2 AND b = ?1)",
                params![a, b],
            )?;
        }
    }
    tx.commit()
}

/// (id, path, the stamp its fingerprint was made from).
type FileRow = (i64, String, Option<(i64, i64)>);

/// Every song with a file.
pub fn files(conn: &Connection) -> rusqlite::Result<Vec<FileRow>> {
    let mut st = conn.prepare(
        "SELECT t.id, t.file_path, p.size, p.modified_ns
           FROM tracks t LEFT JOIN duplicate_prints p ON p.track_id = t.id
          WHERE t.hidden = 0 AND t.file_path IS NOT NULL ORDER BY t.id",
    )?;
    let rows = st.query_map([], |r| {
        let (size, ns): (Option<i64>, Option<i64>) = (r.get(2)?, r.get(3)?);
        Ok((r.get(0)?, r.get(1)?, size.zip(ns)))
    })?;
    rows.collect()
}

pub fn save_print(
    conn: &Connection,
    id: i64,
    stamp: (i64, i64),
    print: &[u32],
) -> rusqlite::Result<()> {
    let bytes = crate::sound::to_bytes(print);
    let hash = if bytes.is_empty() {
        String::new()
    } else {
        format!("{:x}", md5::compute(&bytes))
    };
    conn.execute(
        "INSERT INTO duplicate_prints (track_id, size, modified_ns, hash, print)
         SELECT ?1, ?2, ?3, ?4, ?5 WHERE EXISTS (SELECT 1 FROM tracks WHERE id = ?1)
         ON CONFLICT (track_id) DO UPDATE SET size = ?2, modified_ns = ?3, hash = ?4, print = ?5",
        params![id, stamp.0, stamp.1, hash, bytes],
    )?;
    Ok(())
}

/// A song's fingerprint, if it was made from the file as it is now.
pub fn print_of(
    conn: &Connection,
    id: i64,
    stamp: (i64, i64),
) -> rusqlite::Result<Option<Vec<u32>>> {
    conn.query_row(
        "SELECT print FROM duplicate_prints
          WHERE track_id = ?1 AND size = ?2 AND modified_ns = ?3 AND hash <> ''",
        params![id, stamp.0, stamp.1],
        |r| r.get::<_, Vec<u8>>(0),
    )
    .optional()
    .map(|b| b.map(|b| crate::sound::from_bytes(&b)))
}

/// One fingerprint and the length of its song.
pub struct Print {
    pub hash: String,
    pub duration: f64,
    pub print: Vec<u32>,
}

/// Every fingerprint, shortest song first, for finding the same recording.
pub fn prints(conn: &Connection) -> rusqlite::Result<Vec<Print>> {
    let mut st = conn.prepare(
        "SELECT p.hash, t.duration, p.print FROM duplicate_prints p
           JOIN tracks t ON t.id = p.track_id
          WHERE p.hash <> '' AND t.duration > 0 AND t.hidden = 0
          GROUP BY p.hash ORDER BY t.duration",
    )?;
    let rows = st.query_map([], |r| {
        Ok(Print {
            hash: r.get(0)?,
            duration: r.get(1)?,
            print: crate::sound::from_bytes(&r.get::<_, Vec<u8>>(2)?),
        })
    })?;
    rows.collect()
}

pub fn save_sounds(conn: &Connection, pairs: &[(String, String)]) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM duplicate_sounds", [])?;
    for (a, b) in pairs {
        tx.execute(
            "INSERT OR IGNORE INTO duplicate_sounds (a, b) VALUES (?1, ?2)",
            params![a, b],
        )?;
    }
    tx.commit()
}

/// The same recordings as pairs of songs.
pub fn sounds(conn: &Connection, songs: &[Song]) -> rusqlite::Result<Vec<(i64, i64)>> {
    let mut by: HashMap<&str, Vec<i64>> = HashMap::new();
    for s in songs {
        if let Some(h) = &s.print {
            by.entry(h).or_default().push(s.id);
        }
    }
    let mut out = Vec::new();
    // The very same fingerprint: copies of one file.
    for ids in by.values() {
        for (n, &a) in ids.iter().enumerate() {
            out.extend(ids[n + 1..].iter().map(|&b| (a, b)));
        }
    }
    let mut st = conn.prepare("SELECT a, b FROM duplicate_sounds")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (a, b) = row?;
        if let (Some(x), Some(y)) = (by.get(a.as_str()), by.get(b.as_str())) {
            for &i in x {
                out.extend(y.iter().map(|&j| (i, j)));
            }
        }
    }
    Ok(out)
}

/// Streaming songs from YouTube whose link hasn't been checked: (id, video ID).
pub fn unchecked_videos(conn: &Connection) -> rusqlite::Result<Vec<(i64, String)>> {
    let mut st = conn.prepare(
        "SELECT t.id, t.source_id FROM tracks t
           LEFT JOIN duplicate_videos v ON v.track_id = t.id AND v.video_id = t.source_id
          WHERE t.source = 'youtube' AND t.source_id IS NOT NULL AND t.file_path IS NULL
            AND t.hidden = 0 AND v.track_id IS NULL ORDER BY t.id DESC",
    )?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

pub fn save_video(conn: &Connection, id: i64, video_id: &str, c: &Checked) -> rusqlite::Result<()> {
    let song = c.song.as_ref().and_then(|s| serde_json::to_string(s).ok());
    conn.execute(
        "INSERT INTO duplicate_videos (track_id, video_id, is_video, song)
         SELECT ?1, ?2, ?3, ?4 WHERE EXISTS (SELECT 1 FROM tracks WHERE id = ?1)
         ON CONFLICT (track_id) DO UPDATE SET video_id = ?2, is_video = ?3, song = ?4, kept = 0,
             checked_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
        params![id, video_id, c.is_video, song],
    )?;
    Ok(())
}

pub fn keep_video(conn: &Connection, id: i64, keep: bool) -> rusqlite::Result<bool> {
    Ok(conn.execute(
        "UPDATE duplicate_videos SET kept = ?2 WHERE track_id = ?1",
        params![id, keep],
    )? > 0)
}

/// Saved music videos whose song was found, still saved by the video.
pub fn suggestions(conn: &Connection) -> rusqlite::Result<Vec<(i64, Suggestion)>> {
    let mut st = conn.prepare(
        "SELECT t.id, v.song FROM duplicate_videos v
           JOIN tracks t ON t.id = v.track_id AND t.source = 'youtube' AND t.source_id = v.video_id
          WHERE v.is_video = 1 AND v.kept = 0 AND v.song IS NOT NULL
            AND t.file_path IS NULL AND t.hidden = 0
          ORDER BY t.title COLLATE NOCASE, t.id",
    )?;
    let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (id, json) = row?;
        if let Ok(s) = serde_json::from_str(&json) {
            out.push((id, s));
        }
    }
    Ok(out)
}

/// Songs whose saved link is a music video, for picking which copy to keep.
pub fn video_songs(conn: &Connection) -> rusqlite::Result<HashSet<i64>> {
    let mut st = conn.prepare(
        "SELECT v.track_id FROM duplicate_videos v
           JOIN tracks t ON t.id = v.track_id AND t.source_id = v.video_id
          WHERE v.is_video = 1",
    )?;
    let rows = st.query_map([], |r| r.get(0))?;
    rows.collect()
}
