//! Organize runs, kept so each can be undone: every move with the file's
//! size and modified time when it moved, and every folder a run made or
//! removed.

use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "organize runs",
        sql: "
    CREATE TABLE organize_runs (
        id          INTEGER PRIMARY KEY,
        started_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        pattern     TEXT NOT NULL,
        scope       TEXT NOT NULL,
        finished_at TEXT,
        moved       INTEGER NOT NULL DEFAULT 0,
        -- JSON list of files that couldn't be moved, with the reason.
        failed      TEXT NOT NULL DEFAULT '[]',
        folders_removed INTEGER NOT NULL DEFAULT 0,
        undone_at   TEXT,
        moved_back  INTEGER NOT NULL DEFAULT 0,
        -- JSON list of files Undo left where they were, with the reason.
        undo_left   TEXT NOT NULL DEFAULT '[]'
    );
    CREATE TABLE organize_moves (
        id          INTEGER PRIMARY KEY,
        run_id      INTEGER NOT NULL REFERENCES organize_runs (id) ON DELETE CASCADE,
        track_id    INTEGER NOT NULL,
        from_path   TEXT NOT NULL,
        to_path     TEXT NOT NULL,
        size        INTEGER NOT NULL,
        modified_ns INTEGER NOT NULL,
        -- An .lrc lyrics file that moved with the song.
        lrc_from    TEXT,
        lrc_to      TEXT,
        -- 1 when the move gave the song a Don't scrobble of its own (it left
        -- a Don't scrobble folder); Undo takes it off again.
        privacy_added INTEGER NOT NULL DEFAULT 0,
        -- pending (a crash may have cut it short) · done · undone · left (Undo couldn't)
        state       TEXT NOT NULL DEFAULT 'pending'
    );
    CREATE INDEX organize_moves_run ON organize_moves (run_id);
    CREATE TABLE organize_folders (
        id     INTEGER PRIMARY KEY,
        run_id INTEGER NOT NULL REFERENCES organize_runs (id) ON DELETE CASCADE,
        path   TEXT NOT NULL,
        -- made (for the moved files) · removed (left empty)
        kind   TEXT NOT NULL
    );
    ",
    },
    Migration {
        version: 2,
        name: "songs a run left in place; downloads organize has seen",
        sql: "
    -- JSON list of songs the run left where they were, with the reason.
    ALTER TABLE organize_runs ADD COLUMN left_in_place TEXT NOT NULL DEFAULT '[]';
    -- Downloads organizing new downloads has dealt with (moved or left).
    CREATE TABLE organize_seen (track_id INTEGER PRIMARY KEY);
    ",
    },
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Problem {
    pub title: String,
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Run {
    pub id: i64,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub pattern: String,
    pub scope: String,
    pub moved: i64,
    pub failed: Vec<Problem>,
    pub folders_removed: i64,
    pub undone_at: Option<String>,
    pub moved_back: i64,
    pub undo_left: Vec<Problem>,
    /// Songs the run left where they were (organizing on its own).
    pub left_in_place: Vec<Problem>,
}

pub struct NewMove<'a> {
    pub run_id: i64,
    pub track_id: i64,
    pub from_path: &'a str,
    pub to_path: &'a str,
    pub size: i64,
    pub modified_ns: i64,
    pub lrc: Option<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct Move {
    pub id: i64,
    pub track_id: i64,
    pub title: Option<String>,
    pub from_path: String,
    pub to_path: String,
    pub size: i64,
    pub modified_ns: i64,
    pub lrc_from: Option<String>,
    pub lrc_to: Option<String>,
    /// Which exclusion lists it had to put the song on after the move (bit 1:
    /// scrobbling, bit 2: Discord), so Undo takes it off again.
    pub privacy_added: i64,
    pub state: String,
}

#[derive(Debug, Clone)]
pub struct Folder {
    pub path: String,
    pub kind: String,
}

pub fn start_run(conn: &Connection, pattern: &str, scope: &str) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO organize_runs (pattern, scope) VALUES (?1, ?2)",
        params![pattern, scope],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn add_move(conn: &Connection, m: &NewMove) -> rusqlite::Result<i64> {
    let (lf, lt) = match &m.lrc {
        Some((f, t)) => (Some(f.as_str()), Some(t.as_str())),
        None => (None, None),
    };
    conn.execute(
        "INSERT INTO organize_moves (run_id, track_id, from_path, to_path, size, modified_ns, lrc_from, lrc_to)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![m.run_id, m.track_id, m.from_path, m.to_path, m.size, m.modified_ns, lf, lt],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn done(conn: &Connection, id: i64, privacy_added: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE organize_moves SET state = 'done', privacy_added = ?2 WHERE id = ?1",
        params![id, privacy_added],
    )?;
    Ok(())
}

pub fn set_state(conn: &Connection, id: i64, state: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE organize_moves SET state = ?2 WHERE id = ?1",
        params![id, state],
    )?;
    Ok(())
}

