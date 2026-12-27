//! The `download_jobs` table.

use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "create download_jobs",
        sql: "
        CREATE TABLE download_jobs (
            id               INTEGER PRIMARY KEY,
            url              TEXT NOT NULL,
            status           TEXT NOT NULL
                             CHECK (status IN ('queued', 'downloading', 'done', 'failed')),
            stage            TEXT,
            progress         REAL,
            downloaded_bytes INTEGER,
            total_bytes      INTEGER,
            speed            REAL,
            eta              INTEGER,
            title            TEXT,
            source           TEXT,
            source_id        TEXT,
            track_id         INTEGER REFERENCES tracks (id),
            duplicate        INTEGER NOT NULL DEFAULT 0,
            error            TEXT,
            attempts         INTEGER NOT NULL DEFAULT 0,
            created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
            updated_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
            finished_at      TEXT
        );
        CREATE INDEX download_jobs_status ON download_jobs (status);
        CREATE INDEX download_jobs_url ON download_jobs (url);
    ",
    },
    Migration {
        version: 2,
        name: "what cleaning did to a download's names",
        sql: "ALTER TABLE download_jobs ADD COLUMN names TEXT;",
    },
    // A job pointing at a song stopped that song from being removed from the
    // library ("FOREIGN KEY constraint failed"). The link now just clears.
    Migration {
        version: 3,
        name: "let a removed song go without a failing download job",
        sql: "
        CREATE TABLE download_jobs_new (
            id               INTEGER PRIMARY KEY,
            url              TEXT NOT NULL,
            status           TEXT NOT NULL
                             CHECK (status IN ('queued', 'downloading', 'done', 'failed')),
            stage            TEXT,
            progress         REAL,
            downloaded_bytes INTEGER,
            total_bytes      INTEGER,
            speed            REAL,
            eta              INTEGER,
            title            TEXT,
            source           TEXT,
            source_id        TEXT,
            track_id         INTEGER REFERENCES tracks (id) ON DELETE SET NULL,
            duplicate        INTEGER NOT NULL DEFAULT 0,
            error            TEXT,
            attempts         INTEGER NOT NULL DEFAULT 0,
            created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
            updated_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
            finished_at      TEXT,
            names            TEXT
        );
        INSERT INTO download_jobs_new
            (id, url, status, stage, progress, downloaded_bytes, total_bytes, speed, eta, title,
             source, source_id, track_id, duplicate, error, attempts, created_at, updated_at,
             finished_at, names)
        SELECT id, url, status, stage, progress, downloaded_bytes, total_bytes, speed, eta, title,
             source, source_id, track_id, duplicate, error, attempts, created_at, updated_at,
             finished_at, names
        FROM download_jobs;
        DROP TABLE download_jobs;
        ALTER TABLE download_jobs_new RENAME TO download_jobs;
        CREATE INDEX download_jobs_status ON download_jobs (status);
        CREATE INDEX download_jobs_url ON download_jobs (url);
    ",
    },
    Migration {
        version: 4,
        name: "where an age-restricted song's copy came from",
        sql: "ALTER TABLE download_jobs ADD COLUMN copy_from TEXT;",
    },
];

/// A restart while a job runs puts it back in the queue (yt-dlp picks up its
/// partial file). After this many tries it is marked failed instead.
pub const MAX_ATTEMPTS: i64 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Queued,
    Downloading,
    Done,
    Failed,
}

impl Status {
    fn parse(s: &str) -> Status {
        match s {
            "queued" => Status::Queued,
            "downloading" => Status::Downloading,
            "done" => Status::Done,
            _ => Status::Failed,
        }
    }
}

