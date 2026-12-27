//! Deleting from History.
//!
//! A deleted play is gone from History, play counts and Stats together.
//! Nothing is ever sent to Last.fm or ListenBrainz, so it's noted in
//! `playback_forgotten`: a later import then keeps it out.
//!
//! A stretch of time or everything also reaches what removed songs left in
//! the archive, so it doesn't come back with them.
//!
//! What a deletion took away is held in memory for Undo, until the app closes.

use murmur_core::archive::{self, Cut};
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::Deserialize;

use crate::plays::{Kind, Listen};

pub const FORGOTTEN_SQL: &str = "
    CREATE TABLE playback_forgotten (
        id       INTEGER PRIMARY KEY,
        -- `own`, the service an imported play came from, or `start` for a
        -- History entry that was deleted.
        source   TEXT NOT NULL,
        -- When it was played, Unix seconds.
        at       INTEGER NOT NULL,
        artist   TEXT NOT NULL,
        title    TEXT NOT NULL,
        track_id INTEGER,
        -- 1: no import may bring the play back.
        removed  INTEGER NOT NULL
    );
    CREATE INDEX playback_forgotten_at ON playback_forgotten (at);
";

/// Deletions that can still be undone; the oldest drop off (as in the app).
pub const KEEP: usize = 20;

/// Which entries to delete.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Which {
    /// Entries picked in the list, by their keys (`own-12`, `lastfm-7`).
    Keys(Vec<String>),
    /// Everything played from `from` up to `to`, Unix seconds.
    Between {
        from: i64,
        to: i64,
    },
    All,
}

/// What one deletion took away.
#[derive(Debug, Default)]
pub struct Forgotten {
    rows: Vec<(&'static str, Vec<(String, Value)>)>,
    notes: Vec<i64>,
    cuts: Vec<Cut>,
    /// History entries that left the list.
    pub entries: usize,
}

/// The tables and their time column.
const OWN: (&str, &str) = ("playback_history", "started_at");
const PLAYS: (&str, &str) = ("playback_plays", "played_at");
const IMPORTED: (&str, &str) = ("playback_imported_plays", "played_at");

/// Deletes History entries, and the plays and skips behind them.
pub fn forget(conn: &mut Connection, which: &Which) -> rusqlite::Result<Forgotten> {
    let tx = conn.transaction()?;
    let mut gone = Forgotten::default();
    match which {
        Which::Keys(keys) => {
            for key in keys {
                let Some((source, id)) = key.rsplit_once('-') else {
                    continue;
                };
                let Ok(id) = id.parse::<i64>() else {
                    continue;
                };
                if source == "own" {
                    // The log entries of the same start of the same song.
                    let logged = ids(
                        &tx,
                        &format!(
                            "SELECT q.id FROM playback_plays q JOIN playback_history h
                               ON {SAME_START} WHERE h.id = ?1"
                        ),
                        &[id],
                    )?;
                    for play in logged {
                        remove_play(&tx, play, &mut gone)?;
                    }
                    if take_start(&tx, id, &mut gone)? {
                        gone.entries += 1;
                    }
                } else if source == "play" {
                    gone.entries += usize::from(remove_play(&tx, id, &mut gone)?);
                } else {
                    imported(&tx, id, Some(source), &mut gone)?;
                }
            }
        }
        Which::Between { .. } | Which::All => {
            let (from, to) = match which {
                Which::Between { from, to } => (*from, *to),
                _ => (i64::MIN, i64::MAX),
            };
            let within = |(table, time): (&str, &str)| {
                ids(
                    &tx,
                    &format!(
                        "SELECT id FROM {table}
                          WHERE CAST(strftime('%s', {time}) AS INTEGER) >= ?1
                            AND CAST(strftime('%s', {time}) AS INTEGER) < ?2"
                    ),
                    &[from, to],
                )
            };
            // Plays with no entry of their own are listed by themselves.
            let alone: std::collections::HashSet<i64> = ids(
                &tx,
                &format!("SELECT q.id FROM playback_plays q WHERE {ALONE}"),
                &[],
            )?
            .into_iter()
            .collect();
            for id in within(OWN)? {
                if take_start(&tx, id, &mut gone)? {
                    gone.entries += 1;
                }
            }
            for id in within(PLAYS)? {
                if remove_play(&tx, id, &mut gone)? && alone.contains(&id) {
                    gone.entries += 1;
                }
            }
            for id in within(IMPORTED)? {
                imported(&tx, id, None, &mut gone)?;
            }
            archived(&tx, from, to, &mut gone)?;
        }
    }
    tx.commit()?;
    Ok(gone)
}

/// Puts back what one deletion took.
pub fn restore(conn: &mut Connection, gone: &Forgotten) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    archive::uncut_listening(&tx, &gone.cuts)?;
    for id in &gone.notes {
        tx.execute("DELETE FROM playback_forgotten WHERE id = ?1", [id])?;
    }
    for (table, row) in &gone.rows {
        let mut row = row.clone();
        // A song removed from the library since has no entry to point at.
        for (name, value) in &mut row {
            if name == "track_id" {
                if let Value::Integer(id) = *value {
                    let there: bool = tx.query_row(
                        "SELECT EXISTS (SELECT 1 FROM tracks WHERE id = ?1)",
                        [id],
                        |r| r.get(0),
                    )?;
                    if !there {
                        *value = Value::Null;
                    }
                }
            }
        }
        if !insert(&tx, table, &row)? {
            // Its number went to a newer row: give it another.
            row.retain(|(name, _)| name != "id");
            insert(&tx, table, &row)?;
        }
    }
    tx.commit()
}

