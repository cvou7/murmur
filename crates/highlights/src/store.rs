//! The marks, one row per song, and the two switches.

use murmur_core::db::Migration;
use murmur_core::settings;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "highlights",
    sql: "
    CREATE TABLE highlights (
        track_id INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        -- [[start, end], ..] in seconds, in order.
        parts    TEXT NOT NULL
    );
",
}];

const KEY: &str = "highlights.settings";

/// The shortest stretch that counts as a part, in seconds.
pub const SHORTEST: f64 = 2.0;
/// The most parts one song may have.
pub const MOST: usize = 20;
/// No song is longer than this.
const LONGEST_SONG: f64 = 86_400.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Jump to the marked parts when a song plays.
    pub skip: bool,
    /// Play on after the last part, instead of going to the next song.
    pub keep_playing: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            skip: true,
            keep_playing: false,
        }
    }
}

pub fn settings(conn: &Connection) -> rusqlite::Result<Settings> {
    Ok(settings::get(conn, KEY)?.unwrap_or_default())
}

pub fn set_settings(conn: &Connection, s: &Settings) -> rusqlite::Result<()> {
    settings::set(conn, KEY, s)
}

/// Sorted, overlapping or touching ones joined, too short ones dropped.
/// `None` when a number makes no sense.
pub fn tidy(parts: &[(f64, f64)]) -> Option<Vec<(f64, f64)>> {
    let sane = |v: f64| v.is_finite() && (0.0..=LONGEST_SONG).contains(&v);
    if !parts.iter().all(|&(a, b)| sane(a) && sane(b)) {
        return None;
    }
    let mut sorted: Vec<(f64, f64)> = parts.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (a, b) in sorted {
        if b <= a {
            continue;
        }
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out.retain(|(a, b)| b - a >= SHORTEST);
    Some(out)
}

pub fn get(conn: &Connection, track_id: i64) -> rusqlite::Result<Vec<(f64, f64)>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT parts FROM highlights WHERE track_id = ?1",
            [track_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

/// Saves a song's parts (already tidy); none forgets the song.
pub fn set(conn: &Connection, track_id: i64, parts: &[(f64, f64)]) -> rusqlite::Result<()> {
    if parts.is_empty() {
        conn.execute("DELETE FROM highlights WHERE track_id = ?1", [track_id])?;
        return Ok(());
    }
    let json = serde_json::to_string(parts).expect("numbers serialize");
    conn.execute(
        "INSERT INTO highlights (track_id, parts) VALUES (?1, ?2)
         ON CONFLICT (track_id) DO UPDATE SET parts = ?2",
        params![track_id, json],
    )?;
    Ok(())
}

pub fn count(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM highlights", [], |r| r.get(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_sorted_joined_and_checked() {
        assert_eq!(
            tidy(&[(60.0, 90.0), (10.0, 30.0), (25.0, 40.0), (50.0, 51.0)]),
            Some(vec![(10.0, 40.0), (60.0, 90.0)])
        );
        assert_eq!(tidy(&[(30.0, 10.0)]), Some(vec![]));
        assert_eq!(tidy(&[(f64::NAN, 10.0)]), None);
        assert_eq!(tidy(&[(-1.0, 10.0)]), None);
    }
}
