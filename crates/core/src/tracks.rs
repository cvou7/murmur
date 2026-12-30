//! The `tracks` table: one row per song in the library, shared by every module.
//!
//! `(source, source_id)` is the download archive key. YouTube and YouTube Music
//! share video IDs, so both are stored with source `youtube`.
//!
//! A track with no `file_path` is a streaming-only library entry: it was added
//! from search and plays from its `source_url` until it's downloaded, which
//! fills in the file on the same row.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

use crate::db::Migration;

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "create tracks",
        sql: "
        CREATE TABLE tracks (
            id           INTEGER PRIMARY KEY,
            source       TEXT NOT NULL,
            source_id    TEXT,
            source_url   TEXT,
            title        TEXT NOT NULL,
            artist       TEXT,
            file_path    TEXT,
            format       TEXT,
            raw_metadata TEXT,
            added_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
            UNIQUE (source, source_id)
        );
        CREATE INDEX tracks_source_url ON tracks (source_url);
    ",
    },
    Migration {
        version: 2,
        name: "streaming entries keep album, length and cover",
        sql: "
        ALTER TABLE tracks ADD COLUMN album TEXT;
        ALTER TABLE tracks ADD COLUMN duration REAL;
        ALTER TABLE tracks ADD COLUMN cover_url TEXT;
    ",
    },
    Migration {
        version: 3,
        name: "files found by path; other links to the same song",
        sql: "
        CREATE INDEX tracks_file_path ON tracks (file_path);
        -- A song on a site that the user confirmed is a song already in the
        -- library (a possible match they said is the same song).
        CREATE TABLE track_links (
            id         INTEGER PRIMARY KEY,
            track_id   INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
            source     TEXT NOT NULL,
            source_id  TEXT,
            source_url TEXT,
            UNIQUE (source, source_id)
        );
        CREATE INDEX track_links_url ON track_links (source_url);
    ",
    },
    Migration {
        version: 4,
        name: "songs hidden with a library folder taken off the list",
        sql: "
        -- 1 while the song's library folder is off the list and the user
        -- chose to hide its songs. The file and everything Murmur
        -- knows about the song stay; adding the folder back shows it again.
        ALTER TABLE tracks ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;
    ",
    },
    Migration {
        version: 5,
        name: "downloaded songs keep their site's picture",
        sql: "
        -- Downloads used to keep the site's picture only inside the file, so
        -- a song whose file was deleted lost it. The download's own metadata
        -- still names it: keep it with the song.
        UPDATE tracks
           SET cover_url = json_extract(raw_metadata, '$.thumbnail')
         WHERE cover_url IS NULL
           AND raw_metadata IS NOT NULL
           AND json_valid(raw_metadata)
           AND json_extract(raw_metadata, '$.thumbnail') LIKE 'https://%';
    ",
    },
    Migration {
        version: 6,
        name: "the year each song came out",
        sql: "
        -- When a song came out, for the Year column: from the
        -- file's date tag, or what the site said when it was added. A row
        -- with no year means the file was read and says none, so it isn't
        -- read again. Downloads' own metadata is read on the fly instead.
        CREATE TABLE track_years (
            track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
            year INTEGER
        );
    ",
    },
    Migration {
        version: 7,
        name: "release dates as precise as known",
        sql: "
        -- The release date as precisely as it's known:
        -- '2024', '2024-05' or '2024-05-16'. From the file's date tag, or
        -- what the site said when the song was added. A row with no date
        -- means the file was read and says none. track_years stays as a
        -- fallback for years kept before this.
        CREATE TABLE track_dates (
            track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
            released TEXT
        );
    ",
    },
    Migration {
        version: 8,
        name: "the release each song is on, as its site says",
        sql: "
        -- The album, EP or single a song is on, read from the song's own
        -- page on its site (never guessed). `site` and
        -- `release_id` say where that release's page is; `kind` is the
        -- site's own type ('album', 'ep', 'single'), empty when the site
        -- doesn't say. A row with no release means the site was asked and
        -- names none; `checked_at` says when, so it's asked again later.
        CREATE TABLE track_releases (
            track_id   INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
            site       TEXT,
            release_id TEXT,
            title      TEXT,
            kind       TEXT,
            checked_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
        );
        -- Songs downloaded before songs kept an album: the download's own
        -- metadata names it (YouTube Music's songs carry their album).
        UPDATE tracks
           SET album = trim(json_extract(raw_metadata, '$.album'))
         WHERE (album IS NULL OR trim(album) = '')
           AND raw_metadata IS NOT NULL
           AND json_valid(raw_metadata)
           AND trim(coalesce(json_extract(raw_metadata, '$.album'), '')) <> '';
    ",
    },
    Migration {
        version: 9,
        name: "release lookups read release dates too",
        sql: "
        -- The release lookup now also keeps when a song came out, from its
        -- own site. Songs looked up before are asked
        -- again; albums they already have are never changed.
        DELETE FROM track_releases;
    ",
    },
    Migration {
        version: 10,
        name: "release lookups read YouTube's full release dates",
        sql: "
        -- YouTube songs' full release date comes from their description now,
        -- not just the album's year: ask again once.
        DELETE FROM track_releases;
    ",
    },
    Migration {
        version: 11,
        name: "ask again for songs YouTube held back",
        sql: "
        -- YouTube hid some songs' descriptions behind its bot check, so they
        -- got only a year, and music videos found no album: ask again.
        DELETE FROM track_releases
         WHERE site IS NULL
            OR track_id IN (SELECT track_id FROM track_dates WHERE length(released) = 4);
    ",
    },
    Migration {
        version: 12,
        name: "ask again for songs on a release with other artists",
        sql: "
        -- A music video on an album whose other song you have under a
        -- different artist line (a feature) is now found: ask again.
        DELETE FROM track_releases WHERE site IS NULL;
    ",
    },
    Migration {
        version: 13,
        name: "details the owner took with Look up metadata",
        sql: "
        -- What the user took from a source with Look up metadata
        --  that has no other home: the release type and the cover the
        -- app shows. `date_taken` is 1 when the release date came from
        -- there too, so background lookups leave it alone.
        CREATE TABLE track_chosen (
            track_id   INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
            kind       TEXT,
            cover_url  TEXT,
            date_taken INTEGER NOT NULL DEFAULT 0
        );
    ",
    },
    Migration {
        version: 14,
        name: "what each song's source was like when last looked at",
        sql: "
        -- Whether a song's own link still leads to it. The
        -- facts are about `source_url`: a song moved to another link starts
        -- over. `gone_since` is set while the source doesn't have the song.
        -- `title` and `author` are the source's own words when last looked
        -- at; `new_title`/`new_author` are set when they changed since and
        -- the user hasn't looked at that yet.
        CREATE TABLE track_sources (
            track_id   INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
            source_url TEXT NOT NULL,
            gone_since TEXT,
            gone_note  TEXT,
            title      TEXT,
            author     TEXT,
            new_title  TEXT,
            new_author TEXT,
            checked_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
        );
    ",
    },
    Migration {
        version: 15,
        name: "songs whose details the user changed",
        sql: "
        -- See song_edits.rs. Songs whose details the user changed (or put
        -- back) since auto-organize last looked.
        CREATE TABLE song_edits (
            track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
            at       INTEGER NOT NULL,
            edits    INTEGER NOT NULL DEFAULT 0,
            undone   INTEGER NOT NULL DEFAULT 0,
            tries    INTEGER NOT NULL DEFAULT 0
        );
        -- Artists the user gave a song, and the file's album artist that
        -- they stand above (empty: none).
        CREATE TABLE artist_picks (
            track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
            line     TEXT NOT NULL,
            first    TEXT NOT NULL,
            over     TEXT NOT NULL DEFAULT '',
            PRIMARY KEY (track_id, line)
        );
    ",
    },
    Migration {
        version: 16,
        name: "a song's place on its release",
        sql: "
        -- From the release's own track list: the song's number on it (none
        -- when the list doesn't have the song) and how many songs it has
        -- (none until the list was read).
        ALTER TABLE track_releases ADD COLUMN track_number INTEGER;
        ALTER TABLE track_releases ADD COLUMN track_count INTEGER;
    ",
    },
];

/// A year that can be right: none before 1900 or after 2200.
fn plausible(y: i64) -> Option<i32> {
    (1900..=2200).contains(&y).then_some(y as i32)
}

/// Keeps the year a song came out (`None`: looked, there's none).
pub fn set_year(conn: &Connection, track_id: i64, year: Option<i32>) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO track_years (track_id, year) VALUES (?1, ?2)
         ON CONFLICT(track_id) DO UPDATE SET year = excluded.year",
        params![track_id, year.and_then(|y| plausible(i64::from(y)))],
    )?;
    Ok(())
}

