//! The lyrics cache: what was found for each song, or that nothing was.
//!
//! A song is keyed by its library entry (`t:<id>`) or, for a stream not in
//! the library, by its cleaned link (`u:<url>`).

use murmur_core::db::Migration;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::lrc::{Line, Lyrics};
use crate::netease::Possible;

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "create lyrics",
        sql: "
        CREATE TABLE lyrics (
            key          TEXT PRIMARY KEY,
            track_id     INTEGER,
            url          TEXT,
            title        TEXT NOT NULL,
            artist       TEXT,
            duration     REAL,
            found        INTEGER NOT NULL,
            synced       TEXT,
            plain        TEXT,
            instrumental INTEGER NOT NULL DEFAULT 0,
            source       TEXT,
            note         TEXT,
            -- Which sources were asked, comma-separated: file, online, ytm_search.
            tried        TEXT NOT NULL DEFAULT '',
            checked_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
        );
        CREATE INDEX lyrics_track ON lyrics (track_id);
    ",
    },
    Migration {
        version: 2,
        name: "possible matches",
        // NetEase results close to the song but not surely it, as JSON: shown to
        // the user to confirm, never used on their own.
        sql: "ALTER TABLE lyrics ADD COLUMN possible TEXT;",
    },
    Migration {
        version: 3,
        name: "other versions",
        // The other sites' versions of the song's lyrics, as JSON, to switch to.
        sql: "ALTER TABLE lyrics ADD COLUMN others TEXT;",
    },
    Migration {
        version: 4,
        name: "the owner's own lyrics",
        sql: crate::own::CREATE,
    },
    Migration {
        version: 5,
        name: "own lyrics written or edited",
        sql: crate::own::ADD_EDITED,
    },
    Migration {
        version: 6,
        name: "machine-translated lines",
        // Kept by the line's own words, so a chorus or a replay costs nothing.
        sql: "CREATE TABLE machine_lines (
            lang     TEXT NOT NULL,
            original TEXT NOT NULL,
            english  TEXT NOT NULL,
            PRIMARY KEY (lang, original)
        );",
    },
    Migration {
        version: 7,
        name: "lyrics timed automatically",
        sql: crate::own::ADD_AUTO,
    },
    Migration {
        version: 8,
        name: "finding new lyrics for many songs",
        sql: crate::bulk::CREATE,
    },
    Migration {
        version: 9,
        name: "file lyrics the user stopped using",
        sql: crate::bulk::CREATE_FILES_OFF,
    },
];

/// Where lyrics came from, as the UI names it.
pub const SOURCES: &[&str] = &["file", "lrc_file", "youtube_music", "lrclib", "netease"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Found {
    #[serde(flatten)]
    pub lyrics: Lyrics,
    /// `file`, `lrc_file`, `youtube_music`, `lrclib` or `netease`.
    pub source: String,
    /// The source's own credit line ("Source: LyricFind").
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub key: String,
    pub track_id: Option<i64>,
    pub url: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    pub found: Option<Found>,
    pub tried: Vec<String>,
    /// Close results to offer the user. `None` when saving: keep what's there.
    pub possible: Option<Vec<Possible>>,
    /// The other sites' versions, to switch to. `None` when saving: keep what's there.
    pub others: Option<Vec<Found>>,
    /// Days since it was last looked up.
    pub age_days: f64,
}

impl Entry {
    pub fn tried(&self, what: &str) -> bool {
        self.tried.iter().any(|t| t == what)
    }
}

const COLUMNS: &str = "key, track_id, url, title, artist, duration, found, synced, plain, instrumental, source, note, tried,
    julianday('now') - julianday(checked_at), possible, others";

fn from_row(r: &Row<'_>) -> rusqlite::Result<Entry> {
    let found: bool = r.get(6)?;
    let synced: Option<String> = r.get(7)?;
    let plain: Option<String> = r.get(8)?;
    let tried: String = r.get(12)?;
    Ok(Entry {
        key: r.get(0)?,
        track_id: r.get(1)?,
        url: r.get(2)?,
        title: r.get(3)?,
        artist: r.get(4)?,
        duration: r.get(5)?,
        found: found.then(|| Found {
            lyrics: Lyrics {
                synced: synced.and_then(|s| serde_json::from_str::<Vec<Line>>(&s).ok()),
                plain: plain.unwrap_or_default(),
                instrumental: r.get::<_, bool>(9).unwrap_or(false),
            },
            source: r
                .get::<_, Option<String>>(10)
                .ok()
                .flatten()
                .unwrap_or_default(),
            note: r.get(11).ok().flatten(),
        }),
        tried: tried
            .split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
        age_days: r.get::<_, Option<f64>>(13)?.unwrap_or(0.0),
        possible: r
            .get::<_, Option<String>>(14)?
            .and_then(|s| serde_json::from_str(&s).ok()),
        others: r
            .get::<_, Option<String>>(15)?
            .and_then(|s| serde_json::from_str(&s).ok()),
    })
}

pub fn get(conn: &Connection, key: &str) -> rusqlite::Result<Option<Entry>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM lyrics WHERE key = ?1"),
        [key],
        from_row,
    )
    .optional()
}

