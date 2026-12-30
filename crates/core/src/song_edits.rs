//! What the user changed about a song's details, for whatever follows them
//! (auto-organize keeps the song's file in the folder its details say).
//!
//! The modules that let the user change details (Edit tags, Look up
//! metadata, artist credits) note it here, and never what Murmur fills in by
//! itself. Two things are kept:
//!
//! - `song_edits`: songs changed, or put back by an Undo, since a follower
//!   last looked.
//! - `artist_picks`: artists the user gave a song, with the album artist its
//!   file had then. That album artist is about the old artist, so it no longer
//!   says whose song it is; one set later does.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};

/// An artist line the user gave a song.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistPick {
    /// As the app shows it: "A, B".
    pub line: String,
    /// The first artist, which the line alone can't always tell ("Tyler, The
    /// Creator").
    pub first: String,
    /// The file's album artist that the pick stands above; empty when it
    /// stands above none.
    pub over: String,
}

/// A song waiting for a follower.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    pub track_id: i64,
    /// Milliseconds since 1970; tells a later change from the one seen.
    pub at: i64,
    /// Changes made, and changes an earlier look had dealt with that were
    /// taken back since.
    pub edits: i64,
    pub undone: i64,
    /// Times a follower couldn't deal with it (the file was in use).
    pub tries: i64,
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// The user changed the song's details.
pub fn edited(conn: &Connection, track_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO song_edits (track_id, at, edits) VALUES (?1, ?2, 1)
         ON CONFLICT (track_id) DO UPDATE SET
             at = max(excluded.at, song_edits.at + 1), edits = edits + 1, undone = 0, tries = 0",
        params![track_id, now_ms()],
    )?;
    Ok(())
}

/// The user took a change back. One nobody dealt with yet just goes.
pub fn undone(conn: &Connection, track_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO song_edits (track_id, at, undone) VALUES (?1, ?2, 1)
         ON CONFLICT (track_id) DO UPDATE SET
             at = max(excluded.at, song_edits.at + 1), tries = 0,
             undone = undone + (edits = 0), edits = max(edits - 1, 0)",
        params![track_id, now_ms()],
    )?;
    conn.execute(
        "DELETE FROM song_edits WHERE track_id = ?1 AND edits = 0 AND undone = 0",
        [track_id],
    )?;
    Ok(())
}

/// Every song waiting, longest first.
pub fn waiting(conn: &Connection) -> rusqlite::Result<Vec<Waiting>> {
    let mut st = conn.prepare(
        "SELECT track_id, at, edits, undone, tries FROM song_edits ORDER BY at, track_id",
    )?;
    let rows = st.query_map([], |r| {
        Ok(Waiting {
            track_id: r.get(0)?,
            at: r.get(1)?,
            edits: r.get(2)?,
            undone: r.get(3)?,
            tries: r.get(4)?,
        })
    })?;
    rows.collect()
}

/// Dealt with, unless it changed again meanwhile.
pub fn dealt_with(conn: &Connection, w: &Waiting) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM song_edits WHERE track_id = ?1 AND at = ?2",
        params![w.track_id, w.at],
    )?;
    Ok(())
}

/// Couldn't be dealt with now: it waits for another try.
pub fn try_again(conn: &Connection, w: &Waiting) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE song_edits SET tries = tries + 1 WHERE track_id = ?1 AND at = ?2",
        params![w.track_id, w.at],
    )?;
    Ok(())
}

/// Nothing waits any more: only later changes count.
pub fn forget_waiting(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM song_edits", [])?;
    Ok(())
}

/// Keeps the artists the user gave a song. `over` is its file's album artist,
/// when that wasn't chosen along with them.
pub fn pick_artists(
    conn: &Connection,
    track_id: i64,
    line: &str,
    first: &str,
    over: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO artist_picks (track_id, line, first, over) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (track_id, line) DO UPDATE SET first = excluded.first, over = excluded.over",
        params![track_id, line, first, over.unwrap_or_default()],
    )?;
    Ok(())
}

