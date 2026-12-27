//! Album pages kept on disk, so opening one again is instant, also after a
//! restart. A copy older than a day is still shown at once, and read from
//! the site again behind it.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use murmur_core::db::Database;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::pages::Release;

/// Older than this, a saved page is read from the site again.
pub const FRESH_FOR: Duration = Duration::from_secs(24 * 60 * 60);
/// Most pages kept; the longest unread from their sites go first.
const KEEP: i64 = 500;

#[derive(Serialize, Deserialize)]
pub struct Saved {
    pub release: Release,
    /// Songs still listed by their music video.
    pub videos: HashSet<String>,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The saved page and how old it is. One that can't be read counts as none.
pub fn get(db: &Database, key: &str) -> Option<(Saved, Duration)> {
    let row: Option<(String, i64)> = db
        .conn()
        .query_row(
            "SELECT body, saved_at FROM search_saved_pages WHERE key = ?1",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .unwrap_or_else(|e| {
            tracing::warn!("couldn't read a saved page: {e}");
            None
        });
    let (body, at) = row?;
    let saved = serde_json::from_str(&body).ok()?;
    Some((saved, Duration::from_secs((now() - at).max(0) as u64)))
}

/// Keeps a page. Library marks are left out: they're read per request.
pub fn put(db: &Database, key: &str, release: &Release, videos: &HashSet<String>) {
    let mut release = release.clone();
    for t in &mut release.tracks {
        t.library = None;
        t.possible = None;
    }
    let saved = Saved {
        release,
        videos: videos.clone(),
    };
    let Ok(body) = serde_json::to_string(&saved) else {
        return;
    };
    let conn = db.conn();
    let written = conn
        .execute(
            "INSERT OR REPLACE INTO search_saved_pages (key, body, saved_at) VALUES (?1, ?2, ?3)",
            params![key, body, now()],
        )
        .and_then(|_| {
            conn.execute(
                "DELETE FROM search_saved_pages WHERE key NOT IN
                 (SELECT key FROM search_saved_pages ORDER BY saved_at DESC LIMIT ?1)",
                [KEEP],
            )
        });
    if let Err(e) = written {
        tracing::warn!("couldn't save a page: {e}");
    }
}

/// Remembers how many songs a release has, for lists that say "10 of 17"
/// without opening it. Kept for every page shown, the partly read included.
pub fn note_count(db: &Database, key: &str, tracks: usize) {
    let written = db.conn().execute(
        "INSERT OR REPLACE INTO search_release_counts (key, tracks) VALUES (?1, ?2)",
        params![key, tracks as i64],
    );
    if let Err(e) = written {
        tracing::warn!("couldn't keep a release's song count: {e}");
    }
}

/// For each library song whose release has been opened: how many songs that
/// release has.
pub fn counts(db: &Database) -> rusqlite::Result<HashMap<i64, i64>> {
    let conn = db.conn();
    let mut stmt = conn.prepare(
        "SELECT t.id, c.tracks FROM tracks t
           JOIN track_releases r ON r.track_id = t.id
            AND (t.source = r.site OR lower(trim(r.title)) = lower(trim(t.album)))
           JOIN search_release_counts c ON c.key =
                CASE r.site WHEN 'youtube' THEN 'Youtube:' ELSE 'Soundcloud:' END || r.release_id",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}
