//! The `credit_checks` table: one row per song the credits module has
//! looked at, with what it found and what the user chose.

use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::parse::Choice;

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "credit checks",
        sql: "
    CREATE TABLE credit_checks (
        track_id   INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        -- clear: nothing to do · found: confirmed by a site, waiting for Apply
        -- review: the user picks · accepted · dismissed · failed: sites unreachable
        state      TEXT NOT NULL,
        -- 1 when Murmur changed the artists on its own (a credit in the title).
        auto       INTEGER NOT NULL DEFAULT 0,
        -- The artist line before Murmur changed it, for Undo.
        before     TEXT,
        -- The file's artist tag before Murmur changed it, for Undo.
        before_file TEXT,
        -- JSON list of choices: one for found, several for review.
        choices    TEXT,
        -- JSON list of the artists Murmur set (on its own or as chosen).
        chosen     TEXT,
        -- The song's file when it was checked: a download landing later
        -- checks it again.
        seen_file  TEXT,
        attempts   INTEGER NOT NULL DEFAULT 0,
        checked_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    CREATE INDEX credit_checks_state ON credit_checks (state);
",
    },
    Migration {
        version: 2,
        name: "check waiting songs again, with other names of the same artist",
        sql: "
    -- Songs still waiting for the user are checked again: an old name or an
    -- alias of the same artist is no longer a disagreement.
    DELETE FROM credit_checks WHERE state IN ('found', 'review') AND chosen IS NULL;
",
    },
    Migration {
        version: 3,
        name: "found credits keep the artists as they were",
        sql: "
    -- Found credits now list the song's artists first: check them again.
    DELETE FROM credit_checks WHERE state = 'found' AND chosen IS NULL;
",
    },
];

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Check {
    pub track_id: i64,
    pub state: String,
    pub auto: bool,
    pub before: Option<String>,
    pub before_file: Option<String>,
    pub choices: Vec<Choice>,
    pub chosen: Option<Vec<String>>,
    pub seen_file: Option<String>,
    pub attempts: i64,
}

fn json_list<T: serde::de::DeserializeOwned>(s: Option<String>) -> Option<T> {
    s.and_then(|s| serde_json::from_str(&s).ok())
}

pub fn get(conn: &Connection, track_id: i64) -> rusqlite::Result<Option<Check>> {
    conn.query_row(
        "SELECT track_id, state, auto, before, choices, chosen, seen_file, attempts, before_file
         FROM credit_checks WHERE track_id = ?1",
        [track_id],
        |r| {
            Ok(Check {
                track_id: r.get(0)?,
                state: r.get(1)?,
                auto: r.get::<_, i64>(2)? != 0,
                before: r.get(3)?,
                choices: json_list(r.get(4)?).unwrap_or_default(),
                chosen: json_list(r.get(5)?),
                seen_file: r.get(6)?,
                attempts: r.get(7)?,
                before_file: r.get(8)?,
            })
        },
    )
    .optional()
}

pub fn save(conn: &Connection, c: &Check) -> rusqlite::Result<()> {
    let choices = (!c.choices.is_empty()).then(|| serde_json::to_string(&c.choices).expect("json"));
    let chosen = c
        .chosen
        .as_ref()
        .map(|a| serde_json::to_string(a).expect("json"));
    conn.execute(
        "INSERT INTO credit_checks (track_id, state, auto, before, choices, chosen, seen_file, attempts, before_file, checked_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
         ON CONFLICT (track_id) DO UPDATE SET
            state = ?2, auto = ?3, before = ?4, choices = ?5, chosen = ?6,
            seen_file = ?7, attempts = ?8, before_file = ?9, checked_at = excluded.checked_at",
        params![
            c.track_id,
            c.state,
            c.auto as i64,
            c.before,
            choices,
            chosen,
            c.seen_file,
            c.attempts,
            c.before_file
        ],
    )?;
    Ok(())
}