/// What a downloading job is doing right now.
pub mod stage {
    pub const FETCHING_INFO: &str = "fetching_info";
    pub const WAITING: &str = "waiting_for_same_song";
    pub const DOWNLOADING: &str = "downloading";
    pub const PROCESSING: &str = "processing";
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Job {
    pub id: i64,
    pub url: String,
    pub status: Status,
    pub stage: Option<String>,
    /// 0.0 to 1.0, or null when the size isn't known yet.
    pub progress: Option<f64>,
    pub downloaded_bytes: Option<i64>,
    pub total_bytes: Option<i64>,
    /// Bytes per second.
    pub speed: Option<f64>,
    /// Seconds left.
    pub eta: Option<i64>,
    pub title: Option<String>,
    pub source: Option<String>,
    pub source_id: Option<String>,
    pub track_id: Option<i64>,
    /// True when the song was already in the library and nothing was downloaded.
    pub duplicate: bool,
    /// yt-dlp's error message when the job failed.
    pub error: Option<String>,
    pub attempts: i64,
    pub created_at: String,
    pub updated_at: String,
    pub finished_at: Option<String>,
    /// What cleaning did to the song's names, when it changed anything or
    /// has a suggestion.
    pub names: Option<crate::cleanup::NameChanges>,
    /// The song is age-restricted on YouTube: the site its copy came from.
    pub copy_from: Option<String>,
}

const COLUMNS: &str = "id, url, status, stage, progress, downloaded_bytes, total_bytes, speed, eta,
    title, source, source_id, track_id, duplicate, error, attempts, created_at, updated_at, finished_at,
    names, copy_from";

fn from_row(r: &Row<'_>) -> rusqlite::Result<Job> {
    Ok(Job {
        id: r.get(0)?,
        url: r.get(1)?,
        status: Status::parse(&r.get::<_, String>(2)?),
        stage: r.get(3)?,
        progress: r.get(4)?,
        downloaded_bytes: r.get(5)?,
        total_bytes: r.get(6)?,
        speed: r.get(7)?,
        eta: r.get(8)?,
        title: r.get(9)?,
        source: r.get(10)?,
        source_id: r.get(11)?,
        track_id: r.get(12)?,
        duplicate: r.get(13)?,
        error: r.get(14)?,
        attempts: r.get(15)?,
        created_at: r.get(16)?,
        updated_at: r.get(17)?,
        finished_at: r.get(18)?,
        names: r
            .get::<_, Option<String>>(19)?
            .and_then(|s| serde_json::from_str(&s).ok()),
        copy_from: r.get(20)?,
    })
}

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ', 'now')";

pub fn get(conn: &Connection, id: i64) -> rusqlite::Result<Option<Job>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM download_jobs WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()
}

fn must_get(conn: &Connection, id: i64) -> rusqlite::Result<Job> {
    get(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)
}

pub fn list(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Job>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM download_jobs ORDER BY id DESC LIMIT ?1"
    ))?;
    let rows = stmt.query_map([limit], from_row)?;
    rows.collect()
}

pub fn create(conn: &Connection, url: &str) -> rusqlite::Result<Job> {
    conn.execute(
        "INSERT INTO download_jobs (url, status) VALUES (?1, 'queued')",
        [url],
    )?;
    must_get(conn, conn.last_insert_rowid())
}

/// A job for the same cleaned URL that is still queued or running.
pub fn active_for_url(conn: &Connection, url: &str) -> rusqlite::Result<Option<Job>> {
    conn.query_row(
        &format!(
            "SELECT {COLUMNS} FROM download_jobs
             WHERE url = ?1 AND status IN ('queued', 'downloading') ORDER BY id LIMIT 1"
        ),
        [url],
        from_row,
    )
    .optional()
}

/// An earlier running job that resolved to the same song (another URL form of it).
pub fn earlier_active_for_source(
    conn: &Connection,
    id: i64,
    source: &str,
    source_id: &str,
) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "SELECT id FROM download_jobs
         WHERE source = ?1 AND source_id = ?2 AND status = 'downloading' AND id < ?3
         ORDER BY id LIMIT 1",
        params![source, source_id, id],
        |r| r.get(0),
    )
    .optional()
}

/// Takes the oldest queued job and marks it downloading.
pub fn claim_next(conn: &Connection) -> rusqlite::Result<Option<Job>> {
    let id: Option<i64> = conn
        .query_row(
            &format!(
                "UPDATE download_jobs
                 SET status = 'downloading', stage = '{}', attempts = attempts + 1, error = NULL, copy_from = NULL,
                     updated_at = {NOW}
                 WHERE id = (SELECT id FROM download_jobs WHERE status = 'queued' ORDER BY id LIMIT 1)
                 RETURNING id",
                stage::FETCHING_INFO
            ),
            [],
            |r| r.get(0),
        )
        .optional()?;
    id.map(|id| must_get(conn, id)).transpose()
}

