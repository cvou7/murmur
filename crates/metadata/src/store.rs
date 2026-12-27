//! The `metadata_picks` table: what the user picked for each song with
//! Look up metadata, and how to take it back.

use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::apply::Snapshot;
use crate::candidate::{Candidate, Field};

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "metadata picks",
        sql: "
    CREATE TABLE metadata_picks (
        track_id  INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        -- picked: a candidate was taken · none: 'None of these'
        state     TEXT NOT NULL,
        -- JSON: the candidate picked (empty for none).
        candidate TEXT,
        -- JSON list of the fields taken.
        fields    TEXT,
        -- JSON snapshots of the song before and after, for Undo.
        before    TEXT,
        after     TEXT,
        -- Songs changed together (an album) share one batch, undone together.
        batch     TEXT,
        picked_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    CREATE INDEX metadata_picks_batch ON metadata_picks (batch);
",
    },
    Migration {
        version: 2,
        name: "the Resolve metadata page",
        sql: "
    -- Fixes found for a song with a problem, waiting for the
    -- user. `was` is the song when they were found: once the song's
    -- details change, they're about something else and don't count.
    CREATE TABLE metadata_suggestions (
        track_id INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        was      TEXT NOT NULL,
        -- The song's link then.
        url      TEXT,
        -- JSON, see suggest::Found.
        found    TEXT NOT NULL,
        -- 1 once the catalogs were asked (0: only the song's own site).
        asked    INTEGER NOT NULL DEFAULT 0,
        at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    -- Problems the user said are fine as they are: JSON, each kind with
    -- what it was about then. A new date or title is a new problem.
    CREATE TABLE metadata_dismissed (
        track_id INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        kinds    TEXT NOT NULL
    );
    -- Songs that play from another copy since the user picked it, and the
    -- link they had, for Undo.
    CREATE TABLE metadata_moves (
        track_id INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        -- JSON, core's track_sources::OldSource.
        before   TEXT NOT NULL,
        to_url   TEXT NOT NULL,
        label    TEXT NOT NULL,
        at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
",
    },
    Migration {
        version: 3,
        name: "picks on top of picks",
        sql: "
    -- JSON list of the song's earlier picks that this one was made on top
    -- of, oldest first: Undo goes back through them one by one.
    ALTER TABLE metadata_picks ADD COLUMN earlier TEXT;
",
    },
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pick {
    pub track_id: i64,
    pub state: String,
    pub candidate: Option<Candidate>,
    pub fields: Vec<Field>,
    pub before: Option<Snapshot>,
    pub after: Option<Snapshot>,
    pub batch: Option<String>,
    pub picked_at: String,
    /// The picks this one was made on top of, oldest first.
    #[serde(default)]
    pub earlier: Vec<Pick>,
}

/// What the panel shows as "Picked before".
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Summary {
    pub state: String,
    pub source_label: Option<String>,
    pub title: Option<String>,
    pub album: Option<String>,
    pub kind: Option<String>,
    pub released: Option<String>,
    pub fields: Vec<Field>,
    pub picked_at: String,
    /// Undo would still work (nothing else has changed the song since).
    pub can_undo: bool,
}

fn json<T: serde::de::DeserializeOwned>(s: Option<String>) -> Option<T> {
    s.and_then(|s| serde_json::from_str(&s).ok())
}

const COLS: &str = "track_id, state, candidate, fields, before, after, batch, picked_at, earlier";

fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Pick> {
    Ok(Pick {
        track_id: r.get(0)?,
        state: r.get(1)?,
        candidate: json(r.get(2)?),
        fields: json(r.get(3)?).unwrap_or_default(),
        before: json(r.get(4)?),
        after: json(r.get(5)?),
        batch: r.get(6)?,
        picked_at: r.get(7)?,
        earlier: json(r.get(8)?).unwrap_or_default(),
    })
}

pub fn get(conn: &Connection, track_id: i64) -> rusqlite::Result<Option<Pick>> {
    conn.query_row(
        &format!("SELECT {COLS} FROM metadata_picks WHERE track_id = ?1"),
        [track_id],
        from_row,
    )
    .optional()
}

pub fn in_batch(conn: &Connection, batch: &str) -> rusqlite::Result<Vec<Pick>> {
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM metadata_picks WHERE batch = ?1"
    ))?;
    let rows = st.query_map([batch], from_row)?;
    rows.collect()
}

/// How many songs of the batch were picked again since, so that pick has to
/// be undone first.
pub fn buried(conn: &Connection, batch: &str) -> rusqlite::Result<usize> {
    conn.query_row(
        "SELECT COUNT(DISTINCT p.track_id) FROM metadata_picks p, json_each(p.earlier) e
          WHERE p.earlier IS NOT NULL AND e.value ->> '$.batch' = ?1",
        [batch],
        |r| r.get(0),
    )
}

/// The newest picks that changed something.
pub fn recent(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Pick>> {
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM metadata_picks WHERE state = 'picked'
          ORDER BY picked_at DESC, track_id DESC LIMIT ?1"
    ))?;
    let rows = st.query_map([limit], from_row)?;
    rows.collect()
}

