//! The playlists tables and everything that reads or changes them.
//!
//! A playlist is a name and an ordered list of library songs (rows of the
//! core `tracks` table). An entry points at a track, so one file serves every
//! playlist it's in. Entries go when their track leaves the library (only
//! streaming-only tracks can, so no file is involved) or when the playlist is
//! deleted. Nothing here ever touches a file.

use murmur_core::db::Migration;
use murmur_core::tracks::{self, Track};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "create playlists",
        sql: "
        CREATE TABLE playlists (
            id         INTEGER PRIMARY KEY,
            name       TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
            updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
        );
        CREATE TABLE playlist_entries (
            id          INTEGER PRIMARY KEY,
            playlist_id INTEGER NOT NULL REFERENCES playlists (id) ON DELETE CASCADE,
            track_id    INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
            position    INTEGER NOT NULL,
            added_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
            UNIQUE (playlist_id, track_id)
        );
        CREATE INDEX playlist_entries_order ON playlist_entries (playlist_id, position);
        CREATE INDEX playlist_entries_track ON playlist_entries (track_id);
    ",
    },
    Migration {
        version: 2,
        name: "descriptions and folders",
        sql: "
        CREATE TABLE playlist_folders (
            id         INTEGER PRIMARY KEY,
            name       TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
        );
        ALTER TABLE playlists ADD COLUMN description TEXT;
        ALTER TABLE playlists ADD COLUMN folder_id INTEGER
            REFERENCES playlist_folders (id) ON DELETE SET NULL;
    ",
    },
    Migration {
        version: 3,
        name: "nested folders and playlist pictures",
        sql: "
        ALTER TABLE playlist_folders ADD COLUMN parent_id INTEGER
            REFERENCES playlist_folders (id) ON DELETE SET NULL;
        CREATE TABLE playlist_images (
            playlist_id INTEGER PRIMARY KEY REFERENCES playlists (id) ON DELETE CASCADE,
            mime        TEXT NOT NULL,
            data        BLOB NOT NULL,
            version     INTEGER NOT NULL
        );
    ",
    },
    Migration {
        version: 4,
        name: "songs a Murmur playlist file couldn't bring back",
        sql: "
        -- A local-only song from an imported Murmur playlist file
        -- that has no match here: a hidden library row with no file and no
        -- link, kept so the playlist shows it by name. It never plays.
        CREATE TABLE playlist_unavailable (
            track_id  INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
            file_name TEXT
        );
    ",
    },
    Migration {
        version: 5,
        name: "saved site playlists",
        sql: "
        -- A YouTube Music or SoundCloud playlist saved as the site has it
        -- (site.rs): no songs here, they're read from the site when opened.
        CREATE TABLE site_playlists (
            id          INTEGER PRIMARY KEY,
            site        TEXT NOT NULL CHECK (site IN ('youtube', 'soundcloud')),
            site_id     TEXT NOT NULL,
            title       TEXT NOT NULL,
            owner       TEXT,
            cover_url   TEXT,
            track_count INTEGER,
            folder_id   INTEGER REFERENCES playlist_folders (id) ON DELETE SET NULL,
            added_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
            updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
            UNIQUE (site, site_id)
        );
    ",
    },
];

/// Longest playlist name kept.
pub const MAX_NAME: usize = 200;
/// How many songs' art the playlist cover is made from.
const COVER_TILES: usize = 4;

/// A song in a playlist's cover. Its picture is the song's own cover
/// (`/api/tracks/{id}/cover`), the one rule every screen uses, so the cover
/// never differs from the song's row.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CoverTile {
    pub track_id: i64,
}