/// A release date as precisely as it's known: "2024", "2024-05" or
/// "2024-05-16" (also read from "20240516", yt-dlp's form). Anything else,
/// or a year before 1900 or after 2200, is no date.
pub fn tidy_date(s: &str) -> Option<String> {
    let s = s.trim();
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    let shape_ok = s
        .chars()
        .all(|c| c.is_ascii_digit() || c == '-' || c == '/' || c == '.');
    if !shape_ok {
        return None;
    }
    let num = |a: usize, b: usize| digits.get(a..b).and_then(|x| x.parse::<i64>().ok());
    let year = plausible(num(0, 4)?)?;
    match digits.len() {
        4 => Some(format!("{year:04}")),
        6 => {
            let m = num(4, 6).filter(|m| (1..=12).contains(m))?;
            Some(format!("{year:04}-{m:02}"))
        }
        8 => {
            let m = num(4, 6).filter(|m| (1..=12).contains(m))?;
            let d = num(6, 8).filter(|d| (1..=31).contains(d))?;
            Some(format!("{year:04}-{m:02}-{d:02}"))
        }
        _ => None,
    }
}

/// Keeps a song's release date (`None`: looked, there's none), as precise
/// as it came: the file's date tag, or what the site said when it was added.
pub fn set_released(
    conn: &Connection,
    track_id: i64,
    released: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO track_dates (track_id, released) VALUES (?1, ?2)
         ON CONFLICT(track_id) DO UPDATE SET released = excluded.released",
        params![track_id, released.and_then(tidy_date)],
    )?;
    Ok(())
}

/// Every library song's release date, as precisely as known (
/// the closest date given): the one kept (file tag or the site
/// at add time), else the download's own metadata (release date, release
/// year), else a year kept before dates were (migration 6), else the
/// upload date.
pub fn release_dates(conn: &Connection) -> rusqlite::Result<HashMap<i64, String>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, d.released, y.year,
                CASE WHEN t.raw_metadata IS NOT NULL AND json_valid(t.raw_metadata)
                     THEN CAST(json_extract(t.raw_metadata, '$.release_date') AS TEXT) END,
                CASE WHEN t.raw_metadata IS NOT NULL AND json_valid(t.raw_metadata)
                     THEN CAST(json_extract(t.raw_metadata, '$.release_year') AS TEXT) END,
                CASE WHEN t.raw_metadata IS NOT NULL AND json_valid(t.raw_metadata)
                     THEN CAST(json_extract(t.raw_metadata, '$.upload_date') AS TEXT) END
           FROM tracks t
           LEFT JOIN track_dates d ON d.track_id = t.id
           LEFT JOIN track_years y ON y.track_id = t.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<i64>>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, Option<String>>(5)?,
        ))
    })?;
    let mut out = HashMap::new();
    for row in rows {
        let (id, kept, old_year, meta_date, meta_year, upload) = row?;
        let date = kept
            .as_deref()
            .and_then(tidy_date)
            .or_else(|| meta_date.as_deref().and_then(tidy_date))
            .or_else(|| meta_year.as_deref().and_then(tidy_date))
            .or_else(|| old_year.and_then(plausible).map(|y| format!("{y:04}")))
            .or_else(|| upload.as_deref().and_then(tidy_date));
        if let Some(d) = date {
            out.insert(id, d);
        }
    }
    // A release has one date: a song known only by its year takes the full
    // date that the same release's other songs carry (their downloads say
    // it, the site's album page only gives the year), when they agree.
    let mut stmt = conn.prepare(
        "SELECT track_id, site || char(31) || release_id FROM track_releases
          WHERE release_id IS NOT NULL",
    )?;
    let on: Vec<(i64, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut precise: HashMap<&str, std::collections::HashSet<&str>> = HashMap::new();
    for (id, rel) in &on {
        if let Some(d) = out.get(id).filter(|d| d.len() > 4) {
            precise.entry(rel.as_str()).or_default().insert(d.as_str());
        }
    }
    let mut better: Vec<(i64, String)> = Vec::new();
    for (id, rel) in &on {
        let Some(year) = out.get(id).filter(|d| d.len() == 4) else {
            continue;
        };
        if let Some(ds) = precise.get(rel.as_str()).filter(|ds| ds.len() == 1) {
            let d = *ds.iter().next().expect("one date");
            if d.starts_with(year.as_str()) {
                better.push((*id, d.to_string()));
            }
        }
    }
    out.extend(better);
    Ok(out)
}