fn insert(conn: &Connection, table: &str, row: &[(String, Value)]) -> rusqlite::Result<bool> {
    let names: Vec<&str> = row.iter().map(|(n, _)| n.as_str()).collect();
    let marks = vec!["?"; row.len()].join(", ");
    let n = conn.execute(
        &format!(
            "INSERT OR IGNORE INTO {table} ({}) VALUES ({marks})",
            names.join(", ")
        ),
        params_from_iter(row.iter().map(|(_, v)| v)),
    )?;
    Ok(n > 0)
}

fn ids(conn: &Connection, sql: &str, args: &[i64]) -> rusqlite::Result<Vec<i64>> {
    conn.prepare(sql)?
        .query_map(params_from_iter(args), |r| r.get(0))?
        .collect()
}

/// Deletes one row, keeping it for Undo. False when it was already gone.
fn take(
    conn: &Connection,
    table: &'static str,
    id: i64,
    gone: &mut Forgotten,
) -> rusqlite::Result<bool> {
    let row = conn
        .prepare(&format!("SELECT * FROM {table} WHERE id = ?1"))
        .and_then(|mut s| {
            let names: Vec<String> = s.column_names().iter().map(|n| n.to_string()).collect();
            s.query_row([id], |r| {
                names
                    .iter()
                    .enumerate()
                    .map(|(i, n)| Ok((n.clone(), r.get::<_, Value>(i)?)))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .optional()
        })?;
    let Some(row) = row else {
        return Ok(false);
    };
    conn.execute(&format!("DELETE FROM {table} WHERE id = ?1"), [id])?;
    gone.rows.push((table, row));
    Ok(true)
}

/// Takes one entry off the list, and notes when it started, so that a song
/// still playing is known to have been deleted.
fn take_start(conn: &Connection, id: i64, gone: &mut Forgotten) -> rusqlite::Result<bool> {
    let noted = conn.execute(
        "INSERT INTO playback_forgotten (source, at, artist, title, removed)
         SELECT 'start', CAST(strftime('%s', started_at) AS INTEGER), '', '', 0
           FROM playback_history WHERE id = ?1",
        [id],
    )?;
    if noted > 0 {
        gone.notes.push(conn.last_insert_rowid());
    }
    take(conn, OWN.0, id, gone)
}

/// Removes a play or skip from Murmur's log, and notes it: the services it
/// was scrobbled to would otherwise bring it back with their next import.
fn remove_play(conn: &Connection, id: i64, gone: &mut Forgotten) -> rusqlite::Result<bool> {
    let noted = conn.execute(
        "INSERT INTO playback_forgotten (source, at, artist, title, track_id, removed)
         SELECT 'own', CAST(strftime('%s', played_at) AS INTEGER),
                COALESCE(artist, ''), COALESCE(title, ''), track_id, 1
           FROM playback_plays WHERE id = ?1 AND kind = 'play'",
        [id],
    )?;
    if noted > 0 {
        gone.notes.push(conn.last_insert_rowid());
    }
    take(conn, PLAYS.0, id, gone)
}

/// An imported play. `source` guards against a stale key.
fn imported(
    conn: &Connection,
    id: i64,
    source: Option<&str>,
    gone: &mut Forgotten,
) -> rusqlite::Result<()> {
    let noted = conn.execute(
        "INSERT INTO playback_forgotten (source, at, artist, title, track_id, removed)
         SELECT source, CAST(strftime('%s', played_at) AS INTEGER), artist, title, track_id, 1
           FROM playback_imported_plays WHERE id = ?1 AND (?2 IS NULL OR source = ?2)",
        params![id, source],
    )?;
    if noted > 0 {
        gone.notes.push(conn.last_insert_rowid());
        if take(conn, IMPORTED.0, id, gone)? {
            gone.entries += 1;
        }
    }
    Ok(())
}

/// The same for what removed songs left in the archive.
fn archived(conn: &Connection, from: i64, to: i64, gone: &mut Forgotten) -> rusqlite::Result<()> {
    let (notes, entries) = (&mut gone.notes, &mut gone.entries);
    gone.cuts = archive::cut_listening(conn, |table, row| {
        let text = |name: &str| row.get(name).and_then(|v| v.as_str()).unwrap_or_default();
        let imported = table == IMPORTED.0;
        let time = if table == OWN.0 { OWN.1 } else { PLAYS.1 };
        let at: Option<i64> = conn.query_row(
            "SELECT CAST(strftime('%s', ?1) AS INTEGER)",
            [text(time)],
            |r| r.get(0),
        )?;
        let Some(at) = at.filter(|at| (from..to).contains(at)) else {
            return Ok(false);
        };
        if table == OWN.0 {
            *entries += 1;
            return Ok(true);
        }
        if imported || text("kind") == "play" {
            conn.execute(
                "INSERT INTO playback_forgotten (source, at, artist, title, removed)
                 VALUES (?1, ?2, ?3, ?4, 1)",
                params![
                    if imported { text("source") } else { "own" },
                    at,
                    text("artist"),
                    text("title"),
                ],
            )?;
            notes.push(conn.last_insert_rowid());
        }
        Ok(true)
    })?;
    Ok(())
}

/// SQL: whether history entry `h` and log entry `q` are one start of one song.
const SAME_START: &str = "h.started_at = q.played_at
    AND (h.track_id = q.track_id OR h.url = q.url OR lower(h.title) = lower(q.title))";

/// SQL: whether log entry `q` has no history entry, so it's listed by itself.
pub(crate) const ALONE: &str = "NOT EXISTS (SELECT 1 FROM playback_history h
    WHERE h.started_at = q.played_at
      AND (h.track_id = q.track_id OR h.url = q.url OR lower(h.title) = lower(q.title)))";

/// Whether the song playing was deleted from History before it could be
/// logged: it then isn't, and an import mustn't bring its play in either.
pub(crate) fn deleted_while_playing(
    conn: &Connection,
    l: &Listen,
    kind: Kind,
) -> rusqlite::Result<bool> {
    let deleted: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM playback_forgotten WHERE source = 'start' AND at = ?1)",
        [l.started],
        |r| r.get(0),
    )?;
    if deleted && kind == Kind::Play {
        conn.execute(
            "INSERT INTO playback_forgotten (source, at, artist, title, track_id, removed)
             VALUES ('own', ?1, ?2, ?3, ?4, 1)",
            params![
                l.started,
                l.song.artist.as_deref().unwrap_or_default(),
                l.song.title.as_deref().unwrap_or_default(),
                l.song.track_id
            ],
        )?;
    }
    Ok(deleted)
}

/// Whether a play about to be imported was removed here before. `within` is
/// how far apart two times of one play can be.
pub(crate) fn was_removed(
    conn: &Connection,
    at: i64,
    track_id: Option<i64>,
    artist: &str,
    title: &str,
    within: i64,
) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM playback_forgotten
          WHERE at BETWEEN ?1 - ?5 AND ?1 + ?5 AND removed = 1
            AND ((?2 IS NOT NULL AND track_id = ?2)
                 OR (lower(artist) = lower(?3) AND lower(title) = lower(?4))))",
        params![at, track_id, artist, title, within],
        |r| r.get(0),
    )
}