/// The user set the song's album artist, so from now on that one counts.
/// A pick already kept needs nothing: it stands above another album artist.
pub fn chose_album_artist(
    conn: &Connection,
    track_id: i64,
    line: &str,
    first: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO artist_picks (track_id, line, first, over) VALUES (?1, ?2, ?3, '')",
        params![track_id, line, first],
    )?;
    Ok(())
}

/// The artists picked for each song's current artist line.
pub fn picks(conn: &Connection) -> rusqlite::Result<HashMap<i64, ArtistPick>> {
    let mut st = conn.prepare(
        "SELECT p.track_id, p.line, p.first, p.over FROM artist_picks p
         JOIN tracks t ON t.id = p.track_id AND t.artist = p.line",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get(0)?,
            ArtistPick {
                line: r.get(1)?,
                first: r.get(2)?,
                over: r.get(3)?,
            },
        ))
    })?;
    rows.collect()
}

/// A song's file just changed because of Murmur itself: the organize runs
/// that moved it still count as leaving it alone, so they can be undone. A
/// file another program changed isn't followed.
pub(crate) fn file_followed(
    conn: &Connection,
    stored_path: &str,
    was: (i64, i64),
    now: (i64, i64),
) -> rusqlite::Result<()> {
    let organized = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'organize_moves'",
            [],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if organized {
        conn.execute(
            "UPDATE organize_moves SET size = ?4, modified_ns = ?5
              WHERE state = 'done' AND size = ?2 AND modified_ns = ?3
                AND track_id IN (SELECT id FROM tracks WHERE file_path = ?1)",
            params![stored_path, was.0, was.1, now.0, now.1],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracks::{self, NewTrack};
    use crate::Database;

    fn song(db: &Database) -> i64 {
        tracks::insert_or_get(
            &db.conn(),
            &NewTrack {
                source: "local".into(),
                title: "Glass".into(),
                artist: Some("Otuka".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id
    }

    #[test]
    fn an_edit_taken_back_before_anyone_looked_leaves_nothing() {
        let db = Database::open_in_memory().unwrap();
        let id = song(&db);
        let conn = db.conn();
        edited(&conn, id).unwrap();
        edited(&conn, id).unwrap();
        undone(&conn, id).unwrap();
        let w = waiting(&conn).unwrap();
        assert_eq!((w[0].edits, w[0].undone), (1, 0));
        undone(&conn, id).unwrap();
        assert!(waiting(&conn).unwrap().is_empty());
    }

    #[test]
    fn edits_dealt_with_then_taken_back_are_counted() {
        let db = Database::open_in_memory().unwrap();
        let id = song(&db);
        let conn = db.conn();
        edited(&conn, id).unwrap();
        dealt_with(&conn, &waiting(&conn).unwrap()[0]).unwrap();
        undone(&conn, id).unwrap();
        undone(&conn, id).unwrap();
        assert_eq!(waiting(&conn).unwrap()[0].undone, 2);
        // A change after that is what counts.
        edited(&conn, id).unwrap();
        let w = waiting(&conn).unwrap();
        assert_eq!((w[0].edits, w[0].undone), (1, 0));
    }

    #[test]
    fn a_change_made_meanwhile_still_waits() {
        let db = Database::open_in_memory().unwrap();
        let id = song(&db);
        let conn = db.conn();
        edited(&conn, id).unwrap();
        let seen = waiting(&conn).unwrap().remove(0);
        edited(&conn, id).unwrap();
        dealt_with(&conn, &seen).unwrap();
        assert_eq!(waiting(&conn).unwrap().len(), 1);
    }

    #[test]
    fn a_pick_counts_only_while_the_song_has_those_artists() {
        let db = Database::open_in_memory().unwrap();
        let id = song(&db);
        let conn = db.conn();
        pick_artists(&conn, id, "Lucy", "Lucy", Some("Otuka")).unwrap();
        assert!(picks(&conn).unwrap().is_empty());
        tracks::rename(&conn, id, "Glass", Some("Lucy")).unwrap();
        assert_eq!(picks(&conn).unwrap()[&id].over, "Otuka");
    }
}
