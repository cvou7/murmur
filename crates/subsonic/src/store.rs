//! What this module keeps of its own: the hearts phone apps give, and what
//! was read from each file. Everything else (playlists, ratings, plays)
//! belongs to other modules and is changed through their own routes.

use std::collections::HashMap;

use murmur_core::Migration;
use rusqlite::{params, Connection};

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "phone apps: hearts and what files say",
    sql: "
    -- Songs, albums and artists given a heart (\"starred\") in a phone app.
    -- Murmur has no hearts of its own; they're kept so apps can show them.
    CREATE TABLE subsonic_stars (
        id         INTEGER PRIMARY KEY,
        track_id   INTEGER UNIQUE REFERENCES tracks (id) ON DELETE CASCADE,
        -- An album or artist, by the ID apps know it by.
        item       TEXT UNIQUE,
        starred_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        CHECK ((track_id IS NULL) <> (item IS NULL))
    );
    -- What apps ask about a file that the library doesn't keep (its genre,
    -- track number, bitrate). Read once, and again when the file changes.
    CREATE TABLE subsonic_files (
        track_id     INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        path         TEXT NOT NULL,
        size         INTEGER NOT NULL,
        modified_ns  INTEGER NOT NULL,
        album_artist TEXT,
        track        INTEGER,
        disc         INTEGER,
        genres       TEXT NOT NULL DEFAULT '[]',
        released     TEXT,
        bitrate      INTEGER,
        sample_rate  INTEGER,
        channels     INTEGER,
        bit_depth    INTEGER,
        track_gain   REAL,
        track_peak   REAL,
        album_gain   REAL,
        album_peak   REAL
    );
",
}];

/// What one file says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fact {
    pub path: String,
    pub size: i64,
    pub modified_ns: i64,
    pub album_artist: Option<String>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub genres: Vec<String>,
    /// `2021` or `2021-03-09`.
    pub released: Option<String>,
    /// kbit/s.
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
    pub bit_depth: Option<u8>,
    /// ReplayGain, in dB and as a peak.
    pub track_gain: Option<f64>,
    pub track_peak: Option<f64>,
    pub album_gain: Option<f64>,
    pub album_peak: Option<f64>,
}

pub fn facts(conn: &Connection) -> rusqlite::Result<HashMap<i64, Fact>> {
    let mut st = conn.prepare(
        "SELECT track_id, path, size, modified_ns, album_artist, track, disc, genres, bitrate,
                sample_rate, channels, bit_depth, track_gain, track_peak, album_gain, album_peak, released
           FROM subsonic_files",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get(0)?,
            Fact {
                path: r.get(1)?,
                size: r.get(2)?,
                modified_ns: r.get(3)?,
                album_artist: r.get(4)?,
                track: r.get(5)?,
                disc: r.get(6)?,
                genres: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default(),
                bitrate: r.get(8)?,
                sample_rate: r.get(9)?,
                channels: r.get(10)?,
                bit_depth: r.get(11)?,
                track_gain: r.get(12)?,
                track_peak: r.get(13)?,
                album_gain: r.get(14)?,
                album_peak: r.get(15)?,
                released: r.get(16)?,
            },
        ))
    })?;
    rows.collect()
}

/// Keeps what files say. Songs removed meanwhile are left out.
pub fn save_facts(conn: &mut Connection, facts: &[(i64, Fact)]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    for (id, f) in facts {
        tx.execute(
            "INSERT OR REPLACE INTO subsonic_files
                (track_id, path, size, modified_ns, album_artist, track, disc, genres, bitrate,
                 sample_rate, channels, bit_depth, track_gain, track_peak, album_gain, album_peak, released)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17
              WHERE EXISTS (SELECT 1 FROM tracks WHERE id = ?1)",
            params![
                id,
                f.path,
                f.size,
                f.modified_ns,
                f.album_artist,
                f.track,
                f.disc,
                serde_json::to_string(&f.genres).unwrap_or_else(|_| "[]".into()),
                f.bitrate,
                f.sample_rate,
                f.channels,
                f.bit_depth,
                f.track_gain,
                f.track_peak,
                f.album_gain,
                f.album_peak,
                f.released,
            ],
        )?;
    }
    tx.commit()
}

/// Something that can have a heart.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Song(i64),
    /// An album or artist.
    Other(String),
}

pub fn star(conn: &Connection, item: &Item, on: bool) -> rusqlite::Result<()> {
    let (track, other) = match item {
        Item::Song(id) => (Some(*id), None),
        Item::Other(s) => (None, Some(s.as_str())),
    };
    if on {
        conn.execute(
            "INSERT OR IGNORE INTO subsonic_stars (track_id, item) VALUES (?1, ?2)",
            params![track, other],
        )?;
    } else {
        conn.execute(
            "DELETE FROM subsonic_stars WHERE track_id IS ?1 AND item IS ?2",
            params![track, other],
        )?;
    }
    Ok(())
}

/// When each song, and each album or artist, got its heart.
#[derive(Debug, Default, Clone)]
pub struct Stars {
    pub songs: HashMap<i64, String>,
    pub others: HashMap<String, String>,
}

pub fn stars(conn: &Connection) -> rusqlite::Result<Stars> {
    let mut out = Stars::default();
    let mut st = conn.prepare("SELECT track_id, item, starred_at FROM subsonic_stars")?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let at: String = r.get(2)?;
        if let Some(id) = r.get::<_, Option<i64>>(0)? {
            out.songs.insert(id, at);
        } else if let Some(i) = r.get::<_, Option<String>>(1)? {
            out.others.insert(i, at);
        }
    }
    Ok(out)
}

fn has_table(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |r| r.get(0),
    )
}

/// When each song was last played, from the play log and imported plays
/// (read only, and only the tables that exist).
pub fn last_played(conn: &Connection) -> rusqlite::Result<HashMap<i64, String>> {
    let mut out: HashMap<i64, String> = HashMap::new();
    for (table, sql) in [
        (
            "playback_plays",
            "SELECT track_id, MAX(played_at) FROM playback_plays
              WHERE kind = 'play' AND track_id IS NOT NULL GROUP BY track_id",
        ),
        (
            "playback_imported_plays",
            "SELECT track_id, MAX(played_at) FROM playback_imported_plays
              WHERE track_id IS NOT NULL GROUP BY track_id",
        ),
        (
            "playback_imported_counts",
            "SELECT track_id, last_played FROM playback_imported_counts
              WHERE last_played IS NOT NULL",
        ),
    ] {
        if !has_table(conn, table)? {
            continue;
        }
        let mut st = conn.prepare(sql)?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let (id, at): (i64, String) = (r.get(0)?, r.get(1)?);
            let e = out.entry(id).or_default();
            if at > *e {
                *e = at;
            }
        }
    }
    Ok(out)
}

/// Every playlist's songs in order, `(entry, song)`, read in one go.
pub fn playlist_entries(conn: &Connection) -> rusqlite::Result<HashMap<i64, Vec<(i64, i64)>>> {
    let mut out: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
    if !has_table(conn, "playlist_entries")? {
        return Ok(out);
    }
    let mut st = conn.prepare(
        "SELECT playlist_id, id, track_id FROM playlist_entries ORDER BY playlist_id, position",
    )?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        out.entry(r.get(0)?)
            .or_default()
            .push((r.get(1)?, r.get(2)?));
    }
    Ok(out)
}

/// A number that grows with every change made to the database.
pub fn changes(conn: &Connection) -> i64 {
    conn.query_row("SELECT total_changes()", [], |r| r.get(0))
        .unwrap_or(-1)
}