pub fn save(conn: &Connection, p: &Pick) -> rusqlite::Result<()> {
    let j = |v: Option<String>| v;
    conn.execute(
        "INSERT INTO metadata_picks (track_id, state, candidate, fields, before, after, batch, earlier, picked_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                 COALESCE(?9, strftime('%Y-%m-%dT%H:%M:%SZ', 'now')))
         ON CONFLICT (track_id) DO UPDATE SET state = ?2, candidate = ?3, fields = ?4,
            before = ?5, after = ?6, batch = ?7, earlier = ?8,
            picked_at = excluded.picked_at",
        params![
            p.track_id,
            p.state,
            j(p.candidate.as_ref().map(|c| serde_json::to_string(c).expect("json"))),
            serde_json::to_string(&p.fields).expect("json"),
            j(p.before.as_ref().map(|c| serde_json::to_string(c).expect("json"))),
            j(p.after.as_ref().map(|c| serde_json::to_string(c).expect("json"))),
            p.batch,
            (!p.earlier.is_empty())
                .then(|| serde_json::to_string(&p.earlier).expect("json")),
            (!p.picked_at.is_empty()).then_some(&p.picked_at),
        ],
    )?;
    Ok(())
}

/// How many picks a song keeps to go back through.
const MAX_EARLIER: usize = 20;

/// Saves a pick on top of the song's last one, when it was made on that.
pub fn stack(conn: &Connection, mut p: Pick) -> rusqlite::Result<()> {
    if let Some(mut last) = get(conn, p.track_id)?.filter(|l| l.state == "picked") {
        // Something else changed the song in between: Undo couldn't get past it.
        let on_top = matches!((&last.after, &p.before), (Some(a), Some(b)) if a.app() == b.app());
        if on_top {
            p.earlier = std::mem::take(&mut last.earlier);
            p.earlier.push(last);
            let extra = p.earlier.len().saturating_sub(MAX_EARLIER);
            p.earlier.drain(..extra);
        }
    }
    save(conn, &p)
}

/// The pick was undone: the one before it is the song's last again.
pub fn unstack(conn: &Connection, p: &Pick) -> rusqlite::Result<()> {
    let mut earlier = p.earlier.clone();
    match earlier.pop() {
        Some(mut last) => {
            last.earlier = earlier;
            save(conn, &last)
        }
        None => forget(conn, p.track_id),
    }
}

pub fn forget(conn: &Connection, track_id: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM metadata_picks WHERE track_id = ?1", [track_id])?;
    Ok(())
}

pub fn counts(conn: &Connection) -> rusqlite::Result<serde_json::Value> {
    let mut st = conn.prepare("SELECT state, COUNT(*) FROM metadata_picks GROUP BY state")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut m = serde_json::Map::new();
    for row in rows {
        let (s, n) = row?;
        m.insert(s, n.into());
    }
    Ok(serde_json::Value::Object(m))
}