/// Saves what a lookup ended with, keeping what earlier lookups tried.
pub fn put(conn: &Connection, e: &Entry) -> rusqlite::Result<()> {
    let old = get(conn, &e.key)?;
    let mut tried = old.as_ref().map(|o| o.tried.clone()).unwrap_or_default();
    let old_others = old.as_ref().and_then(|o| o.others.clone());
    // Found lyrics leave nothing to offer.
    let possible = match (&e.found, &e.possible) {
        (Some(_), _) => None,
        (None, Some(p)) => Some(p.clone()),
        (None, None) => old.and_then(|o| o.possible),
    }
    .filter(|p| !p.is_empty())
    .map(|p| serde_json::to_string(&p).expect("matches serialize"));
    let others = match &e.others {
        Some(o) => Some(o.clone()),
        None => old_others,
    }
    .filter(|o| !o.is_empty())
    .map(|o| serde_json::to_string(&o).expect("lyrics serialize"));
    for t in &e.tried {
        if !tried.contains(t) {
            tried.push(t.clone());
        }
    }
    let f = e.found.as_ref();
    conn.execute(
        "INSERT INTO lyrics (key, track_id, url, title, artist, duration, found, synced, plain, instrumental, source, note, tried, possible, others, checked_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
         ON CONFLICT (key) DO UPDATE SET
            track_id = excluded.track_id, url = excluded.url, title = excluded.title,
            artist = excluded.artist, duration = excluded.duration, found = excluded.found,
            synced = excluded.synced, plain = excluded.plain, instrumental = excluded.instrumental,
            source = excluded.source, note = excluded.note, tried = excluded.tried,
            possible = excluded.possible, others = excluded.others, checked_at = excluded.checked_at",
        params![
            e.key,
            e.track_id,
            e.url,
            e.title,
            e.artist,
            e.duration,
            f.is_some(),
            f.and_then(|f| f.lyrics.synced.as_ref())
                .map(|s| serde_json::to_string(s).expect("lines serialize")),
            f.map(|f| f.lyrics.plain.clone()),
            f.is_some_and(|f| f.lyrics.instrumental),
            f.map(|f| f.source.clone()),
            f.and_then(|f| f.note.clone()),
            tried.join(","),
            possible,
            others,
        ],
    )?;
    Ok(())
}

/// Drops the close results offered for a song (the user said none is it).
pub fn clear_possible(conn: &Connection, key: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE lyrics SET possible = NULL WHERE key = ?1", [key])?;
    Ok(())
}

/// What a translation model made of a line. `lang` holds the model's id
/// (`ja`, `en-ru`) and the way it was asked, and `english` what came out, in whichever language.
pub fn machine_line(
    conn: &Connection,
    model: &str,
    original: &str,
) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT english FROM machine_lines WHERE lang = ?1 AND original = ?2",
        [model, original],
        |r| r.get(0),
    )
    .optional()
}

/// Lines and their translations, saved together: each save waits for the disk.
pub fn put_machine_lines<'a>(
    conn: &Connection,
    model: &str,
    lines: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    for (original, translated) in lines {
        tx.execute(
            "INSERT OR REPLACE INTO machine_lines (lang, original, english) VALUES (?1, ?2, ?3)",
            [model, original, translated],
        )?;
    }
    tx.commit()
}

/// Forgets which sources were tried, so "Look again" asks them all.
pub fn forget(conn: &Connection, key: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM lyrics WHERE key = ?1", [key])?;
    Ok(())
}

