//! What is known about each song's own source: whether its link
//! still leads to the song, and what the site called it when last looked at.
//! Also moves a song to another link, when the user picked another copy of
//! it, without losing what hangs on the song (plays, rating, playlists).

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::tracks;

/// The facts about a song's current link.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Known {
    pub source_url: String,
    pub gone_since: Option<String>,
    /// Why, as the site said it: `removed` or `private`.
    pub gone_note: Option<String>,
    pub title: Option<String>,
    pub author: Option<String>,
    pub new_title: Option<String>,
    pub new_author: Option<String>,
}

/// What's known about the link the song has now (not one it had before).
pub fn get(conn: &Connection, track_id: i64) -> rusqlite::Result<Option<Known>> {
    conn.query_row(
        "SELECT s.source_url, s.gone_since, s.gone_note, s.title, s.author, s.new_title, s.new_author
           FROM track_sources s JOIN tracks t ON t.id = s.track_id
          WHERE s.track_id = ?1 AND s.source_url = t.source_url",
        [track_id],
        |r| {
            Ok(Known {
                source_url: r.get(0)?,
                gone_since: r.get(1)?,
                gone_note: r.get(2)?,
                title: r.get(3)?,
                author: r.get(4)?,
                new_title: r.get(5)?,
                new_author: r.get(6)?,
            })
        },
    )
    .optional()
}

/// Keeps what a look at the source found; it counts as looked at now.
pub fn save(conn: &Connection, track_id: i64, k: &Known) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO track_sources
            (track_id, source_url, gone_since, gone_note, title, author, new_title, new_author)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            track_id,
            k.source_url,
            k.gone_since,
            k.gone_note,
            k.title,
            k.author,
            k.new_title,
            k.new_author
        ],
    )?;
    Ok(())
}

/// The next song whose link is due a look: `(id, link)`. Streaming songs
/// come first (with no file, a removed source means no song), then ones
/// never looked at, then the longest ago.
///
/// A link that works is looked at again after two weeks (a month for a song
/// with its own file); one that's gone every day at first, to notice it
/// coming back, and weekly once it has been gone for two weeks.
///
/// `skip`: songs whose site didn't answer lately, so they don't hold up the
/// others.
pub fn next_due(conn: &Connection, skip: &[i64]) -> rusqlite::Result<Option<(i64, String)>> {
    conn.query_row(
        "SELECT t.id, t.source_url FROM tracks t
           LEFT JOIN track_sources s ON s.track_id = t.id AND s.source_url = t.source_url
          WHERE t.hidden = 0 AND t.source_url IS NOT NULL
            AND t.source IN ('youtube', 'soundcloud')
            AND t.id NOT IN (SELECT value FROM json_each(?1))
            AND (s.track_id IS NULL
                 OR datetime(s.checked_at) <= datetime('now', CASE
                      WHEN s.gone_since IS NULL AND t.file_path IS NULL THEN '-14 days'
                      WHEN s.gone_since IS NULL THEN '-30 days'
                      WHEN datetime(s.gone_since) > datetime('now', '-14 days') THEN '-1 day'
                      ELSE '-7 days' END))
          ORDER BY s.checked_at IS NOT ?2, t.file_path IS NOT NULL,
                   s.track_id IS NOT NULL, s.checked_at, t.id
          LIMIT 1",
        params![serde_json::to_string(skip).expect("json"), SOON],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// `checked_at` of a link someone has reason to doubt: it's looked at next.
const SOON: &str = "1970-01-01T00:00:00Z";

/// Puts a song's link at the front of the queue to be looked at: it just
/// failed to play, or played though it was marked as gone. This only asks for
/// a look; the mark is the look's to set or take away. A link looked at in
/// the last few hours is left alone, so replaying a song asks nothing extra.
pub fn look_soon(conn: &Connection, track_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE track_sources SET checked_at = ?2
          WHERE track_id = ?1 AND datetime(checked_at) <= datetime('now', '-6 hours')
            AND source_url = (SELECT source_url FROM tracks WHERE id = ?1)",
        params![track_id, SOON],
    )?;
    // Never looked at, or looked at on a link it no longer has.
    conn.execute(
        "INSERT OR REPLACE INTO track_sources (track_id, source_url, checked_at)
         SELECT t.id, t.source_url, ?2 FROM tracks t
          WHERE t.id = ?1 AND t.source_url IS NOT NULL
            AND t.source IN ('youtube', 'soundcloud')
            AND NOT EXISTS (SELECT 1 FROM track_sources s
                             WHERE s.track_id = t.id AND s.source_url = t.source_url)",
        params![track_id, SOON],
    )?;
    Ok(())
}

/// Another copy of a song to play it from.
#[derive(Debug, Clone, PartialEq)]
pub struct NewSource {
    pub source: String,
    pub source_id: Option<String>,
    /// Cleaned by `source_url::clean`.
    pub source_url: String,
    pub cover_url: Option<String>,
}

/// The link a song had before it moved, for Undo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OldSource {
    pub source: String,
    pub source_id: Option<String>,
    pub source_url: Option<String>,
    pub cover_url: Option<String>,
    pub known: Option<Known>,
}