/// Stops checking a song that keeps failing, keeping what's known about it.
pub fn give_up(conn: &Connection, track_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO credit_checks (track_id, state, attempts) VALUES (?1, 'failed', 3)
         ON CONFLICT (track_id) DO UPDATE SET state = 'failed', attempts = 3,
            seen_file = (SELECT file_path FROM tracks WHERE id = ?1)",
        [track_id],
    )?;
    Ok(())
}

/// Every artist name in the library, as `names::compact` keys with how many
/// songs name them: each line whole and split at ", " and ";" (how the app
/// and files join several).
pub fn known_artists(
    conn: &Connection,
) -> rusqlite::Result<std::collections::HashMap<String, u32>> {
    let mut stmt = conn.prepare("SELECT artist FROM tracks WHERE artist IS NOT NULL")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut out = std::collections::HashMap::new();
    for line in rows {
        for k in artist_line_keys(&line?) {
            *out.entry(k).or_insert(0) += 1;
        }
    }
    Ok(out)
}

/// One artist line's names as keys, each once.
pub fn artist_line_keys(line: &str) -> std::collections::HashSet<String> {
    use murmur_core::names::compact;
    let mut keys: std::collections::HashSet<String> = line
        .split(';')
        .flat_map(|p| p.split(", "))
        .map(compact)
        .collect();
    keys.insert(compact(line));
    keys.remove("");
    keys
}

/// Songs to check next: songs from the sites that Murmur added or downloaded
/// (files the library scan found are left alone), never checked, or whose
/// file arrived since, or whose check failed more than an hour ago.
pub fn due(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT t.id FROM tracks t
         LEFT JOIN credit_checks c ON c.track_id = t.id
         WHERE t.source IN ('youtube', 'soundcloud')
           AND (t.file_path IS NULL OR t.raw_metadata IS NOT NULL)
           AND (c.track_id IS NULL
                OR c.seen_file IS NOT t.file_path
                OR (c.state = 'failed' AND c.attempts < 3
                    AND c.checked_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-1 hour')))
         ORDER BY t.id DESC
         LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], |r| r.get(0))?;
    rows.collect()
}

/// A song waiting for the user, or one Murmur changed, as the UI shows it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Item {
    pub track_id: i64,
    pub title: String,
    pub artist: Option<String>,
    pub state: String,
    pub auto: bool,
    pub before: Option<String>,
    pub choices: Vec<Choice>,
}

fn items(conn: &Connection, filter: &str, limit: u32) -> rusqlite::Result<Vec<Item>> {
    let sql = format!(
        "SELECT c.track_id, t.title, t.artist, c.state, c.auto, c.before, c.choices
         FROM credit_checks c JOIN tracks t ON t.id = c.track_id
         WHERE {filter}
         ORDER BY c.checked_at DESC, c.track_id DESC LIMIT ?1"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([limit], |r| {
        Ok(Item {
            track_id: r.get(0)?,
            title: r.get(1)?,
            artist: r.get(2)?,
            state: r.get(3)?,
            auto: r.get::<_, i64>(4)? != 0,
            before: r.get(5)?,
            choices: json_list(r.get(6)?).unwrap_or_default(),
        })
    })?;
    rows.collect()
}

/// Songs with credits found or to review.
pub fn pending(conn: &Connection) -> rusqlite::Result<Vec<Item>> {
    items(conn, "c.state IN ('found', 'review')", 1000)
}

/// Songs whose artists Murmur changed, newest first, for Undo.
pub fn changed(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Item>> {
    items(
        conn,
        "c.before IS NOT NULL AND (c.auto = 1 OR c.state = 'accepted')",
        limit,
    )
}

pub fn counts(conn: &Connection) -> rusqlite::Result<serde_json::Value> {
    let mut stmt = conn.prepare("SELECT state, COUNT(*) FROM credit_checks GROUP BY state")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut m = serde_json::Map::new();
    for row in rows {
        let (s, n) = row?;
        m.insert(s, n.into());
    }
    Ok(serde_json::Value::Object(m))
}