/// Library songs with a file whose own lyrics haven't been read yet.
pub fn files_to_read(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<(i64, String)>> {
    let mut st = conn.prepare(
        "SELECT t.id, t.file_path FROM tracks t
         LEFT JOIN lyrics l ON l.key = 't:' || t.id
         WHERE t.file_path IS NOT NULL
           AND (l.key IS NULL OR (l.found = 0 AND instr(',' || l.tried || ',', ',file,') = 0))
         AND t.id NOT IN (SELECT track_id FROM lyrics_files_off)
         ORDER BY t.id LIMIT ?1",
    )?;
    let rows = st.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

/// Library songs nobody has looked up online, or not for `days`: their ids.
pub fn to_look_up(conn: &Connection, days: f64, limit: u32) -> rusqlite::Result<Vec<i64>> {
    let mut st = conn.prepare(
        "SELECT t.id FROM tracks t
         LEFT JOIN lyrics l ON l.key = 't:' || t.id
         WHERE (l.key IS NULL
            OR (l.found = 0 AND (instr(',' || l.tried || ',', ',online,') = 0 OR instr(',' || l.tried || ',', ',all_sites,') = 0
                                 OR instr(',' || l.tried || ',', ',other_names,') = 0
                                 OR julianday('now') - julianday(l.checked_at) > ?1))
            -- A site's words that no version has synced (see `synced_is_due`).
            OR (l.found = 1 AND l.instrumental = 0 AND l.synced IS NULL
                AND l.source NOT IN ('file', 'lrc_file')
                AND instr(',' || l.tried || ',', ',all_sites,') > 0
                AND instr(',' || l.tried || ',', ',chosen,') = 0
                AND instr(COALESCE(l.others, ''), '\"synced\":[') = 0
                AND julianday('now') - julianday(l.checked_at) > ?1))
           -- The user's own lyrics show: no site is asked.
           AND NOT EXISTS (SELECT 1 FROM own_lyrics o WHERE o.shown = 1
                            AND (o.track_id = t.id OR (o.track_id IS NULL AND o.url = t.source_url)))
         ORDER BY t.id LIMIT ?2",
    )?;
    let rows = st.query_map(params![days, limit], |r| r.get(0))?;
    rows.collect()
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Progress {
    /// Library songs.
    pub songs: i64,
    /// Library songs with lyrics.
    pub with_lyrics: i64,
    /// Library songs still to look up online.
    pub waiting: i64,
}

pub fn progress(conn: &Connection, days: f64) -> rusqlite::Result<Progress> {
    conn.query_row(
        "SELECT COUNT(*),
                COALESCE(SUM(l.found = 1 OR o.id IS NOT NULL), 0),
                COALESCE(SUM(l.key IS NULL OR (l.found = 0 AND (instr(',' || l.tried || ',', ',online,') = 0 OR instr(',' || l.tried || ',', ',all_sites,') = 0
                                 OR instr(',' || l.tried || ',', ',other_names,') = 0
                                  OR julianday('now') - julianday(l.checked_at) > ?1))), 0)
         FROM tracks t LEFT JOIN lyrics l ON l.key = 't:' || t.id
              LEFT JOIN own_lyrics o ON o.track_id = t.id",
        [days],
        |r| {
            Ok(Progress {
                songs: r.get(0)?,
                with_lyrics: r.get(1)?,
                waiting: r.get(2)?,
            })
        },
    )
}

/// A song with words, for lyric search.
#[derive(Debug, Clone)]
pub struct Searchable {
    pub track_id: Option<i64>,
    pub url: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    pub cover_url: Option<String>,
    pub source: String,
    pub plain: String,
    /// The timed lines as stored (JSON), read only when the song's words
    /// aren't prepared yet.
    pub synced: Option<String>,
}

/// Every song with lyrics: library songs still in the library, and streams.
/// Where the user's own lyrics show, those are the ones to find.
pub fn searchable(conn: &Connection) -> rusqlite::Result<Vec<Searchable>> {
    let mut st = conn.prepare(
        "SELECT COALESCE(t.id, u.id), COALESCE(t.source_url, l.url), COALESCE(t.title, u.title, l.title),
                COALESCE(t.artist, u.artist, l.artist), COALESCE(t.duration, u.duration, l.duration),
                COALESCE(t.cover_url, u.cover_url), l.source, l.plain, l.synced
         FROM lyrics l
         LEFT JOIN tracks t ON t.id = l.track_id
         -- Lyrics found while a song only streamed, saved to the library since.
         LEFT JOIN tracks u ON l.track_id IS NULL AND u.source_url = l.url
         WHERE l.found = 1 AND l.instrumental = 0 AND COALESCE(l.plain, '') <> ''
           AND (l.track_id IS NULL OR t.id IS NOT NULL)
         ORDER BY l.track_id IS NULL",
    )?;
    let rows = st.query_map([], |r| {
        Ok(Searchable {
            track_id: r.get(0)?,
            url: r.get(1)?,
            title: r.get(2)?,
            artist: r.get(3)?,
            duration: r.get(4)?,
            cover_url: r.get(5)?,
            source: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
            plain: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
            synced: r.get(8)?,
        })
    })?;
    let mut all: Vec<Searchable> = rows.collect::<rusqlite::Result<_>>()?;
    // Each library song once: its own entry comes first.
    let mut seen = std::collections::HashSet::new();
    all.retain(|s| s.track_id.is_none_or(|id| seen.insert(id)));
    let own = crate::own::searchable(conn)?;
    all.retain(|s| {
        !own.iter().any(|o| {
            (o.track_id.is_some() && o.track_id == s.track_id)
                || (o.url.is_some() && o.url == s.url)
        })
    });
    all.extend(own);
    Ok(all)
}