pub fn drop_lrc(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE organize_moves SET lrc_from = NULL, lrc_to = NULL WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

pub fn forget_move(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM organize_moves WHERE id = ?1", [id])?;
    Ok(())
}

pub fn add_folder(conn: &Connection, run_id: i64, path: &str, kind: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO organize_folders (run_id, path, kind) VALUES (?1, ?2, ?3)",
        params![run_id, path, kind],
    )?;
    Ok(())
}

pub fn set_left(conn: &Connection, id: i64, left: &[Problem]) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE organize_runs SET left_in_place = ?2 WHERE id = ?1",
        params![
            id,
            serde_json::to_string(left).unwrap_or_else(|_| "[]".into())
        ],
    )?;
    Ok(())
}

/// Every download there now counts as seen (organizing new downloads was
/// just turned on: only later ones move).
pub fn mark_downloads_seen(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO organize_seen (track_id)
         SELECT id FROM tracks WHERE raw_metadata IS NOT NULL AND file_path IS NOT NULL",
        [],
    )?;
    Ok(())
}

pub fn mark_seen(conn: &Connection, ids: &[i64]) -> rusqlite::Result<()> {
    let mut st = conn.prepare("INSERT OR IGNORE INTO organize_seen (track_id) VALUES (?1)")?;
    for id in ids {
        st.execute([id])?;
    }
    Ok(())
}

/// Downloads organizing hasn't dealt with yet: they move once, as new
/// downloads, with whatever their details are by then.
pub fn unseen_downloads(conn: &Connection) -> rusqlite::Result<std::collections::HashSet<i64>> {
    let mut st = conn.prepare(
        "SELECT t.id FROM tracks t LEFT JOIN organize_seen s ON s.track_id = t.id
         WHERE t.raw_metadata IS NOT NULL AND t.file_path IS NOT NULL AND t.hidden = 0
           AND s.track_id IS NULL",
    )?;
    let rows = st.query_map([], |r| r.get(0))?;
    rows.collect()
}

/// A download whose release is still being looked up (it names the folder
/// and the number) is given this long before it moves without it.
const RELEASE_WAIT_SECS: u64 = 600;

/// Downloads not seen yet whose file hasn't changed for `settle_secs`
/// (their names and artists are done), oldest first.
pub fn new_downloads(conn: &Connection, settle_secs: u64) -> rusqlite::Result<Vec<i64>> {
    let mut st = conn.prepare(
        "SELECT t.id, t.file_path,
                t.source_url IS NOT NULL AND r.track_id IS NULL
         FROM tracks t
         LEFT JOIN organize_seen s ON s.track_id = t.id
         LEFT JOIN track_releases r ON r.track_id = t.id
         WHERE t.raw_metadata IS NOT NULL AND t.file_path IS NOT NULL AND t.hidden = 0
           AND s.track_id IS NULL
         ORDER BY t.id LIMIT 500",
    )?;
    let rows: Vec<(i64, String, bool)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let settled = |p: &str, wait: u64| {
        let p = if cfg!(windows) {
            p.to_string()
        } else {
            p.replace('\\', "/")
        };
        std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age.as_secs() >= wait)
    };
    let pending_credits: std::collections::HashSet<i64> = credits_pending(conn);
    Ok(rows
        .into_iter()
        .filter(|(id, p, unknown)| {
            let wait = if *unknown {
                settle_secs.max(RELEASE_WAIT_SECS)
            } else {
                settle_secs
            };
            settled(p, wait) && !pending_credits.contains(id)
        })
        .map(|(id, ..)| id)
        .collect())
}