/// Songs with a file whose date tag hasn't been read yet (at most `limit`).
pub fn files_without_date(conn: &Connection, limit: usize) -> rusqlite::Result<Vec<(i64, String)>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.file_path FROM tracks t
          WHERE t.file_path IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM track_dates d WHERE d.track_id = t.id)
          LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Track {
    pub id: i64,
    pub source: String,
    pub source_id: Option<String>,
    pub source_url: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub file_path: Option<String>,
    pub format: Option<String>,
    pub added_at: String,
    pub album: Option<String>,
    /// Seconds, when known.
    pub duration: Option<f64>,
    /// The cover on the source site (https). Tracks with a file use the
    /// cover embedded in it instead.
    pub cover_url: Option<String>,
    /// The song has a file path, but nothing is there anymore (deleted,
    /// moved, drive unplugged). It counts as not downloaded: it streams from
    /// its link and can be downloaded again. Checked each time it's read.
    pub file_missing: bool,
    /// The type of release the song is on, as its site says: `album`, `ep`
    /// or `single`. Empty when that isn't known.
    pub release_kind: Option<String>,
    /// The page of that release on its site, for "the whole release" from a
    /// library album page. Empty when that isn't known.
    pub release_page: Option<ReleaseLink>,
    /// The song's source doesn't have it any more, and there's no file here
    /// to play instead. Lists show it dimmed.
    pub source_gone: bool,
}

/// A release's page on a site: `youtube` or `soundcloud`, and its ID there.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ReleaseLink {
    pub site: String,
    pub id: String,
}

/// Keeps a site's picture found for a song's link (SoundCloud's lists carry
/// none, so it's looked up later) on every library song with that link and no
/// picture yet, so it's known from then on. Returns how many songs got it.
pub fn save_found_cover(
    conn: &Connection,
    source_url: &str,
    cover: &str,
) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE tracks SET cover_url = ?2 WHERE source_url = ?1 AND cover_url IS NULL",
        params![source_url, cover],
    )
}

/// Whether a saved file path points at a file that isn't there.
pub fn is_missing(file_path: Option<&str>) -> bool {
    file_path.is_some_and(|p| !std::path::Path::new(p).is_file())
}

#[derive(Debug, Clone, Default)]
pub struct NewTrack {
    pub source: String,
    pub source_id: Option<String>,
    pub source_url: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub file_path: Option<String>,
    pub format: Option<String>,
    /// Raw metadata from the source, kept so it can be reprocessed later.
    pub raw_metadata: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    pub cover_url: Option<String>,
}

const COLUMNS: &str = "id, source, source_id, source_url, title, artist, file_path, format, added_at, album, duration, cover_url,
    COALESCE((SELECT c.kind FROM track_chosen c WHERE c.track_id = tracks.id),
     (SELECT r.kind FROM track_releases r
      WHERE r.track_id = tracks.id
        AND (tracks.source = r.site OR lower(trim(r.title)) = lower(trim(tracks.album))))),
    (SELECT r.site || char(31) || r.release_id FROM track_releases r
      WHERE r.track_id = tracks.id
        AND (tracks.source = r.site OR lower(trim(r.title)) = lower(trim(tracks.album)))),
    EXISTS (SELECT 1 FROM track_sources w
      WHERE w.track_id = tracks.id AND w.source_url = tracks.source_url
        AND w.gone_since IS NOT NULL)";

fn from_row(r: &Row<'_>) -> rusqlite::Result<Track> {
    let file_path: Option<String> = r.get(6)?;
    let file_missing = is_missing(file_path.as_deref());
    Ok(Track {
        source_gone: r.get::<_, bool>(14)? && (file_path.is_none() || file_missing),
        file_missing,
        id: r.get(0)?,
        source: r.get(1)?,
        source_id: r.get(2)?,
        source_url: r.get(3)?,
        title: r.get(4)?,
        artist: r.get(5)?,
        file_path,
        format: r.get(7)?,
        added_at: r.get(8)?,
        album: r.get(9)?,
        duration: r.get(10)?,
        cover_url: r.get(11)?,
        release_kind: r.get(12)?,
        release_page: r.get::<_, Option<String>>(13)?.and_then(|s| {
            let (site, id) = s.split_once('\u{1f}')?;
            Some(ReleaseLink {
                site: site.to_string(),
                id: id.to_string(),
            })
        }),
    })
}

pub fn get(conn: &Connection, id: i64) -> rusqlite::Result<Option<Track>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM tracks WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()
}

pub fn find_by_source(
    conn: &Connection,
    source: &str,
    source_id: &str,
) -> rusqlite::Result<Option<Track>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM tracks WHERE source = ?1 AND source_id = ?2"),
        [source, source_id],
        from_row,
    )
    .optional()
}

pub fn find_by_source_url(conn: &Connection, url: &str) -> rusqlite::Result<Option<Track>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM tracks WHERE source_url = ?1 LIMIT 1"),
        [url],
        from_row,
    )
    .optional()
}

/// Inserts the track, or returns the existing one with the same archive key.
/// Returns `(track, inserted)`. A song that was in the library before gets
/// back what it had then (see `archive`).
pub fn insert_or_get(conn: &Connection, t: &NewTrack) -> rusqlite::Result<(Track, bool)> {
    if let Some(id) = &t.source_id {
        if let Some(existing) = find_by_source(conn, &t.source, id)? {
            return Ok((existing, false));
        }
    }
    conn.execute(
        "INSERT INTO tracks (source, source_id, source_url, title, artist, file_path, format,
                             raw_metadata, album, duration, cover_url)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            t.source,
            t.source_id,
            t.source_url,
            t.title,
            t.artist,
            t.file_path,
            t.format,
            t.raw_metadata,
            t.album,
            t.duration,
            t.cover_url
        ],
    )?;
    let id = conn.last_insert_rowid();
    let added = get(conn, id)?.expect("row just inserted");
    if added.source != UNAVAILABLE {
        crate::archive::bring_back(conn, &added);
    }
    Ok((added, true))
}