pub fn set_stage(conn: &Connection, id: i64, stage: &str) -> rusqlite::Result<Job> {
    conn.execute(
        &format!("UPDATE download_jobs SET stage = ?2, updated_at = {NOW} WHERE id = ?1"),
        params![id, stage],
    )?;
    must_get(conn, id)
}

pub fn set_info(
    conn: &Connection,
    id: i64,
    source: &str,
    source_id: &str,
    title: &str,
) -> rusqlite::Result<Job> {
    conn.execute(
        &format!(
            "UPDATE download_jobs SET source = ?2, source_id = ?3, title = ?4, updated_at = {NOW}
             WHERE id = ?1"
        ),
        params![id, source, source_id, title],
    )?;
    must_get(conn, id)
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    pub downloaded_bytes: Option<i64>,
    pub total_bytes: Option<i64>,
    pub speed: Option<f64>,
    pub eta: Option<i64>,
}

impl Progress {
    pub fn fraction(&self) -> Option<f64> {
        match (self.downloaded_bytes, self.total_bytes) {
            (Some(d), Some(t)) if t > 0 => Some((d as f64 / t as f64).clamp(0.0, 1.0)),
            _ => None,
        }
    }
}

pub fn set_progress(conn: &Connection, id: i64, p: &Progress) -> rusqlite::Result<Job> {
    conn.execute(
        &format!(
            "UPDATE download_jobs
             SET stage = '{}', progress = ?2, downloaded_bytes = ?3, total_bytes = ?4,
                 speed = ?5, eta = ?6, updated_at = {NOW}
             WHERE id = ?1",
            stage::DOWNLOADING
        ),
        params![
            id,
            p.fraction(),
            p.downloaded_bytes,
            p.total_bytes,
            p.speed,
            p.eta
        ],
    )?;
    must_get(conn, id)
}

pub fn finish(conn: &Connection, id: i64, track_id: i64, duplicate: bool) -> rusqlite::Result<Job> {
    conn.execute(
        &format!(
            "UPDATE download_jobs
             SET status = 'done', stage = NULL, track_id = ?2, duplicate = ?3, error = NULL,
                 progress = CASE WHEN ?3 THEN progress ELSE 1.0 END,
                 downloaded_bytes = CASE WHEN ?3 THEN downloaded_bytes ELSE COALESCE(total_bytes, downloaded_bytes) END,
                 speed = NULL, eta = NULL,
                 updated_at = {NOW}, finished_at = {NOW}
             WHERE id = ?1"
        ),
        params![id, track_id, duplicate],
    )?;
    must_get(conn, id)
}

/// Notes that the audio comes from a copy on another site.
pub fn set_copy_from(conn: &Connection, id: i64, place: &str) -> rusqlite::Result<Job> {
    conn.execute(
        &format!("UPDATE download_jobs SET copy_from = ?2, updated_at = {NOW} WHERE id = ?1"),
        params![id, place],
    )?;
    must_get(conn, id)
}

/// Saves what cleaning did to the song's names.
pub fn set_names(
    conn: &Connection,
    id: i64,
    names: Option<&crate::cleanup::NameChanges>,
) -> rusqlite::Result<Job> {
    let json = names.map(|n| serde_json::to_string(n).expect("serializable"));
    conn.execute(
        &format!("UPDATE download_jobs SET names = ?2, updated_at = {NOW} WHERE id = ?1"),
        params![id, json],
    )?;
    must_get(conn, id)
}