/// Downloads the credits module hasn't checked in their current file yet
/// (when that module is on): wait for it, so its answer lands first.
fn credits_pending(conn: &Connection) -> std::collections::HashSet<i64> {
    let has: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'credit_checks')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if !has {
        return Default::default();
    }
    conn.prepare(
        "SELECT t.id FROM tracks t LEFT JOIN credit_checks c ON c.track_id = t.id
         WHERE t.raw_metadata IS NOT NULL AND t.file_path IS NOT NULL
           AND t.source IN ('youtube', 'soundcloud')
           AND (c.track_id IS NULL OR c.seen_file IS NOT t.file_path
                OR (c.state = 'failed' AND c.attempts < 3))",
    )
    .and_then(|mut st| st.query_map([], |r| r.get(0))?.collect())
    .unwrap_or_default()
}

pub fn finish_run(
    conn: &Connection,
    id: i64,
    moved: usize,
    failed: &[Problem],
    removed: usize,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE organize_runs SET finished_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
             moved = ?2, failed = ?3, folders_removed = ?4 WHERE id = ?1",
        params![
            id,
            moved as i64,
            serde_json::to_string(failed).unwrap_or_else(|_| "[]".into()),
            removed as i64
        ],
    )?;
    Ok(())
}

pub fn finish_undo(
    conn: &Connection,
    id: i64,
    back: usize,
    left: &[Problem],
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE organize_runs SET undone_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
             moved_back = ?2, undo_left = ?3 WHERE id = ?1",
        params![
            id,
            back as i64,
            serde_json::to_string(left).unwrap_or_else(|_| "[]".into())
        ],
    )?;
    Ok(())
}

/// Moves a crash may have cut short.
pub fn pending(conn: &Connection) -> rusqlite::Result<Vec<Move>> {
    query_moves(conn, "m.state = 'pending'", None)
}

/// Runs a crash stopped get their counts from what's on record.
pub fn close_unfinished(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE organize_runs SET finished_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
             moved = (SELECT COUNT(*) FROM organize_moves m WHERE m.run_id = organize_runs.id AND m.state = 'done')
         WHERE finished_at IS NULL",
        [],
    )?;
    Ok(())
}

/// The move that put the song's file where it is now, when a run called
/// `scope` made it.
pub fn latest_move(
    conn: &Connection,
    track_id: i64,
    scope: &str,
) -> rusqlite::Result<Option<(i64, Move)>> {
    let found: Option<(i64, i64)> = conn
        .query_row(
            "SELECT m.id, m.run_id FROM organize_moves m
             JOIN organize_runs r ON r.id = m.run_id
             JOIN tracks t ON t.id = m.track_id AND t.file_path = m.to_path
             WHERE m.track_id = ?1 AND r.scope = ?2 AND r.undone_at IS NULL AND m.state = 'done'
               AND m.id = (SELECT max(id) FROM organize_moves
                            WHERE track_id = ?1 AND state = 'done')",
            params![track_id, scope],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((id, run_id)) = found else {
        return Ok(None);
    };
    Ok(moves(conn, run_id)?
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| (run_id, m)))
}

/// Whether a run called `scope` ever moved the song and wasn't undone.
pub fn edit_moved(conn: &Connection, track_id: i64, scope: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM organize_moves m JOIN organize_runs r ON r.id = m.run_id
          WHERE m.track_id = ?1 AND r.scope = ?2 AND r.undone_at IS NULL AND m.state = 'done')",
        params![track_id, scope],
        |r| r.get(0),
    )
}

/// Whether some of the run's files are still where it moved them, and how
/// many went back.
pub fn still_moved(conn: &Connection, run_id: i64) -> rusqlite::Result<(bool, usize)> {
    conn.query_row(
        "SELECT COALESCE(SUM(state = 'done'), 0), COALESCE(SUM(state = 'undone'), 0)
           FROM organize_moves WHERE run_id = ?1",
        [run_id],
        |r| Ok((r.get::<_, i64>(0)? > 0, r.get::<_, i64>(1)? as usize)),
    )
}

