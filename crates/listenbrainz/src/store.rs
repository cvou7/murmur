//! The ListenBrainz module's tables: what's waiting to be scrobbled, the listening
//! history fetched for import, and a record of imports.

use murmur_core::Migration;
use rusqlite::{params, Connection};
use serde::Serialize;

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "scrobble queue, history and imports",
    sql: "
        -- Plays waiting for ListenBrainz (or ignored by it / too old, kept to show why).
        CREATE TABLE listenbrainz_queue (
            id       INTEGER PRIMARY KEY,
            ts       INTEGER NOT NULL,
            artist   TEXT NOT NULL,
            title    TEXT NOT NULL,
            album    TEXT,
            duration INTEGER,
            state    TEXT NOT NULL DEFAULT 'pending',
            note     TEXT,
            UNIQUE (ts, artist, title)
        );
        -- The user's ListenBrainz history, as fetched. Never changed once saved.
        CREATE TABLE listenbrainz_history (
            uts    INTEGER NOT NULL,
            artist TEXT NOT NULL,
            title  TEXT NOT NULL,
            album  TEXT,
            mbid   TEXT,
            PRIMARY KEY (uts, artist, title)
        );
        CREATE TABLE listenbrainz_imports (
            id            INTEGER PRIMARY KEY,
            imported_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
            undone_at     TEXT,
            added         INTEGER NOT NULL,
            unmatched     INTEGER NOT NULL,
            in_own_log    INTEGER NOT NULL
        );
    ",
}];

pub fn enqueue(conn: &Connection, s: &crate::api::Scrobble) -> rusqlite::Result<bool> {
    Ok(conn.execute(
        "INSERT OR IGNORE INTO listenbrainz_queue (ts, artist, title, album, duration)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![s.ts, s.artist, s.title, s.album, s.duration],
    )? > 0)
}

pub fn pending(
    conn: &Connection,
    limit: usize,
) -> rusqlite::Result<Vec<(i64, crate::api::Scrobble)>> {
    let mut stmt = conn.prepare(
        "SELECT id, ts, artist, title, album, duration FROM listenbrainz_queue
          WHERE state = 'pending' ORDER BY ts, id LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit as i64], |r| {
        Ok((
            r.get(0)?,
            crate::api::Scrobble {
                ts: r.get(1)?,
                artist: r.get(2)?,
                title: r.get(3)?,
                album: r.get(4)?,
                duration: r.get(5)?,
            },
        ))
    })?;
    rows.collect()
}

pub fn done(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM listenbrainz_queue WHERE id = ?1", [id])?;
    Ok(())
}

/// Keeps an entry that won't be sent, with the reason, so the user can see it.
pub fn set_state(conn: &Connection, id: i64, state: &str, note: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE listenbrainz_queue SET state = ?2, note = ?3 WHERE id = ?1",
        params![id, state, note],
    )?;
    // Only the latest few that failed are worth keeping.
    conn.execute(
        "DELETE FROM listenbrainz_queue WHERE state <> 'pending'
           AND id NOT IN (SELECT id FROM listenbrainz_queue WHERE state <> 'pending' ORDER BY id DESC LIMIT 50)",
        [],
    )?;
    Ok(())
}

#[derive(Debug, Serialize, PartialEq)]
pub struct QueueCounts {
    pub pending: i64,
    pub not_sent: i64,
}

pub fn counts(conn: &Connection) -> rusqlite::Result<QueueCounts> {
    conn.query_row(
        "SELECT COALESCE(SUM(state = 'pending'), 0), COALESCE(SUM(state <> 'pending'), 0) FROM listenbrainz_queue",
        [],
        |r| {
            Ok(QueueCounts {
                pending: r.get(0)?,
                not_sent: r.get(1)?,
            })
        },
    )
}

#[derive(Debug, Serialize, PartialEq)]
pub struct NotSent {
    pub ts: i64,
    pub artist: String,
    pub title: String,
    pub note: Option<String>,
}

pub fn not_sent(conn: &Connection) -> rusqlite::Result<Vec<NotSent>> {
    let mut stmt = conn.prepare(
        "SELECT ts, artist, title, note FROM listenbrainz_queue WHERE state <> 'pending' ORDER BY id DESC LIMIT 20",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(NotSent {
            ts: r.get(0)?,
            artist: r.get(1)?,
            title: r.get(2)?,
            note: r.get(3)?,
        })
    })?;
    rows.collect()
}

pub fn clear_pending(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute("DELETE FROM listenbrainz_queue WHERE state = 'pending'", [])
}

pub fn save_history(
    conn: &mut Connection,
    items: &[crate::api::HistoryItem],
) -> rusqlite::Result<usize> {
    let tx = conn.transaction()?;
    let mut n = 0;
    for i in items {
        n += tx.execute(
            "INSERT OR IGNORE INTO listenbrainz_history (uts, artist, title, album, mbid) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![i.uts, i.artist, i.title, i.album, i.mbid],
        )?;
    }
    tx.commit()?;
    Ok(n)
}

pub fn newest_uts(conn: &Connection) -> rusqlite::Result<Option<i64>> {
    conn.query_row("SELECT MAX(uts) FROM listenbrainz_history", [], |r| {
        r.get(0)
    })
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct HistoryRow {
    pub uts: i64,
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
}

/// Oldest first, so an import can be done in pieces.
pub fn history_page(
    conn: &Connection,
    offset: i64,
    limit: i64,
) -> rusqlite::Result<Vec<HistoryRow>> {
    let mut stmt = conn.prepare(
        "SELECT uts, artist, title, album FROM listenbrainz_history ORDER BY uts, artist, title LIMIT ?1 OFFSET ?2",
    )?;
    let rows = stmt.query_map(params![limit, offset], |r| {
        Ok(HistoryRow {
            uts: r.get(0)?,
            artist: r.get(1)?,
            title: r.get(2)?,
            album: r.get(3)?,
        })
    })?;
    rows.collect()
}

pub fn history_count(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM listenbrainz_history", [], |r| {
        r.get(0)
    })
}

pub fn clear_history(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute("DELETE FROM listenbrainz_history", [])
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ImportRecord {
    pub id: i64,
    pub imported_at: String,
    pub undone_at: Option<String>,
    pub added: i64,
    pub unmatched: i64,
    pub in_own_log: i64,
}

pub fn record_import(
    conn: &Connection,
    added: i64,
    unmatched: i64,
    in_own_log: i64,
) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO listenbrainz_imports (added, unmatched, in_own_log) VALUES (?1, ?2, ?3)",
        params![added, unmatched, in_own_log],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn last_import(conn: &Connection) -> rusqlite::Result<Option<ImportRecord>> {
    use rusqlite::OptionalExtension;
    conn.query_row(
        "SELECT id, imported_at, undone_at, added, unmatched, in_own_log FROM listenbrainz_imports ORDER BY id DESC LIMIT 1",
        [],
        |r| {
            Ok(ImportRecord {
                id: r.get(0)?,
                imported_at: r.get(1)?,
                undone_at: r.get(2)?,
                added: r.get(3)?,
                unmatched: r.get(4)?,
                in_own_log: r.get(5)?,
            })
        },
    )
    .optional()
}

pub fn mark_undone(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(conn.execute(
        "UPDATE listenbrainz_imports SET undone_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1 AND undone_at IS NULL",
        [id],
    )? > 0)
}