pub fn fail(conn: &Connection, id: i64, error: &str) -> rusqlite::Result<Job> {
    conn.execute(
        &format!(
            "UPDATE download_jobs
             SET status = 'failed', stage = NULL, error = ?2, speed = NULL, eta = NULL,
                 updated_at = {NOW}, finished_at = {NOW}
             WHERE id = ?1"
        ),
        params![id, error],
    )?;
    must_get(conn, id)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Recovered {
    pub requeued: usize,
    pub failed: usize,
}

/// Run on start: nothing can be downloading before the workers start, so any
/// `downloading` job was cut off by a restart or crash. Put it back in the
/// queue, or fail it if it has already been tried [`MAX_ATTEMPTS`] times.
pub fn recover_interrupted(conn: &Connection) -> rusqlite::Result<Recovered> {
    let failed = conn.execute(
        &format!(
            "UPDATE download_jobs
             SET status = 'failed', stage = NULL, speed = NULL, eta = NULL,
                 error = 'Interrupted by a restart ' || attempts || ' times; gave up.',
                 updated_at = {NOW}, finished_at = {NOW}
             WHERE status = 'downloading' AND attempts >= ?1"
        ),
        [MAX_ATTEMPTS],
    )?;
    let requeued = conn.execute(
        &format!(
            "UPDATE download_jobs
             SET status = 'queued', stage = NULL, speed = NULL, eta = NULL, updated_at = {NOW}
             WHERE status = 'downloading'"
        ),
        [],
    )?;
    Ok(Recovered { requeued, failed })
}

#[cfg(test)]
mod tests {
    use super::*;
    use murmur_core::Database;

    fn db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.migrate("downloads", MIGRATIONS).unwrap();
        db
    }

    #[test]
    fn claim_takes_oldest_queued_job_once() {
        let db = db();
        let c = db.conn();
        let a = create(&c, "https://a").unwrap();
        let _b = create(&c, "https://b").unwrap();
        let claimed = claim_next(&c).unwrap().unwrap();
        assert_eq!(claimed.id, a.id);
        assert_eq!(claimed.status, Status::Downloading);
        assert_eq!(claimed.attempts, 1);
        assert_eq!(claim_next(&c).unwrap().unwrap().url, "https://b");
        assert!(claim_next(&c).unwrap().is_none());
    }

    #[test]
    fn a_song_with_a_finished_job_can_still_be_removed() {
        let db = db();
        let c = db.conn();
        let job = create(&c, "https://a").unwrap();
        let (t, _) = murmur_core::tracks::insert_or_get(
            &c,
            &murmur_core::tracks::NewTrack {
                source: "x".into(),
                title: "t".into(),
                ..Default::default()
            },
        )
        .unwrap();
        finish(&c, job.id, t.id, false).unwrap();
        murmur_core::tracks::remove_streaming(&c, t.id).unwrap();
        let j = get(&c, job.id).unwrap().unwrap();
        assert_eq!(j.track_id, None);
        assert_eq!(j.status, Status::Done);
    }

    #[test]
    fn interrupted_jobs_are_requeued_then_failed() {
        let db = db();
        let c = db.conn();
        let job = create(&c, "https://a").unwrap();
        let done = create(&c, "https://done").unwrap();
        let queued = create(&c, "https://queued").unwrap();

        // `done` finishes normally; `job` is running when the "restart" happens.
        claim_next(&c).unwrap();
        claim_next(&c).unwrap();
        // The track row is irrelevant here; point at a real one to satisfy the FK.
        let (t, _) = murmur_core::tracks::insert_or_get(
            &c,
            &murmur_core::tracks::NewTrack {
                source: "x".into(),
                title: "t".into(),
                ..Default::default()
            },
        )
        .unwrap();
        finish(&c, done.id, t.id, false).unwrap();

        for attempt in 1..MAX_ATTEMPTS {
            let r = recover_interrupted(&c).unwrap();
            assert_eq!(
                r,
                Recovered {
                    requeued: 1,
                    failed: 0
                },
                "attempt {attempt}"
            );
            let j = get(&c, job.id).unwrap().unwrap();
            assert_eq!(j.status, Status::Queued);
            // Claim it again (oldest queued first), as a worker would after the restart.
            assert_eq!(claim_next(&c).unwrap().unwrap().id, job.id);
        }
        let r = recover_interrupted(&c).unwrap();
        assert_eq!(
            r,
            Recovered {
                requeued: 0,
                failed: 1
            }
        );
        let j = get(&c, job.id).unwrap().unwrap();
        assert_eq!(j.status, Status::Failed);
        assert!(j
            .error
            .unwrap()
            .contains("Interrupted by a restart 3 times"));

        // Finished and never-started jobs are left alone.
        assert_eq!(get(&c, done.id).unwrap().unwrap().status, Status::Done);
        assert_eq!(get(&c, queued.id).unwrap().unwrap().status, Status::Queued);
        // Nothing is left "downloading".
        let running: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM download_jobs WHERE status='downloading'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(running, 0);
    }
}