/// The library entry for a song, by its archive key first and its cleaned
/// link second (SoundCloud links don't carry the track ID), then through a
/// link the user confirmed (see [`link`]).
pub fn find_song(
    conn: &Connection,
    source: &str,
    source_id: Option<&str>,
    url: Option<&str>,
) -> rusqlite::Result<Option<Track>> {
    if let Some(id) = source_id {
        if let Some(t) = find_by_source(conn, source, id)? {
            return Ok(Some(t));
        }
    }
    if let Some(u) = url {
        if let Some(t) = find_by_source_url(conn, u)? {
            return Ok(Some(t));
        }
    }
    let linked: Option<i64> = match (source_id, url) {
        (Some(id), _) => conn
            .query_row(
                "SELECT track_id FROM track_links WHERE source = ?1 AND source_id = ?2",
                params![source, id],
                |r| r.get(0),
            )
            .optional()?,
        _ => None,
    };
    let linked = match (linked, url) {
        (Some(t), _) => Some(t),
        (None, Some(u)) => conn
            .query_row(
                "SELECT track_id FROM track_links WHERE source_url = ?1 LIMIT 1",
                [u],
                |r| r.get(0),
            )
            .optional()?,
        (None, None) => None,
    };
    match linked {
        Some(id) => get(conn, id),
        None => Ok(None),
    }
}

/// Records that a song on a site is the same song as a library entry, so
/// [`find_song`] finds the entry by that song's ID or link from now on.
pub fn link(
    conn: &Connection,
    track_id: i64,
    source: &str,
    source_id: Option<&str>,
    url: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO track_links (track_id, source, source_id, source_url) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (source, source_id) DO UPDATE SET track_id = excluded.track_id,
             source_url = excluded.source_url",
        params![track_id, source, source_id, url],
    )?;
    Ok(())
}

/// A release a song's site says the song is on.
#[derive(Debug, Clone, PartialEq)]
pub struct FoundRelease {
    /// `youtube` or `soundcloud`.
    pub site: String,
    /// The release's ID on the site (`MPREb_…`, `name/sets/album`).
    pub release_id: String,
    pub title: String,
    /// `album`, `ep` or `single`, as the site says; `None` when it doesn't.
    pub kind: Option<String>,
}

/// Library songs with a link whose release hasn't been asked for yet, or
/// was asked for more than `retry_days` ago and the site named none.
/// `(id, link)`, oldest first.
pub fn releases_to_look_up(
    conn: &Connection,
    retry_days: u32,
    limit: usize,
) -> rusqlite::Result<Vec<(i64, String)>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.source_url FROM tracks t
           LEFT JOIN track_releases r ON r.track_id = t.id
          WHERE t.hidden = 0 AND t.source_url IS NOT NULL
            AND (r.track_id IS NULL
                 OR (r.release_id IS NULL
                     AND r.checked_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?1)))
          ORDER BY t.id LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![format!("-{retry_days} days"), limit as i64], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?;
    rows.collect()
}

/// The one release, on the song's own site, that another of your songs by
/// the same artist is on under the album name this song has: where to look
/// for it when its own page names none (a music video of an album track).
/// Gives the song's title too.
pub fn release_beside(
    conn: &Connection,
    track_id: i64,
) -> rusqlite::Result<Option<(String, String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT r.site, r.release_id, t.title, t.artist, o.artist FROM tracks t
           JOIN tracks o ON o.id <> t.id AND o.source = t.source
                        AND lower(trim(o.album)) = lower(trim(t.album))
           JOIN track_releases r ON r.track_id = o.id AND r.release_id IS NOT NULL
                                AND r.site = t.source
                                AND lower(trim(r.title)) = lower(trim(t.album))
          WHERE t.id = ?1 AND trim(coalesce(t.album, '')) <> ''",
    )?;
    // Same artist: one name in common ("9lives & Egobreak", "9lives & Lucy
    // Bedroque"); the release's own track list is the real check.
    let names = |s: &str| -> std::collections::HashSet<String> {
        s.split([',', '&'])
            .flat_map(|p| p.split(" x ").flat_map(|q| q.split(" feat. ")))
            .map(|n| n.trim().to_lowercase())
            .filter(|n| !n.is_empty())
            .collect()
    };
    let mut found: Vec<(String, String, String)> = Vec::new();
    let rows = stmt.query_map(params![track_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<String>>(4)?,
        ))
    })?;
    for row in rows {
        let (site, id, title, mine, other) = row?;
        let (Some(mine), Some(other)) = (mine, other) else {
            continue;
        };
        if names(&mine).is_disjoint(&names(&other)) {
            continue;
        }
        let hit = (site, id, title);
        if !found.contains(&hit) {
            found.push(hit);
        }
    }
    Ok(if found.len() == 1 {
        found.into_iter().next()
    } else {
        None
    })
}

/// Keeps what a song's site said about its release (`None`: it names
/// none). A song with no album gets the release's title; an album the
/// song already has (its file's tag, the user's edit) is never changed.
pub fn set_release(
    conn: &Connection,
    track_id: i64,
    found: Option<&FoundRelease>,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO track_releases (track_id, site, release_id, title, kind)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            track_id,
            found.map(|f| &f.site),
            found.map(|f| &f.release_id),
            found.map(|f| &f.title),
            found.and_then(|f| f.kind.as_ref())
        ],
    )?;
    if let Some(f) = found.filter(|f| !f.title.trim().is_empty()) {
        conn.execute(
            "UPDATE tracks SET album = ?2 WHERE id = ?1 AND (album IS NULL OR trim(album) = '')",
            params![track_id, f.title.trim()],
        )?;
    }
    Ok(())
}

/// Keeps what a release's track list says about a song on it: its number
/// (`None`: the list doesn't have it) and how many songs there are.
pub fn set_release_place(
    conn: &Connection,
    track_id: i64,
    number: Option<u32>,
    count: usize,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE track_releases SET track_number = ?2, track_count = ?3 WHERE track_id = ?1",
        params![track_id, number, count as i64],
    )?;
    Ok(())
}

/// A library song known to be on a release whose track list wasn't read.
pub struct Unplaced {
    pub track_id: i64,
    /// `youtube` or `soundcloud`.
    pub site: String,
    pub release_id: String,
    pub title: String,
    pub link: Option<String>,
}

pub fn releases_to_place(conn: &Connection) -> rusqlite::Result<Vec<Unplaced>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, r.site, r.release_id, t.title, t.source_url FROM tracks t
           JOIN track_releases r ON r.track_id = t.id
          WHERE t.hidden = 0 AND r.release_id IS NOT NULL AND r.track_count IS NULL
          ORDER BY r.release_id, t.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Unplaced {
            track_id: r.get(0)?,
            site: r.get(1)?,
            release_id: r.get(2)?,
            title: r.get(3)?,
            link: r.get(4)?,
        })
    })?;
    rows.collect()
}

