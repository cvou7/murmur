//! The library check: songs whose file is missing. Only listed: nothing is
//! removed or deleted from here. Copies of a song are the `duplicates`
//! module's.

use rusqlite::Connection;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FileSong {
    pub track_id: i64,
    pub title: String,
    pub artist: Option<String>,
    pub path: String,
    pub duration: Option<f64>,
    pub format: Option<String>,
    pub size: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Report {
    pub missing: Vec<FileSong>,
}

pub fn report(conn: &Connection) -> rusqlite::Result<Report> {
    let mut st = conn.prepare(
        "SELECT t.id, t.title, t.artist, t.file_path, t.duration, t.format,
                NULLIF(f.size, -1)
         FROM tracks t JOIN library_files f ON f.track_id = t.id
         WHERE t.file_path IS NOT NULL AND t.hidden = 0 AND f.missing = 1
         ORDER BY t.title COLLATE NOCASE, t.id",
    )?;
    let missing = st
        .query_map([], |r| {
            Ok(FileSong {
                track_id: r.get(0)?,
                title: r.get(1)?,
                artist: r.get(2)?,
                path: r.get(3)?,
                duration: r.get(4)?,
                format: r.get(5)?,
                size: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Report { missing })
}