/// Forgets a run that moved nothing.
pub fn forget_run(conn: &Connection, run_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM organize_runs WHERE id = ?1
            AND NOT EXISTS (SELECT 1 FROM organize_moves WHERE run_id = ?1)",
        [run_id],
    )?;
    Ok(())
}

pub fn moves(conn: &Connection, run_id: i64) -> rusqlite::Result<Vec<Move>> {
    query_moves(conn, "m.run_id = ?1", Some(run_id))
}

/// How many of the run's files a newer run, not undone yet, has moved again.
/// Songs gone from the library don't count: nothing can move them back.
pub fn moved_again(conn: &Connection, run_id: i64) -> rusqlite::Result<usize> {
    conn.query_row(
        "SELECT COUNT(DISTINCT m.track_id) FROM organize_moves m
         JOIN tracks t ON t.id = m.track_id
         JOIN organize_moves newer ON newer.track_id = m.track_id
              AND newer.run_id > m.run_id AND newer.state = 'done'
         JOIN organize_runs r ON r.id = newer.run_id AND r.undone_at IS NULL
         WHERE m.run_id = ?1 AND m.state = 'done'",
        [run_id],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n as usize)
}

fn query_moves(conn: &Connection, filter: &str, run: Option<i64>) -> rusqlite::Result<Vec<Move>> {
    let mut st = conn.prepare(&format!(
        "SELECT m.id, m.track_id, t.title, m.from_path, m.to_path, m.size, m.modified_ns,
                m.lrc_from, m.lrc_to, m.privacy_added, m.state
         FROM organize_moves m LEFT JOIN tracks t ON t.id = m.track_id
         WHERE {filter} ORDER BY m.id"
    ))?;
    let map = |r: &rusqlite::Row<'_>| {
        Ok(Move {
            id: r.get(0)?,
            track_id: r.get(1)?,
            title: r.get(2)?,
            from_path: r.get(3)?,
            to_path: r.get(4)?,
            size: r.get(5)?,
            modified_ns: r.get(6)?,
            lrc_from: r.get(7)?,
            lrc_to: r.get(8)?,
            privacy_added: r.get::<_, i64>(9)?,
            state: r.get(10)?,
        })
    };
    let rows = match run {
        Some(id) => st.query_map([id], map)?.collect(),
        None => st.query_map([], map)?.collect(),
    };
    rows
}

pub fn folders(conn: &Connection, run_id: i64) -> rusqlite::Result<Vec<Folder>> {
    let mut st =
        conn.prepare("SELECT path, kind FROM organize_folders WHERE run_id = ?1 ORDER BY id")?;
    let rows = st.query_map([run_id], |r| {
        Ok(Folder {
            path: r.get(0)?,
            kind: r.get(1)?,
        })
    })?;
    rows.collect()
}

const RUN_COLUMNS: &str = "id, started_at, finished_at, pattern, scope, moved, failed,
    folders_removed, undone_at, moved_back, undo_left, left_in_place";

fn run_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Run> {
    let list = |s: String| serde_json::from_str(&s).unwrap_or_default();
    Ok(Run {
        id: r.get(0)?,
        started_at: r.get(1)?,
        finished_at: r.get(2)?,
        pattern: r.get(3)?,
        scope: r.get(4)?,
        moved: r.get(5)?,
        failed: list(r.get(6)?),
        folders_removed: r.get(7)?,
        undone_at: r.get(8)?,
        moved_back: r.get(9)?,
        undo_left: list(r.get(10)?),
        left_in_place: list(r.get(11)?),
    })
}

pub fn run(conn: &Connection, id: i64) -> rusqlite::Result<Option<Run>> {
    conn.query_row(
        &format!("SELECT {RUN_COLUMNS} FROM organize_runs WHERE id = ?1"),
        [id],
        run_row,
    )
    .optional()
}

/// Newest first.
pub fn runs(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Run>> {
    let mut st = conn.prepare(&format!(
        "SELECT {RUN_COLUMNS} FROM organize_runs WHERE moved > 0 OR finished_at IS NULL OR left_in_place != '[]'
         ORDER BY id DESC LIMIT ?1"
    ))?;
    let rows = st.query_map([limit], run_row)?;
    rows.collect()
}