/// Keeps when a streaming-only song came out, as its site says, unless a
/// date is already known (the site said when it was added). Songs with a
/// file are left to the file's own tag and download data.
pub fn fill_released(conn: &Connection, track_id: i64, released: &str) -> rusqlite::Result<bool> {
    let Some(d) = tidy_date(released.get(..10).unwrap_or(released)) else {
        return Ok(false);
    };
    let n = conn.execute(
        "INSERT INTO track_dates (track_id, released)
         SELECT id, ?2 FROM tracks WHERE id = ?1 AND file_path IS NULL
            AND NOT EXISTS (SELECT 1 FROM track_chosen c WHERE c.track_id = ?1 AND c.date_taken = 1)
         ON CONFLICT(track_id) DO UPDATE SET released = excluded.released
         WHERE track_dates.released IS NULL
            OR (length(track_dates.released) = 4
                AND length(excluded.released) > 4
                AND substr(excluded.released, 1, 4) = track_dates.released)",
        params![track_id, d],
    )?;
    Ok(n > 0)
}

/// What the user took for a song with Look up metadata that the `tracks`
/// row doesn't hold.
#[derive(Debug, Clone, Default, PartialEq, Serialize, serde::Deserialize)]
pub struct Chosen {
    /// `album`, `ep` or `single`; wins over the site's own type.
    pub kind: Option<String>,
    /// An https picture; wins over the file's own picture.
    pub cover_url: Option<String>,
    /// The release date was taken too: background lookups leave it alone.
    pub date_taken: bool,
}

pub fn chosen(conn: &Connection, track_id: i64) -> rusqlite::Result<Chosen> {
    Ok(conn
        .query_row(
            "SELECT kind, cover_url, date_taken FROM track_chosen WHERE track_id = ?1",
            [track_id],
            |r| {
                Ok(Chosen {
                    kind: r.get(0)?,
                    cover_url: r.get(1)?,
                    date_taken: r.get::<_, i64>(2)? != 0,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

/// Keeps what was taken; all empty removes the row.
pub fn set_chosen(conn: &Connection, track_id: i64, c: &Chosen) -> rusqlite::Result<()> {
    if c == &Chosen::default() {
        conn.execute("DELETE FROM track_chosen WHERE track_id = ?1", [track_id])?;
        return Ok(());
    }
    conn.execute(
        "INSERT INTO track_chosen (track_id, kind, cover_url, date_taken) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(track_id) DO UPDATE SET kind = ?2, cover_url = ?3, date_taken = ?4",
        params![track_id, c.kind, c.cover_url, c.date_taken as i64],
    )?;
    Ok(())
}

/// The release date kept for a song (`track_dates`), if any.
pub fn kept_released(conn: &Connection, track_id: i64) -> rusqlite::Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT released FROM track_dates WHERE track_id = ?1",
            [track_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

/// Puts a kept release date back as it was: `None` forgets it, so the
/// song's other sources (its file, its download data) count again.
pub fn restore_released(
    conn: &Connection,
    track_id: i64,
    released: Option<&str>,
) -> rusqlite::Result<()> {
    match released {
        Some(d) => set_released(conn, track_id, Some(d)),
        None => conn
            .execute("DELETE FROM track_dates WHERE track_id = ?1", [track_id])
            .map(|_| ()),
    }
}

/// Changes the album the app shows for a song.
pub fn set_album(conn: &Connection, id: i64, album: Option<&str>) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE tracks SET album = ?2 WHERE id = ?1",
        params![id, album],
    )?;
    Ok(())
}

/// Changes the title and artist the app shows for a song.
pub fn rename(
    conn: &Connection,
    id: i64,
    title: &str,
    artist: Option<&str>,
) -> rusqlite::Result<Option<Track>> {
    conn.execute(
        "UPDATE tracks SET title = ?2, artist = ?3 WHERE id = ?1",
        params![id, title, artist],
    )?;
    get(conn, id)
}

/// Every file path the library knows, for the scan to skip.
pub fn file_paths(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT file_path FROM tracks WHERE file_path IS NOT NULL")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    rows.collect()
}

/// The source of a song a Murmur playlist file couldn't bring back (a
/// local-only file from another PC): a name with no file and no
/// link. It never plays and never matches.
pub const UNAVAILABLE: &str = "unavailable";

/// What matching needs to know about each song in the library.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub id: i64,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    pub downloaded: bool,
}

pub fn candidates(conn: &Connection) -> rusqlite::Result<Vec<Candidate>> {
    // A song a playlist file couldn't bring back is only a name,
    // never a match.
    let mut stmt = conn
        .prepare("SELECT id, title, artist, duration, file_path FROM tracks WHERE source != ?1")?;
    let rows = stmt.query_map([UNAVAILABLE], |r| {
        let file_path: Option<String> = r.get(4)?;
        Ok(Candidate {
            id: r.get(0)?,
            title: r.get(1)?,
            artist: r.get(2)?,
            duration: r.get(3)?,
            downloaded: file_path.is_some() && !is_missing(file_path.as_deref()),
        })
    })?;
    rows.collect()
}

/// Gives a streaming-only entry its downloaded file, keeping what the user
/// already sees (title, artist, album) and filling in only what was missing.
/// `QueryReturnedNoRows` if the entry was removed meanwhile.
pub fn attach_file(conn: &Connection, id: i64, file: &NewTrack) -> rusqlite::Result<Track> {
    conn.execute(
        "UPDATE tracks SET
            file_path    = ?2,
            format       = ?3,
            raw_metadata = COALESCE(?4, raw_metadata),
            source_id    = COALESCE(source_id, ?5),
            source_url   = COALESCE(source_url, ?6),
            artist       = COALESCE(artist, ?7),
            album        = COALESCE(album, ?8),
            duration     = COALESCE(duration, ?9),
            cover_url    = COALESCE(cover_url, ?10)
         WHERE id = ?1",
        params![
            id,
            file.file_path,
            file.format,
            file.raw_metadata,
            file.source_id,
            file.source_url,
            file.artist,
            file.album,
            file.duration,
            file.cover_url
        ],
    )?;
    get(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)
}

/// Gives a song whose file was deleted its newly downloaded file, with the
/// site's metadata afresh (album, length, picture, raw metadata). The names are set
/// apart, through `rename`. `QueryReturnedNoRows` if the song was removed.
pub fn replace_file(conn: &Connection, id: i64, file: &NewTrack) -> rusqlite::Result<Track> {
    conn.execute(
        "UPDATE tracks SET
            file_path    = ?2,
            format       = ?3,
            raw_metadata = COALESCE(?4, raw_metadata),
            source_id    = COALESCE(source_id, ?5),
            source_url   = COALESCE(source_url, ?6),
            album        = COALESCE(?7, album),
            duration     = COALESCE(?8, duration),
            cover_url    = COALESCE(?9, cover_url)
         WHERE id = ?1",
        params![
            id,
            file.file_path,
            file.format,
            file.raw_metadata,
            file.source_id,
            file.source_url,
            file.album,
            file.duration,
            file.cover_url
        ],
    )?;
    get(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)
}

#[derive(Debug, PartialEq)]
pub enum RemoveError {
    NotFound,
    /// Tracks with a file aren't removed here: that needs the
    /// confirm-before-delete rule worked out first.
    HasFile,
    /// Another song in the library plays the same file, so it stays.
    SharedFile,
    /// The file couldn't go to the Recycle Bin; nothing changed.
    NotRecycled(String),
    Db(String),
}

impl From<rusqlite::Error> for RemoveError {
    fn from(e: rusqlite::Error) -> Self {
        RemoveError::Db(e.to_string())
    }
}

/// What happens to a removed song's file.
pub enum File<'a> {
    /// It has none, or it's gone; a song with a file is refused.
    None,
    /// Left where it is. Its path is remembered so a scan doesn't add it back.
    Keep,
    /// Sent to the Recycle Bin, when the user asked for that. If it can't go
    /// (in use, a drive without a bin), the song stays in the library.
    Recycle(&'a dyn crate::files::Bin),
}

pub struct Removed {
    pub track: Track,
    /// What `trash::restore` takes to undo it.
    pub undo: i64,
    pub recycled: bool,
}

/// Removes a song from the library, all or nothing. Everything about it goes
/// to the archive (see `archive`).
///
/// `taking_back`: the user undoes adding it. It was never really theirs, so
/// plays of it stay as plays of a stream, unless adding it had brought back
/// data from the archive, which then goes there again.
pub fn remove(
    conn: &Connection,
    id: i64,
    file: File<'_>,
    taking_back: bool,
) -> Result<Removed, RemoveError> {
    let tx = conn.unchecked_transaction()?;
    let t = get(&tx, id)?.ok_or(RemoveError::NotFound)?;
    // A song whose file is gone is a streaming entry like any other.
    let on_disk = t.file_path.clone().filter(|_| !t.file_missing);
    if on_disk.is_some() && matches!(file, File::None) {
        return Err(RemoveError::HasFile);
    }
    let undo = if taking_back && !crate::archive::has_archived_data(&tx, &t)? {
        crate::trash::take(&tx, id)?
    } else {
        crate::archive::take_out(&tx, id)?
    }
    .ok_or(RemoveError::NotFound)?;
    let mut binned = None;
    match (&file, &t.file_path) {
        (File::Keep, Some(path)) => {
            crate::files::leave_out(&tx, path, crate::files::LeftOut::Removed)?
        }
        (File::Recycle(bin), Some(_)) => binned = on_disk.map(|p| (*bin, p)),
        _ => {}
    }
    if let Some((_, path)) = &binned {
        let shared: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM tracks WHERE id <> ?1 AND file_path IS NOT NULL
               AND lower(replace(file_path, '/', '\\')) = ?2)",
            params![id, crate::files::path_key(path)],
            |r| r.get(0),
        )?;
        if shared {
            return Err(RemoveError::SharedFile);
        }
        crate::trash::note_recycled(&tx, undo)?;
    }
    tx.execute("DELETE FROM tracks WHERE id = ?1", [id])?;
    // The file goes last, and the song only leaves once it's in the bin.
    if let Some((bin, path)) = &binned {
        crate::files::recycle(*bin, std::path::Path::new(path)).map_err(|e| match e {
            crate::files::FileError::NotRecycled(..) => RemoveError::NotRecycled(e.to_string()),
            e => RemoveError::NotRecycled(format!("Couldn't move {path} to the Recycle Bin ({e})")),
        })?;
    }
    if let Err(e) = tx.commit() {
        if let Some((bin, path)) = &binned {
            // The song is still in the library: bring its file back too.
            let _ = bin.put_back(std::path::Path::new(path));
        }
        return Err(e.into());
    }
    Ok(Removed {
        track: t,
        undo,
        recycled: binned.is_some(),
    })
}

/// [`remove`] for a streaming-only entry, or one whose file is gone.
pub fn remove_streaming(conn: &Connection, id: i64) -> Result<Track, RemoveError> {
    remove(conn, id, File::None, false).map(|r| r.track)
}

/// [`remove`], leaving the song's file on disk untouched.
pub fn remove_keeping_file(conn: &Connection, id: i64) -> Result<Track, RemoveError> {
    remove(conn, id, File::Keep, false).map(|r| r.track)
}

/// Newest first.
pub fn list(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Track>> {
    list_page(conn, limit, 0)
}

/// Newest first, skipping `offset` tracks.
pub fn list_page(conn: &Connection, limit: u32, offset: u32) -> rusqlite::Result<Vec<Track>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM tracks WHERE hidden = 0 ORDER BY id DESC LIMIT ?1 OFFSET ?2"
    ))?;
    let rows = stmt.query_map([limit, offset], from_row)?;
    rows.collect()
}