#[derive(Debug, thiserror::Error)]
pub enum MoveError {
    #[error("that song isn't in the library")]
    NotFound,
    #[error("that copy is already in your library as another song")]
    Taken(i64),
    #[error(transparent)]
    Db(#[from] rusqlite::Error),
}

fn put(conn: &Connection, id: i64, to: &NewSource) -> Result<(), MoveError> {
    let holder = tracks::find_song(
        conn,
        &to.source,
        to.source_id.as_deref(),
        Some(&to.source_url),
    )?;
    if let Some(other) = holder.filter(|t| t.id != id) {
        return Err(MoveError::Taken(other.id));
    }
    conn.execute(
        "UPDATE tracks SET source = ?2, source_id = ?3, source_url = ?4, cover_url = ?5
          WHERE id = ?1",
        params![id, to.source, to.source_id, to.source_url, to.cover_url],
    )?;
    // Both are about the old link: the new one is asked afresh.
    conn.execute("DELETE FROM track_releases WHERE track_id = ?1", [id])?;
    conn.execute("DELETE FROM track_sources WHERE track_id = ?1", [id])?;
    Ok(())
}

/// Plays a song from another link from now on. The song keeps its ID, so
/// its plays, rating and places in playlists stay, and its details don't
/// change. The old link still finds the song, so it isn't added twice.
pub fn move_to(conn: &Connection, id: i64, to: &NewSource) -> Result<OldSource, MoveError> {
    let t = tracks::get(conn, id)?.ok_or(MoveError::NotFound)?;
    let old = OldSource {
        source: t.source,
        source_id: t.source_id,
        source_url: t.source_url,
        cover_url: t.cover_url,
        known: get(conn, id)?,
    };
    let tx = conn.unchecked_transaction()?;
    let to = NewSource {
        // A copy with no picture keeps the one the song has.
        cover_url: to.cover_url.clone().or(old.cover_url.clone()),
        ..to.clone()
    };
    put(&tx, id, &to)?;
    if old.source_url.is_some() {
        tracks::link(
            &tx,
            id,
            &old.source,
            old.source_id.as_deref(),
            old.source_url.as_deref(),
        )?;
    }
    tx.commit()?;
    Ok(old)
}

/// Puts a song back on the link it had.
pub fn move_back(conn: &Connection, id: i64, old: &OldSource) -> Result<(), MoveError> {
    let Some(url) = old.source_url.clone() else {
        return Err(MoveError::NotFound);
    };
    let tx = conn.unchecked_transaction()?;
    put(
        &tx,
        id,
        &NewSource {
            source: old.source.clone(),
            source_id: old.source_id.clone(),
            source_url: url.clone(),
            cover_url: old.cover_url.clone(),
        },
    )?;
    tx.execute(
        "DELETE FROM track_links WHERE track_id = ?1 AND source_url = ?2",
        params![id, url],
    )?;
    if let Some(k) = &old.known {
        save(&tx, id, k)?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracks::NewTrack;
    use crate::Database;

    fn song(conn: &Connection, id: &str, file: Option<&str>) -> i64 {
        tracks::insert_or_get(
            conn,
            &NewTrack {
                source: "youtube".into(),
                source_id: Some(id.into()),
                source_url: Some(format!("https://www.youtube.com/watch?v={id}")),
                title: id.into(),
                file_path: file.map(str::to_string),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id
    }

    fn known(id: &str, gone: Option<&str>) -> Known {
        Known {
            source_url: format!("https://www.youtube.com/watch?v={id}"),
            gone_since: gone.map(str::to_string),
            ..Default::default()
        }
    }

    fn copy(id: &str) -> NewSource {
        NewSource {
            source: "youtube".into(),
            source_id: Some(id.into()),
            source_url: format!("https://music.youtube.com/watch?v={id}"),
            cover_url: Some("https://x/new.jpg".into()),
        }
    }

    #[test]
    fn a_song_is_gone_only_without_a_file_and_only_for_the_link_it_has() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.opus");
        std::fs::write(&file, b"x").unwrap();
        let streaming = song(&conn, "aaaaaaaaaaa", None);
        let saved = song(&conn, "bbbbbbbbbbb", file.to_str());
        for (id, name) in [(streaming, "aaaaaaaaaaa"), (saved, "bbbbbbbbbbb")] {
            save(&conn, id, &known(name, Some("2026-12-01T00:00:00Z"))).unwrap();
        }
        let gone = |id| tracks::get(&conn, id).unwrap().unwrap().source_gone;
        assert!(gone(streaming));
        assert!(!gone(saved), "its file still plays");
        std::fs::remove_file(&file).unwrap();
        assert!(gone(saved), "neither file nor source");
        // Facts about another link don't count.
        save(&conn, streaming, &known("zzzzzzzzzzz", Some("2026-12-01"))).unwrap();
        assert!(!gone(streaming));
        assert_eq!(get(&conn, streaming).unwrap(), None);
    }

    #[test]
    fn a_doubted_link_is_looked_at_next_but_not_over_and_over() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        let first = song(&conn, "aaaaaaaaaaa", None);
        let failed = song(&conn, "bbbbbbbbbbb", None);
        let next = || next_due(&conn, &[]).unwrap().map(|d| d.0);
        assert_eq!(next(), Some(first));
        // Never looked at: straight to the front.
        look_soon(&conn, failed).unwrap();
        assert_eq!(next(), Some(failed));
        save(&conn, failed, &known("bbbbbbbbbbb", None)).unwrap();
        assert_eq!(next(), Some(first));
        // Just looked at: failing again asks nothing extra.
        look_soon(&conn, failed).unwrap();
        assert_eq!(next(), Some(first));
        conn.execute(
            "UPDATE track_sources SET checked_at = datetime('now', '-7 hours')",
            [],
        )
        .unwrap();
        look_soon(&conn, failed).unwrap();
        assert_eq!(next(), Some(failed));
        // Asking says nothing about the song itself.
        assert!(!tracks::get(&conn, failed).unwrap().unwrap().source_gone);
    }

    #[test]
    fn a_moved_song_keeps_its_id_and_goes_back() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        let id = song(&conn, "aaaaaaaaaaa", None);
        let other = song(&conn, "ccccccccccc", None);
        save(
            &conn,
            id,
            &known("aaaaaaaaaaa", Some("2026-12-01T00:00:00Z")),
        )
        .unwrap();

        assert!(matches!(
            move_to(&conn, id, &copy("ccccccccccc")),
            Err(MoveError::Taken(t)) if t == other
        ));

        let old = move_to(&conn, id, &copy("bbbbbbbbbbb")).unwrap();
        let t = tracks::get(&conn, id).unwrap().unwrap();
        assert_eq!(t.source_id.as_deref(), Some("bbbbbbbbbbb"));
        assert_eq!(t.cover_url.as_deref(), Some("https://x/new.jpg"));
        assert!(!t.source_gone);
        let found = tracks::find_song(&conn, "youtube", Some("aaaaaaaaaaa"), None).unwrap();
        assert_eq!(found.unwrap().id, id, "the old link still finds the song");

        move_back(&conn, id, &old).unwrap();
        let t = tracks::get(&conn, id).unwrap().unwrap();
        assert_eq!(t.source_id.as_deref(), Some("aaaaaaaaaaa"));
        assert!(t.source_gone, "it's still gone there");
        assert!(
            tracks::find_song(&conn, "youtube", Some("bbbbbbbbbbb"), None)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn streaming_songs_are_looked_at_first_and_not_again_too_soon() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();
        let saved = song(&conn, "bbbbbbbbbbb", Some("/nowhere/b.opus"));
        let streaming = song(&conn, "aaaaaaaaaaa", None);
        let next = || next_due(&conn, &[]).unwrap().map(|(id, _)| id);
        assert_eq!(next(), Some(streaming));
        let past = next_due(&conn, &[streaming]).unwrap().map(|(id, _)| id);
        assert_eq!(past, Some(saved), "one that can't be asked holds up none");
        save(&conn, streaming, &known("aaaaaaaaaaa", None)).unwrap();
        assert_eq!(next(), Some(saved));
        save(&conn, saved, &known("bbbbbbbbbbb", None)).unwrap();
        assert_eq!(next(), None);
        let ago = |id: i64, days: i64| {
            conn.execute(
                "UPDATE track_sources SET checked_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?2)
                  WHERE track_id = ?1",
                params![id, format!("-{days} days")],
            )
            .unwrap();
        };
        ago(saved, 20);
        assert_eq!(next(), None, "a song with its own file waits a month");
        ago(streaming, 15);
        assert_eq!(next(), Some(streaming));
    }
}