/// A playlist as the library panel and menus show it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    pub id: i64,
    pub name: String,
    /// Shown under the name, as on Spotify.
    pub description: Option<String>,
    /// The folder it's in, or none for the top level.
    pub folder_id: Option<i64>,
    pub track_count: u32,
    /// Songs with a downloaded file.
    pub downloaded_count: u32,
    /// Seconds, from the songs whose length is known.
    pub duration: f64,
    pub covers: Vec<CoverTile>,
    /// A picture the user chose for the playlist, as a number that changes
    /// whenever it does (for the picture's address); none means the cover
    /// is built from the songs.
    pub picture: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    /// The entry's own ID: the same song can't be in a playlist twice, but
    /// moving and removing work on entries.
    pub entry_id: i64,
    pub added_at: String,
    pub track: Track,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Playlist {
    #[serde(flatten)]
    pub summary: Summary,
    pub entries: Vec<Entry>,
}

/// A playlist a song is in, for "In playlists".
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Membership {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, PartialEq)]
pub enum Error {
    NotFound(String),
    Invalid(String),
    Db(String),
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Db(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// A trimmed name on one line, or an error when nothing is left.
pub fn clean_name(name: &str) -> Result<String> {
    let one_line: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = one_line.split_whitespace().collect::<Vec<_>>().join(" ");
    if trimmed.is_empty() {
        return Err(Error::Invalid("a playlist needs a name".into()));
    }
    Ok(trimmed.chars().take(MAX_NAME).collect())
}

pub(crate) fn touch(tx: &Connection, id: i64) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE playlists SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

pub(crate) fn exists(conn: &Connection, id: i64) -> Result<()> {
    let found: Option<i64> = conn
        .query_row("SELECT id FROM playlists WHERE id = ?1", [id], |r| r.get(0))
        .optional()?;
    found
        .map(|_| ())
        .ok_or_else(|| Error::NotFound(format!("no playlist {id}")))
}

pub fn create(conn: &Connection, name: &str) -> Result<Summary> {
    let name = clean_name(name)?;
    conn.execute("INSERT INTO playlists (name) VALUES (?1)", [&name])?;
    summary(conn, conn.last_insert_rowid())
}

/// Longest description kept.
pub const MAX_DESCRIPTION: usize = 1000;

/// A trimmed description, or none when it's empty. Line breaks are kept.
pub fn clean_description(text: &str) -> Option<String> {
    let kept: String = text
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(MAX_DESCRIPTION)
        .collect();
    let trimmed = kept.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub fn describe(conn: &Connection, id: i64, text: &str) -> Result<Summary> {
    exists(conn, id)?;
    conn.execute(
        "UPDATE playlists SET description = ?2, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = ?1",
        params![id, clean_description(text)],
    )?;
    summary(conn, id)
}

/// Puts the playlist in a folder, or at the top level with `None`.
pub fn set_folder(conn: &Connection, id: i64, folder: Option<i64>) -> Result<Summary> {
    exists(conn, id)?;
    if let Some(f) = folder {
        crate::folders::exists(conn, f)?;
    }
    conn.execute(
        "UPDATE playlists SET folder_id = ?2 WHERE id = ?1",
        params![id, folder],
    )?;
    summary(conn, id)
}

pub fn rename(conn: &Connection, id: i64, name: &str) -> Result<Summary> {
    let name = clean_name(name)?;
    exists(conn, id)?;
    conn.execute(
        "UPDATE playlists SET name = ?2, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = ?1",
        params![id, name],
    )?;
    summary(conn, id)
}

/// Deletes the playlist and its entries. Songs stay in the library and no
/// file is touched.
pub fn delete(conn: &Connection, id: i64) -> Result<()> {
    exists(conn, id)?;
    conn.execute("DELETE FROM playlists WHERE id = ?1", [id])?;
    Ok(())
}

pub fn summary(conn: &Connection, id: i64) -> Result<Summary> {
    let base = conn
        .query_row(
            "SELECT p.id, p.name, p.created_at, p.updated_at, p.description, p.folder_id,
                    COUNT(t.id),
                    COALESCE(SUM(t.file_path IS NOT NULL), 0),
                    COALESCE(SUM(t.duration), 0)
             FROM playlists p
             LEFT JOIN playlist_entries e ON e.playlist_id = p.id
             LEFT JOIN tracks t ON t.id = e.track_id
             WHERE p.id = ?1
             GROUP BY p.id",
            [id],
            |r| {
                Ok(Summary {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    created_at: r.get(2)?,
                    updated_at: r.get(3)?,
                    description: r.get(4)?,
                    folder_id: r.get(5)?,
                    track_count: r.get(6)?,
                    downloaded_count: r.get(7)?,
                    duration: r.get(8)?,
                    covers: Vec::new(),
                    picture: None,
                })
            },
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("no playlist {id}")))?;
    let mut stmt = conn.prepare(
        "SELECT e.track_id FROM playlist_entries e
         WHERE e.playlist_id = ?1
         ORDER BY e.position
         LIMIT ?2",
    )?;
    let covers = stmt
        .query_map(params![id, COVER_TILES as i64], |r| {
            Ok(CoverTile {
                track_id: r.get(0)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let picture = conn
        .query_row(
            "SELECT version FROM playlist_images WHERE playlist_id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(Summary {
        covers,
        picture,
        ..base
    })
}

pub use murmur_core::pictures::{picture_type, MAX_PICTURE};

/// Sets the playlist's own picture, replacing any it had.
pub fn set_picture(conn: &Connection, id: i64, bytes: &[u8]) -> Result<Summary> {
    exists(conn, id)?;
    if bytes.is_empty() || bytes.len() > MAX_PICTURE {
        return Err(Error::Invalid(format!(
            "a picture must be between 1 byte and {} MB",
            MAX_PICTURE / 1024 / 1024
        )));
    }
    let mime = picture_type(bytes)
        .ok_or_else(|| Error::Invalid("that isn't a PNG, JPEG, WebP or GIF picture".into()))?;
    conn.execute(
        "INSERT INTO playlist_images (playlist_id, mime, data, version) VALUES (?1, ?2, ?3, 1)
         ON CONFLICT (playlist_id) DO UPDATE
         SET mime = ?2, data = ?3, version = version + 1",
        params![id, mime, bytes],
    )?;
    touch(conn, id)?;
    summary(conn, id)
}

/// The playlist's own picture and its type, if it has one.
pub fn picture(conn: &Connection, id: i64) -> Result<Option<(String, Vec<u8>)>> {
    exists(conn, id)?;
    Ok(conn
        .query_row(
            "SELECT mime, data FROM playlist_images WHERE playlist_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// Goes back to the cover built from the songs.
pub fn clear_picture(conn: &Connection, id: i64) -> Result<Summary> {
    exists(conn, id)?;
    conn.execute("DELETE FROM playlist_images WHERE playlist_id = ?1", [id])?;
    touch(conn, id)?;
    summary(conn, id)
}

/// Every playlist, by name.
pub fn list(conn: &Connection) -> Result<Vec<Summary>> {
    let mut stmt = conn.prepare("SELECT id FROM playlists ORDER BY name COLLATE NOCASE, id")?;
    let ids = stmt
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ids.into_iter().map(|id| summary(conn, id)).collect()
}

pub fn get(conn: &Connection, id: i64) -> Result<Playlist> {
    let summary = summary(conn, id)?;
    let mut stmt = conn.prepare(
        "SELECT e.id, e.added_at, e.track_id FROM playlist_entries e
         WHERE e.playlist_id = ?1 ORDER BY e.position",
    )?;
    let rows = stmt
        .query_map([id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut entries = Vec::with_capacity(rows.len());
    for (entry_id, added_at, track_id) in rows {
        // The entry's track always exists: entries go with their track.
        if let Some(track) = tracks::get(conn, track_id)? {
            entries.push(Entry {
                entry_id,
                added_at,
                track,
            });
        }
    }
    Ok(Playlist { summary, entries })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Added {
    /// Songs added, at the end, in the order given.
    pub added: u32,
    /// Songs that were in the playlist already.
    pub already: u32,
    /// The library songs that went in (not the ones already there), so the
    /// add can be undone.
    pub added_ids: Vec<i64>,
    pub playlist: Summary,
}

/// Adds library songs to the end of the playlist, skipping the ones it
/// already holds (and repeats in the request).
pub fn add(conn: &mut Connection, id: i64, track_ids: &[i64]) -> Result<Added> {
    exists(conn, id)?;
    let tx = conn.transaction()?;
    for &t in track_ids {
        if tracks::get(&tx, t)?.is_none() {
            return Err(Error::Invalid(format!("no song {t} in the library")));
        }
    }
    let mut next: i64 = tx.query_row(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM playlist_entries WHERE playlist_id = ?1",
        [id],
        |r| r.get(0),
    )?;
    let (mut added, mut already) = (0, 0);
    let mut added_ids = Vec::new();
    for &t in track_ids {
        let n = tx.execute(
            "INSERT OR IGNORE INTO playlist_entries (playlist_id, track_id, position)
             VALUES (?1, ?2, ?3)",
            params![id, t, next],
        )?;
        if n == 1 {
            added += 1;
            added_ids.push(t);
            next += 1;
        } else {
            already += 1;
        }
    }
    if added > 0 {
        touch(&tx, id)?;
    }
    tx.commit()?;
    Ok(Added {
        added,
        already,
        added_ids,
        playlist: summary(conn, id)?,
    })
}

/// The entry IDs in order.
fn order(tx: &Transaction<'_>, id: i64) -> rusqlite::Result<Vec<i64>> {
    let mut stmt =
        tx.prepare("SELECT id FROM playlist_entries WHERE playlist_id = ?1 ORDER BY position")?;
    let ids = stmt
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(ids)
}

fn renumber(tx: &Transaction<'_>, ids: &[i64]) -> rusqlite::Result<()> {
    let mut stmt = tx.prepare("UPDATE playlist_entries SET position = ?2 WHERE id = ?1")?;
    for (i, e) in ids.iter().enumerate() {
        stmt.execute(params![e, i as i64])?;
    }
    Ok(())
}

/// Takes the entry out of the playlist. The song stays in the library.
pub fn remove(conn: &mut Connection, id: i64, entry_id: i64) -> Result<()> {
    exists(conn, id)?;
    let tx = conn.transaction()?;
    let n = tx.execute(
        "DELETE FROM playlist_entries WHERE id = ?1 AND playlist_id = ?2",
        params![entry_id, id],
    )?;
    if n == 0 {
        return Err(Error::NotFound(format!(
            "no entry {entry_id} in playlist {id}"
        )));
    }
    let ids = order(&tx, id)?;
    renumber(&tx, &ids)?;
    touch(&tx, id)?;
    tx.commit()?;
    Ok(())
}

/// Moves the entry to `to` (0-based, counted in the new order; past the end
/// means last).
pub fn move_entry(conn: &mut Connection, id: i64, entry_id: i64, to: usize) -> Result<()> {
    exists(conn, id)?;
    let tx = conn.transaction()?;
    let mut ids = order(&tx, id)?;
    let from = ids
        .iter()
        .position(|&e| e == entry_id)
        .ok_or_else(|| Error::NotFound(format!("no entry {entry_id} in playlist {id}")))?;
    let e = ids.remove(from);
    ids.insert(to.min(ids.len()), e);
    renumber(&tx, &ids)?;
    touch(&tx, id)?;
    tx.commit()?;
    Ok(())
}

/// Takes several entries out at once (a selection). Unknown entries are
/// skipped; the songs stay in the library. Returns how many went.
pub fn remove_many(conn: &mut Connection, id: i64, entry_ids: &[i64]) -> Result<usize> {
    exists(conn, id)?;
    let tx = conn.transaction()?;
    let mut n = 0;
    {
        let mut stmt =
            tx.prepare("DELETE FROM playlist_entries WHERE id = ?1 AND playlist_id = ?2")?;
        for e in entry_ids {
            n += stmt.execute(params![e, id])?;
        }
    }
    let ids = order(&tx, id)?;
    renumber(&tx, &ids)?;
    touch(&tx, id)?;
    tx.commit()?;
    Ok(n)
}

/// Moves several entries together into the gap before the entry at `slot`
/// (0-based, counted in the order before the move; past the end means
/// last). They keep their order among themselves.
pub fn move_entries(conn: &mut Connection, id: i64, entry_ids: &[i64], slot: usize) -> Result<()> {
    exists(conn, id)?;
    let tx = conn.transaction()?;
    let ids = order(&tx, id)?;
    let picked: std::collections::HashSet<i64> = entry_ids.iter().copied().collect();
    let known: std::collections::HashSet<i64> = ids.iter().copied().collect();
    for e in entry_ids {
        if !known.contains(e) {
            return Err(Error::NotFound(format!("no entry {e} in playlist {id}")));
        }
    }
    let slot = slot.min(ids.len());
    let moving: Vec<i64> = ids.iter().copied().filter(|e| picked.contains(e)).collect();
    // Where the gap lands once the moving entries are taken out.
    let at = ids[..slot].iter().filter(|e| !picked.contains(e)).count();
    let mut rest: Vec<i64> = ids
        .iter()
        .copied()
        .filter(|e| !picked.contains(e))
        .collect();
    rest.splice(at..at, moving);
    renumber(&tx, &rest)?;
    touch(&tx, id)?;
    tx.commit()?;
    Ok(())
}

/// A song taken out of a playlist, as it was, so it can go back (undo).
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Restore {
    pub track_id: i64,
    /// Where it was in the playlist (0-based, in the order before it left).
    pub position: usize,
    /// When it was first added, kept as it was.
    pub added_at: String,
}

/// Puts songs back where they were: each lands at its old position (the
/// ones that are still in the playlist are left alone). Returns how many
/// went back.
pub fn restore(conn: &mut Connection, id: i64, items: &[Restore]) -> Result<usize> {
    exists(conn, id)?;
    let tx = conn.transaction()?;
    for r in items {
        if tracks::get(&tx, r.track_id)?.is_none() {
            return Err(Error::Invalid(format!(
                "no song {} in the library",
                r.track_id
            )));
        }
    }
    let mut sorted: Vec<&Restore> = items.iter().collect();
    sorted.sort_by_key(|r| r.position);
    let mut ids = order(&tx, id)?;
    let mut n = 0;
    for r in sorted {
        let added = tx.execute(
            "INSERT OR IGNORE INTO playlist_entries (playlist_id, track_id, position, added_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![id, r.track_id, ids.len() as i64, r.added_at],
        )?;
        if added == 1 {
            let entry = tx.last_insert_rowid();
            ids.insert(r.position.min(ids.len()), entry);
            n += 1;
        }
    }
    renumber(&tx, &ids)?;
    if n > 0 {
        touch(&tx, id)?;
    }
    tx.commit()?;
    Ok(n)
}

/// Sets the whole order at once (undoing a reorder). `entry_ids` must be
/// exactly the playlist's entries, each once.
pub fn set_order(conn: &mut Connection, id: i64, entry_ids: &[i64]) -> Result<()> {
    exists(conn, id)?;
    let tx = conn.transaction()?;
    let mut have = order(&tx, id)?;
    let mut want = entry_ids.to_vec();
    have.sort_unstable();
    want.sort_unstable();
    if have != want {
        return Err(Error::Invalid(
            "the playlist has changed since; its order can't be set from an old list".into(),
        ));
    }
    renumber(&tx, entry_ids)?;
    touch(&tx, id)?;
    tx.commit()?;
    Ok(())
}

/// For each song, the playlists that hold it (by name). Songs in none are left out.
pub fn membership(conn: &Connection, track_ids: &[i64]) -> Result<Vec<(i64, Vec<Membership>)>> {
    let mut stmt = conn.prepare(
        "SELECT p.id, p.name FROM playlist_entries e JOIN playlists p ON p.id = e.playlist_id
         WHERE e.track_id = ?1 ORDER BY p.name COLLATE NOCASE, p.id",
    )?;
    let mut out = Vec::new();
    for &t in track_ids {
        let lists = stmt
            .query_map([t], |r| {
                Ok(Membership {
                    id: r.get(0)?,
                    name: r.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if !lists.is_empty() {
            out.push((t, lists));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use murmur_core::tracks::NewTrack;
    use murmur_core::Database;

    fn setup() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.migrate("playlists", MIGRATIONS).unwrap();
        db
    }

    fn song(conn: &Connection, id: &str, file: Option<&str>, dur: Option<f64>) -> i64 {
        tracks::insert_or_get(
            conn,
            &NewTrack {
                source: "youtube".into(),
                source_id: Some(id.into()),
                source_url: Some(format!("https://www.youtube.com/watch?v={id}")),
                title: format!("Song {id}"),
                file_path: file.map(str::to_string),
                duration: dur,
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id
    }

    fn titles(conn: &Connection, id: i64) -> Vec<String> {
        get(conn, id)
            .unwrap()
            .entries
            .into_iter()
            .map(|e| e.track.title)
            .collect()
    }

    #[test]
    fn descriptions_are_trimmed_capped_and_cleared() {
        let db = setup();
        let conn = db.conn();
        let p = create(&conn, "Gym").unwrap().id;
        let s = describe(&conn, p, "  Loud songs\nfor lifting \u{7}  ").unwrap();
        assert_eq!(s.description.as_deref(), Some("Loud songs\nfor lifting"));
        let long = describe(&conn, p, &"x".repeat(5000)).unwrap();
        assert_eq!(long.description.unwrap().chars().count(), MAX_DESCRIPTION);
        assert_eq!(describe(&conn, p, " \n ").unwrap().description, None);
        assert!(matches!(describe(&conn, 999, "x"), Err(Error::NotFound(_))));
    }

    #[test]
    fn names_are_cleaned_and_required() {
        assert_eq!(clean_name("  Gym \n mix ").unwrap(), "Gym mix");
        assert!(matches!(clean_name(" \t "), Err(Error::Invalid(_))));
        assert_eq!(clean_name(&"a".repeat(500)).unwrap().len(), MAX_NAME);
    }

    #[test]
    fn create_add_skip_duplicates_and_count() {
        let db = setup();
        let mut c = db.conn();
        let a = song(&c, "a", Some("C:/a.opus"), Some(100.0));
        let b = song(&c, "b", None, Some(50.5));
        let p = create(&c, "Gym").unwrap();
        assert_eq!(p.track_count, 0);
        let r = add(&mut c, p.id, &[a, b, a]).unwrap();
        assert_eq!((r.added, r.already), (2, 1));
        assert_eq!(r.added_ids, [a, b]);
        assert_eq!(r.playlist.track_count, 2);
        assert_eq!(r.playlist.downloaded_count, 1);
        assert_eq!(r.playlist.duration, 150.5);
        assert_eq!(r.playlist.covers.len(), 2);
        assert_eq!(r.playlist.covers[0].track_id, a);
        let again = add(&mut c, p.id, &[b]).unwrap();
        assert_eq!((again.added, again.already), (0, 1));
        assert_eq!(titles(&c, p.id), ["Song a", "Song b"]);
    }

    #[test]
    fn unknown_songs_and_playlists_are_refused() {
        let db = setup();
        let mut c = db.conn();
        let p = create(&c, "x").unwrap();
        assert!(matches!(add(&mut c, p.id, &[999]), Err(Error::Invalid(_))));
        assert!(matches!(add(&mut c, 42, &[]), Err(Error::NotFound(_))));
        assert!(matches!(rename(&c, 42, "y"), Err(Error::NotFound(_))));
        assert!(matches!(delete(&c, 42), Err(Error::NotFound(_))));
    }

    #[test]
    fn move_and_remove_keep_order() {
        let db = setup();
        let mut c = db.conn();
        let ids: Vec<i64> = ["a", "b", "c", "d"]
            .iter()
            .map(|s| song(&c, s, None, None))
            .collect();
        let p = create(&c, "x").unwrap();
        add(&mut c, p.id, &ids).unwrap();
        let entry = |c: &Connection, i: usize| get(c, p.id).unwrap().entries[i].entry_id;
        let d = entry(&c, 3);
        move_entry(&mut c, p.id, d, 0).unwrap();
        assert_eq!(titles(&c, p.id), ["Song d", "Song a", "Song b", "Song c"]);
        let first = entry(&c, 0);
        move_entry(&mut c, p.id, first, 99).unwrap();
        assert_eq!(titles(&c, p.id), ["Song a", "Song b", "Song c", "Song d"]);
        let b = entry(&c, 1);
        remove(&mut c, p.id, b).unwrap();
        assert_eq!(titles(&c, p.id), ["Song a", "Song c", "Song d"]);
        assert!(matches!(remove(&mut c, p.id, b), Err(Error::NotFound(_))));
        // Removing from a playlist leaves the song in the library.
        assert_eq!(tracks::count(&c).unwrap(), 4);
    }

    #[test]
    fn removed_songs_restore_to_their_old_places_and_order_resets() {
        let db = setup();
        let mut c = db.conn();
        let ids: Vec<i64> = ["a", "b", "c", "d", "e"]
            .iter()
            .map(|s| song(&c, s, None, None))
            .collect();
        let p = create(&c, "x").unwrap();
        add(&mut c, p.id, &ids).unwrap();
        let before = get(&c, p.id).unwrap().entries;
        // Take out b and d, noting where they were.
        let gone = [1usize, 3];
        let items: Vec<Restore> = gone
            .iter()
            .map(|&i| Restore {
                track_id: before[i].track.id,
                position: i,
                added_at: before[i].added_at.clone(),
            })
            .collect();
        let entry_ids: Vec<i64> = gone.iter().map(|&i| before[i].entry_id).collect();
        remove_many(&mut c, p.id, &entry_ids).unwrap();
        assert_eq!(titles(&c, p.id), ["Song a", "Song c", "Song e"]);
        assert_eq!(restore(&mut c, p.id, &items).unwrap(), 2);
        assert_eq!(
            titles(&c, p.id),
            ["Song a", "Song b", "Song c", "Song d", "Song e"]
        );
        let after = get(&c, p.id).unwrap().entries;
        assert_eq!(after[1].added_at, before[1].added_at);
        // Restoring again changes nothing: they're back already.
        assert_eq!(restore(&mut c, p.id, &items).unwrap(), 0);
        // The whole order can be set back from an earlier list.
        let mut reversed: Vec<i64> = after.iter().map(|e| e.entry_id).collect();
        reversed.reverse();
        set_order(&mut c, p.id, &reversed).unwrap();
        assert_eq!(
            titles(&c, p.id),
            ["Song e", "Song d", "Song c", "Song b", "Song a"]
        );
        // A list that no longer matches is refused.
        assert!(matches!(
            set_order(&mut c, p.id, &reversed[1..]),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn several_entries_move_and_go_together() {
        let db = setup();
        let mut c = db.conn();
        let ids: Vec<i64> = ["a", "b", "c", "d", "e"]
            .iter()
            .map(|s| song(&c, s, None, None))
            .collect();
        let p = create(&c, "x").unwrap();
        add(&mut c, p.id, &ids).unwrap();
        let entries: Vec<i64> = get(&c, p.id)
            .unwrap()
            .entries
            .iter()
            .map(|e| e.entry_id)
            .collect();
        // a and c, dropped in the gap before e: b d a c e.
        move_entries(&mut c, p.id, &[entries[2], entries[0]], 4).unwrap();
        assert_eq!(
            titles(&c, p.id),
            ["Song b", "Song d", "Song a", "Song c", "Song e"]
        );
        // To the top, then past the end.
        move_entries(&mut c, p.id, &[entries[3], entries[4]], 0).unwrap();
        assert_eq!(
            titles(&c, p.id),
            ["Song d", "Song e", "Song b", "Song a", "Song c"]
        );
        move_entries(&mut c, p.id, &[entries[3]], 99).unwrap();
        assert_eq!(
            titles(&c, p.id),
            ["Song e", "Song b", "Song a", "Song c", "Song d"]
        );
        assert!(matches!(
            move_entries(&mut c, p.id, &[9999], 0),
            Err(Error::NotFound(_))
        ));
        assert_eq!(
            remove_many(&mut c, p.id, &[entries[0], entries[1], 9999]).unwrap(),
            2
        );
        assert_eq!(titles(&c, p.id), ["Song e", "Song c", "Song d"]);
        assert_eq!(tracks::count(&c).unwrap(), 5);
    }

    #[test]
    fn streaming_song_leaving_the_library_leaves_its_playlists() {
        let db = setup();
        let mut c = db.conn();
        let a = song(&c, "a", None, None);
        let b = song(&c, "b", Some("C:/b.opus"), None);
        let p = create(&c, "x").unwrap();
        add(&mut c, p.id, &[a, b]).unwrap();
        tracks::remove_streaming(&c, a).unwrap();
        assert_eq!(titles(&c, p.id), ["Song b"]);
    }

    #[test]
    fn deleting_a_playlist_keeps_the_songs() {
        let db = setup();
        let mut c = db.conn();
        let a = song(&c, "a", Some("C:/a.opus"), None);
        let p = create(&c, "x").unwrap();
        add(&mut c, p.id, &[a]).unwrap();
        delete(&c, p.id).unwrap();
        assert!(list(&c).unwrap().is_empty());
        assert_eq!(tracks::count(&c).unwrap(), 1);
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM playlist_entries", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn membership_lists_playlists_by_name() {
        let db = setup();
        let mut c = db.conn();
        let a = song(&c, "a", None, None);
        let b = song(&c, "b", None, None);
        let gym = create(&c, "gym").unwrap();
        let chill = create(&c, "Chill").unwrap();
        add(&mut c, gym.id, &[a]).unwrap();
        add(&mut c, chill.id, &[a]).unwrap();
        let m = membership(&c, &[a, b]).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].0, a);
        let names: Vec<_> = m[0].1.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["Chill", "gym"]);
        let listed: Vec<_> = list(&c).unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(listed, ["Chill", "gym"]);
    }

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];

    #[test]
    fn a_playlist_can_have_its_own_picture() {
        let db = setup();
        let c = db.conn();
        let p = create(&c, "x").unwrap();
        assert_eq!(p.picture, None);
        assert_eq!(picture(&c, p.id).unwrap(), None);

        let s = set_picture(&c, p.id, PNG).unwrap();
        assert_eq!(s.picture, Some(1));
        let (mime, data) = picture(&c, p.id).unwrap().unwrap();
        assert_eq!((mime.as_str(), data.as_slice()), ("image/png", PNG));
        // A new picture is a new version, so its address changes.
        assert_eq!(set_picture(&c, p.id, PNG).unwrap().picture, Some(2));

        // Only real pictures, judged by their bytes.
        assert!(matches!(
            set_picture(&c, p.id, b"<svg onload=alert(1)>"),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(set_picture(&c, p.id, &[]), Err(Error::Invalid(_))));
        let mut big = PNG.to_vec();
        big.resize(MAX_PICTURE + 1, 0);
        assert!(matches!(
            set_picture(&c, p.id, &big),
            Err(Error::Invalid(_))
        ));
        assert_eq!(get(&c, p.id).unwrap().summary.picture, Some(2), "kept");
        assert!(matches!(set_picture(&c, 99, PNG), Err(Error::NotFound(_))));

        // Back to the cover from the songs.
        assert_eq!(clear_picture(&c, p.id).unwrap().picture, None);
        assert_eq!(picture(&c, p.id).unwrap(), None);
        // Deleting the playlist takes the picture with it.
        set_picture(&c, p.id, PNG).unwrap();
        delete(&c, p.id).unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM playlist_images", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn picture_types_are_told_by_their_bytes() {
        assert_eq!(picture_type(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(picture_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(picture_type(b"GIF89a.."), Some("image/gif"));
        assert_eq!(picture_type(b"<html>"), None);
    }
}