pub fn count(conn: &Connection) -> rusqlite::Result<u64> {
    conn.query_row("SELECT COUNT(*) FROM tracks WHERE hidden = 0", [], |r| {
        r.get(0)
    })
}

/// Points a song at its file's new place (auto-organize moved it). The song
/// keeps its ID, so playlists, ratings, plays and everything else keyed by
/// it stay. The credits module remembers which file it checked: that
/// follows too, so a moved file isn't taken for a new download.
pub fn move_file(conn: &Connection, id: i64, from: &str, to: &str) -> rusqlite::Result<bool> {
    let n = conn.execute(
        "UPDATE tracks SET file_path = ?3 WHERE id = ?1 AND file_path = ?2",
        params![id, from, to],
    )?;
    let has_credits: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'credit_checks')",
        [],
        |r| r.get(0),
    )?;
    if n > 0 && has_credits {
        conn.execute(
            "UPDATE credit_checks SET seen_file = ?3 WHERE track_id = ?1 AND seen_file = ?2",
            params![id, from, to],
        )?;
    }
    Ok(n > 0)
}

/// A download just gave the song a file. Auto-organize deals with each
/// download once, so one it dealt with before counts as new again: it's
/// another file, saved in the downloads folder like any new one.
pub fn file_downloaded(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    let organized: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'organize_seen')",
        [],
        |r| r.get(0),
    )?;
    if organized {
        conn.execute("DELETE FROM organize_seen WHERE track_id = ?1", [id])?;
    }
    Ok(())
}

/// Tells the library scan that Murmur itself changed a song's file (the tag
/// editor), so it isn't read again as if another program had: that would
/// replace details the user picked in the app only. `was` and `now` are the
/// file's size and modified time. Nothing happens when the scan had already
/// missed an outside change, or the library module never ran.
pub fn file_changed_here(
    conn: &Connection,
    id: i64,
    was: (i64, i64),
    now: (i64, i64),
) -> rusqlite::Result<()> {
    let scanned: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'library_files')",
        [],
        |r| r.get(0),
    )?;
    if scanned {
        conn.execute(
            "UPDATE library_files SET size = ?4, modified_ns = ?5
              WHERE track_id = ?1 AND size = ?2 AND modified_ns = ?3",
            params![id, was.0, was.1, now.0, now.1],
        )?;
    }
    Ok(())
}

/// Hides or shows songs (by ID). Returns how many changed.
pub fn set_hidden(conn: &Connection, ids: &[i64], hidden: bool) -> rusqlite::Result<usize> {
    let mut n = 0;
    let mut st = conn.prepare("UPDATE tracks SET hidden = ?2 WHERE id = ?1 AND hidden != ?2")?;
    for id in ids {
        n += st.execute(params![id, hidden as i64])?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    fn found(title: &str, kind: Option<&str>) -> FoundRelease {
        FoundRelease {
            site: "youtube".into(),
            release_id: "MPREb_abcdefghijk".into(),
            title: title.into(),
            kind: kind.map(str::to_string),
        }
    }

    #[test]
    fn a_music_video_looks_on_its_albums_release() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        let add = |id: &str, title: &str| {
            insert_or_get(
                &conn,
                &NewTrack {
                    source: "youtube".into(),
                    source_id: Some(id.into()),
                    source_url: Some(format!("https://music.youtube.com/watch?v={id}")),
                    title: title.into(),
                    artist: Some("bleood".into()),
                    album: Some("haunted hills".into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .0
        };
        let track = add("BnPSlU0EimI", "cryn innis coupe");
        let video = add("tbu9RtakIWo", "shellshocked");
        assert_eq!(release_beside(&conn, video.id).unwrap(), None);
        set_release(&conn, track.id, Some(&found("haunted hills", Some("ep")))).unwrap();
        assert_eq!(
            release_beside(&conn, video.id).unwrap(),
            Some((
                "youtube".into(),
                "MPREb_abcdefghijk".into(),
                "shellshocked".into()
            ))
        );
    }

    #[test]
    fn a_release_fills_only_a_missing_album() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        // A file whose tags link it to a site: its album is the tag's.
        let add = |id: &str, album: Option<&str>| {
            insert_or_get(
                &conn,
                &NewTrack {
                    source: if album.is_some() { "local" } else { "youtube" }.into(),
                    source_id: Some(id.into()),
                    source_url: Some(format!("https://music.youtube.com/watch?v={id}")),
                    title: "enchanting".into(),
                    album: album.map(str::to_string),
                    ..Default::default()
                },
            )
            .unwrap()
            .0
        };
        let none = add("aaaaaaaaaaa", None);
        let tagged = add("bbbbbbbbbbb", Some("My Own Name"));
        let todo: Vec<i64> = releases_to_look_up(&conn, 30, 10)
            .unwrap()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(todo, [none.id, tagged.id]);

        set_release(&conn, none.id, Some(&found("enchanting", Some("single")))).unwrap();
        set_release(&conn, tagged.id, Some(&found("enchanting", Some("single")))).unwrap();
        let a = get(&conn, none.id).unwrap().unwrap();
        assert_eq!(a.album.as_deref(), Some("enchanting"));
        assert_eq!(a.release_kind.as_deref(), Some("single"));
        assert_eq!(
            a.release_page,
            Some(ReleaseLink {
                site: "youtube".into(),
                id: "MPREb_abcdefghijk".into()
            })
        );
        // An album the song already has stays, and the site's type is for
        // another release's name, so it isn't shown on a file's tag.
        let b = get(&conn, tagged.id).unwrap().unwrap();
        assert_eq!(b.album.as_deref(), Some("My Own Name"));
        assert_eq!(b.release_kind, None);
        assert_eq!(b.release_page, None);
        assert!(releases_to_look_up(&conn, 30, 10).unwrap().is_empty());

        // The site's date for a streaming song, once; a known date stays.
        assert!(fill_released(&conn, none.id, "2023-09-09T00:00:00Z").unwrap());
        assert!(!fill_released(&conn, none.id, "2024").unwrap());
        assert!(!fill_released(&conn, none.id, "2023").unwrap());
        assert_eq!(release_dates(&conn).unwrap()[&none.id], "2023-09-09");

        // A song known only by its year takes its release's full date from
        // the release's other songs.
        let (other, _) = insert_or_get(
            &conn,
            &NewTrack {
                source: "youtube".into(),
                source_id: Some("ddddddddddd".into()),
                source_url: Some("https://music.youtube.com/watch?v=ddddddddddd".into()),
                title: "another".into(),
                ..Default::default()
            },
        )
        .unwrap();
        set_release(&conn, other.id, Some(&found("enchanting", Some("single")))).unwrap();
        fill_released(&conn, other.id, "2023").unwrap();
        assert_eq!(release_dates(&conn).unwrap()[&other.id], "2023-09-09");
        // Its own full date, when the site gives one, takes the year's place.
        assert!(fill_released(&conn, other.id, "2023-09-10").unwrap());
        assert_eq!(release_dates(&conn).unwrap()[&other.id], "2023-09-10");
    }

    #[test]
    fn a_song_on_no_release_is_asked_again_later() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        let (t, _) = insert_or_get(
            &conn,
            &NewTrack {
                source: "youtube".into(),
                source_id: Some("ccccccccccc".into()),
                source_url: Some("https://www.youtube.com/watch?v=ccccccccccc".into()),
                title: "a video".into(),
                ..Default::default()
            },
        )
        .unwrap();
        set_release(&conn, t.id, None).unwrap();
        assert!(get(&conn, t.id).unwrap().unwrap().album.is_none());
        assert!(releases_to_look_up(&conn, 30, 10).unwrap().is_empty());
        conn.execute(
            "UPDATE track_releases SET checked_at = '2020-01-01T00:00:00Z'",
            [],
        )
        .unwrap();
        assert_eq!(releases_to_look_up(&conn, 30, 10).unwrap().len(), 1);
    }

    #[test]
    fn a_file_that_is_gone_is_marked_missing() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("song.opus");
        std::fs::write(&file, b"x").unwrap();
        let (t, _) = insert_or_get(
            &conn,
            &NewTrack {
                source: "youtube".into(),
                source_id: Some("abc".into()),
                title: "Song".into(),
                file_path: Some(file.display().to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!t.file_missing);
        assert!(candidates(&conn).unwrap()[0].downloaded);
        std::fs::remove_file(&file).unwrap();
        let t = get(&conn, t.id).unwrap().unwrap();
        assert!(t.file_missing);
        assert!(t.file_path.is_some(), "the path is kept for Library check");
        assert!(!candidates(&conn).unwrap()[0].downloaded);
    }

    #[test]
    fn archive_key_is_unique() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        let t = NewTrack {
            source: "youtube".into(),
            source_id: Some("abc".into()),
            title: "Song".into(),
            ..Default::default()
        };
        let (a, inserted_a) = insert_or_get(&conn, &t).unwrap();
        let (b, inserted_b) = insert_or_get(&conn, &t).unwrap();
        assert!(inserted_a);
        assert!(!inserted_b);
        assert_eq!(a, b);
        assert_eq!(list(&conn, 10).unwrap().len(), 1);
    }

    #[test]
    fn streaming_entry_gets_its_file_in_place() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        let (t, _) = insert_or_get(
            &conn,
            &NewTrack {
                source: "soundcloud".into(),
                source_id: Some("1001".into()),
                source_url: Some("https://soundcloud.com/a/b".into()),
                title: "Shown title".into(),
                cover_url: Some("https://i1.sndcdn.com/x.jpg".into()),
                duration: Some(120.0),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(t.file_path.is_none());
        let found = find_song(
            &conn,
            "soundcloud",
            None,
            Some("https://soundcloud.com/a/b"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(found.id, t.id);
        let done = attach_file(
            &conn,
            t.id,
            &NewTrack {
                title: "yt-dlp title".into(),
                artist: Some("Artist".into()),
                file_path: Some("C:/lib/a.opus".into()),
                format: Some("opus".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(done.id, t.id);
        assert_eq!(done.title, "Shown title");
        assert_eq!(done.artist.as_deref(), Some("Artist"));
        assert_eq!(done.file_path.as_deref(), Some("C:/lib/a.opus"));
        assert_eq!(done.duration, Some(120.0));
        assert_eq!(count(&conn).unwrap(), 1);
    }

    #[test]
    fn attaching_a_file_to_a_removed_entry_says_so() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        let r = attach_file(
            &conn,
            42,
            &NewTrack {
                title: "t".into(),
                file_path: Some("C:/lib/a.opus".into()),
                ..Default::default()
            },
        );
        assert!(matches!(r, Err(rusqlite::Error::QueryReturnedNoRows)));
    }

    #[test]
    fn confirmed_links_find_the_song() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        let (local, _) = insert_or_get(
            &conn,
            &NewTrack {
                source: "local".into(),
                title: "Song".into(),
                file_path: Some("C:/lib/song.flac".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(find_song(&conn, "youtube", Some("vid"), None)
            .unwrap()
            .is_none());
        link(
            &conn,
            local.id,
            "youtube",
            Some("vid"),
            Some("https://music.youtube.com/watch?v=vid"),
        )
        .unwrap();
        link(
            &conn,
            local.id,
            "soundcloud",
            None,
            Some("https://soundcloud.com/a/song"),
        )
        .unwrap();
        assert_eq!(
            find_song(&conn, "youtube", Some("vid"), None)
                .unwrap()
                .unwrap()
                .id,
            local.id
        );
        assert_eq!(
            find_song(
                &conn,
                "soundcloud",
                Some("123"),
                Some("https://soundcloud.com/a/song")
            )
            .unwrap()
            .unwrap()
            .id,
            local.id
        );
        assert_eq!(
            file_paths(&conn).unwrap(),
            vec!["C:/lib/song.flac".to_string()]
        );
        let renamed = rename(&conn, local.id, "New", Some("A, B"))
            .unwrap()
            .unwrap();
        assert_eq!(
            (renamed.title.as_str(), renamed.artist.as_deref()),
            ("New", Some("A, B"))
        );
    }

    #[test]
    fn downloads_keep_the_sites_picture_from_their_metadata() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        let add = |id: &str, raw: Option<&str>, cover: Option<&str>| {
            insert_or_get(
                &conn,
                &NewTrack {
                    source: "youtube".into(),
                    source_id: Some(id.into()),
                    title: id.into(),
                    file_path: Some("C:/gone.opus".into()),
                    raw_metadata: raw.map(str::to_string),
                    cover_url: cover.map(str::to_string),
                    ..Default::default()
                },
            )
            .unwrap()
            .0
            .id
        };
        let art = r#"{"thumbnail":"https://i.ytimg.com/vi/a/maxresdefault.jpg"}"#;
        let a = add("a", Some(art), None);
        let b = add("b", Some(art), Some("https://keep.example/b.jpg"));
        let c = add("c", Some("not json"), None);
        let d = add("d", Some(r#"{"thumbnail":"http://x/d.jpg"}"#), None);
        let backfill = MIGRATIONS.iter().find(|m| m.version == 5).unwrap();
        conn.execute_batch(backfill.sql).unwrap();
        let cover = |id| get(&conn, id).unwrap().unwrap().cover_url;
        assert_eq!(
            cover(a).as_deref(),
            Some("https://i.ytimg.com/vi/a/maxresdefault.jpg")
        );
        assert_eq!(cover(b).as_deref(), Some("https://keep.example/b.jpg"));
        assert_eq!(cover(c), None);
        assert_eq!(cover(d), None);
    }

    #[test]
    fn only_streaming_entries_can_be_removed() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        let new = |id: &str, file: Option<&str>| NewTrack {
            source: "youtube".into(),
            source_id: Some(id.into()),
            title: "t".into(),
            file_path: file.map(str::to_string),
            ..Default::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x.opus");
        std::fs::write(&file, b"x").unwrap();
        let (stream, _) = insert_or_get(&conn, &new("a", None)).unwrap();
        let (local, _) =
            insert_or_get(&conn, &new("b", Some(&file.display().to_string()))).unwrap();
        // A song whose file is gone is a streaming song now: it can go.
        let (gone, _) = insert_or_get(&conn, &new("c", Some("C:/nowhere/x.opus"))).unwrap();
        assert_eq!(remove_streaming(&conn, local.id), Err(RemoveError::HasFile));
        assert!(remove_streaming(&conn, stream.id).is_ok());
        assert!(remove_streaming(&conn, gone.id).is_ok());
        assert_eq!(
            remove_streaming(&conn, stream.id),
            Err(RemoveError::NotFound)
        );
        assert_eq!(count(&conn).unwrap(), 1);
    }
}
