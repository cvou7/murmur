//! The `ratings` table: one row per library song that has a rating or is
//! set to "don't count". Ratings are stored in tenths (0 to 100), so 7.4 is
//! exactly 74 and never a rounding error.

use std::collections::HashMap;

use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::score;

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "song ratings",
        sql: "
    CREATE TABLE ratings (
        track_id INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        -- Tenths: 74 is 7.4. NULL when unrated.
        rating   INTEGER CHECK (rating BETWEEN 0 AND 100),
        -- 0 when the song is set to \"don't count\" in album scores.
        counts   INTEGER NOT NULL DEFAULT 1,
        rated_at TEXT
    );
",
    },
    Migration {
        version: 2,
        name: "no 0.0 ratings",
        sql: "
    -- There is no 0.0: 0 means unrated.
    UPDATE ratings SET rating = NULL, rated_at = NULL WHERE rating = 0;
    DELETE FROM ratings WHERE rating IS NULL AND counts = 1;
",
    },
];

#[derive(Debug)]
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

/// A song's rating as the API shows it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Rating {
    pub track_id: i64,
    /// 0.0 to 10.0, or null when unrated.
    pub rating: Option<f64>,
    pub counts: bool,
}

fn points(tenths: Option<i64>) -> Option<f64> {
    tenths.map(|t| t as f64 / 10.0)
}

/// A rating from the UI in tenths: 0 to 10, rounded to one decimal.
pub fn tenths(rating: f64) -> Result<u8> {
    if !rating.is_finite() || !(0.0..=10.0).contains(&rating) {
        return Err(Error::Invalid("a rating is a number from 0 to 10".into()));
    }
    Ok((rating * 10.0).round() as u8)
}

/// Every song with a rating or set to "don't count".
pub fn all(conn: &Connection) -> Result<Vec<Rating>> {
    let mut stmt =
        conn.prepare("SELECT track_id, rating, counts FROM ratings ORDER BY track_id")?;
    let rows = stmt.query_map([], |r| {
        Ok(Rating {
            track_id: r.get(0)?,
            rating: points(r.get(1)?),
            counts: r.get::<_, i64>(2)? != 0,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get(conn: &Connection, track_id: i64) -> Result<Rating> {
    let row: Option<(Option<i64>, i64)> = conn
        .query_row(
            "SELECT rating, counts FROM ratings WHERE track_id = ?1",
            [track_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match row {
        Some((rating, counts)) => Rating {
            track_id,
            rating: points(rating),
            counts: counts != 0,
        },
        None => Rating {
            track_id,
            rating: None,
            counts: true,
        },
    })
}

/// What to change on some songs. `None` leaves that part as it is.
#[derive(Debug, Default)]
pub struct Change {
    /// `Some(None)` clears the rating.
    pub rating: Option<Option<u8>>,
    pub counts: Option<bool>,
}

/// Changes the songs' ratings together, all or nothing. Every song must be
/// in the library.
pub fn set(conn: &mut Connection, track_ids: &[i64], change: &Change) -> Result<Vec<Rating>> {
    if track_ids.is_empty() {
        return Err(Error::Invalid("no songs given".into()));
    }
    if change.rating.is_none() && change.counts.is_none() {
        return Err(Error::Invalid(
            "nothing to change: give a rating or counts".into(),
        ));
    }
    let tx = conn.transaction()?;
    for &id in track_ids {
        let exists: bool = tx
            .query_row("SELECT 1 FROM tracks WHERE id = ?1", [id], |_| Ok(()))
            .optional()?
            .is_some();
        if !exists {
            return Err(Error::NotFound(format!("no song {id} in the library")));
        }
        tx.execute(
            "INSERT INTO ratings (track_id) VALUES (?1) ON CONFLICT (track_id) DO NOTHING",
            [id],
        )?;
        if let Some(r) = change.rating {
            tx.execute(
                "UPDATE ratings SET rating = ?2,
                    rated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                 WHERE track_id = ?1",
                params![id, r],
            )?;
        }
        if let Some(c) = change.counts {
            tx.execute(
                "UPDATE ratings SET counts = ?2 WHERE track_id = ?1",
                params![id, c],
            )?;
        }
        // A row that says nothing a missing row wouldn't.
        tx.execute(
            "DELETE FROM ratings WHERE track_id = ?1 AND rating IS NULL AND counts = 1",
            [id],
        )?;
    }
    tx.commit()?;
    track_ids.iter().map(|&id| get(conn, id)).collect()
}

/// Gives each song its own rating, all or nothing (battle mode's
/// suggestions, once the user accepts them). Every song must be in the
/// library; a song listed twice keeps the last rating.
pub fn set_each(conn: &mut Connection, each: &[(i64, u8)]) -> Result<Vec<Rating>> {
    if each.is_empty() {
        return Err(Error::Invalid("no songs given".into()));
    }
    let tx = conn.transaction()?;
    for &(id, rating) in each {
        let exists: bool = tx
            .query_row("SELECT 1 FROM tracks WHERE id = ?1", [id], |_| Ok(()))
            .optional()?
            .is_some();
        if !exists {
            return Err(Error::NotFound(format!("no song {id} in the library")));
        }
        tx.execute(
            "INSERT INTO ratings (track_id, rating, rated_at)
             VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
             ON CONFLICT (track_id) DO UPDATE SET rating = excluded.rating,
                 rated_at = excluded.rated_at",
            params![id, rating],
        )?;
    }
    tx.commit()?;
    each.iter().map(|&(id, _)| get(conn, id)).collect()
}

/// Ratings and "don't count" for some songs, by library ID.
fn for_songs(conn: &Connection) -> Result<HashMap<i64, (Option<u8>, bool)>> {
    let mut stmt = conn.prepare("SELECT track_id, rating, counts FROM ratings")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            (r.get::<_, Option<u8>>(1)?, r.get::<_, i64>(2)? != 0),
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// One song of a release as the UI lists it: its library entry, when it
/// has one, and its length.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
pub struct ReleaseSong {
    pub track_id: Option<i64>,
    pub duration: Option<f64>,
}

/// The score of a release from its full track list: songs not in the
/// library are unrated songs that count.
pub fn release_score(conn: &Connection, songs: &[ReleaseSong]) -> Result<score::Score> {
    let known = for_songs(conn)?;
    let list: Vec<score::Song> = songs
        .iter()
        .map(|s| {
            let (rating, counts) = s
                .track_id
                .and_then(|id| known.get(&id).copied())
                .unwrap_or((None, true));
            score::Song {
                rating,
                counts,
                duration: s.duration,
            }
        })
        .collect();
    Ok(score::album(&list))
}

/// One album (or the singles) in an artist's score.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AlbumScore {
    /// The album's name; null for the singles.
    pub album: Option<String>,
    #[serde(flatten)]
    pub score: score::Score,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ArtistScore {
    pub score: Option<f64>,
    /// Albums and singles with a score, best first.
    pub albums: Vec<AlbumScore>,
}

/// Normalizes a name for comparing: trimmed, lower case, inner spaces single.
fn key(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The main artists of an artist line: what comes before "feat." and the
/// like, split at `;`, `,` and `&`. The whole line counts too, for names
/// such as "Tyler, The Creator".
pub fn main_artists(line: &str) -> Vec<String> {
    let lower = line.to_lowercase();
    let cut = [
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        " featuring ",
        " (feat",
        " (ft",
        " with ",
    ]
    .iter()
    .filter_map(|m| lower.find(m))
    .min()
    .unwrap_or(line.len());
    let main = &line[..cut];
    let mut out = vec![key(main)];
    for part in main.split([';', ',', '&']) {
        let k = key(part);
        if !k.is_empty() && !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

/// An artist's score from their songs in the library, grouped by the album
/// tag. Songs with no album, or whose album is just their own title (how
/// sites list singles), are the singles group. Only songs where the artist
/// is a main artist count: a feature on someone else's song doesn't.
pub fn artist_score(conn: &Connection, name: &str) -> Result<ArtistScore> {
    let want = key(name);
    if want.is_empty() {
        return Err(Error::Invalid("an artist name is needed".into()));
    }
    let known = for_songs(conn)?;
    let mut stmt = conn.prepare(
        "SELECT id, title, artist, album, duration FROM tracks WHERE artist IS NOT NULL",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<f64>>(4)?,
        ))
    })?;
    // Album key -> (name as first seen, songs). Singles under None.
    let mut groups: Vec<(Option<String>, String, Vec<score::Song>)> = Vec::new();
    for row in rows {
        let (id, title, artist, album, duration) = row?;
        if !main_artists(&artist).contains(&want) {
            continue;
        }
        let album = album
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty() && key(a) != key(&title));
        let k = album.as_deref().map(key).unwrap_or_default();
        let (rating, counts) = known.get(&id).copied().unwrap_or((None, true));
        let song = score::Song {
            rating,
            counts,
            duration,
        };
        match groups
            .iter_mut()
            .find(|g| g.1 == k && g.0.is_some() == album.is_some())
        {
            Some(g) => g.2.push(song),
            None => groups.push((album, k, vec![song])),
        }
    }
    let lists: Vec<Vec<score::Song>> = groups.iter().map(|g| g.2.clone()).collect();
    let (total, _) = score::artist(&lists);
    let mut albums: Vec<AlbumScore> = groups
        .into_iter()
        .map(|(album, _, songs)| AlbumScore {
            album,
            score: score::album(&songs),
        })
        .filter(|a| a.score.score.is_some())
        .collect();
    albums.sort_by(|a, b| {
        b.score
            .score
            .partial_cmp(&a.score.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(ArtistScore {
        score: total,
        albums,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE tracks (id INTEGER PRIMARY KEY, title TEXT NOT NULL, artist TEXT, album TEXT, duration REAL);",
        )
        .unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(MIGRATIONS[0].sql).unwrap();
        tx.commit().unwrap();
        c
    }

    fn track(c: &Connection, id: i64, title: &str, artist: &str, album: Option<&str>, d: f64) {
        c.execute(
            "INSERT INTO tracks (id, title, artist, album, duration) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, title, artist, album, d],
        )
        .unwrap();
    }

    fn rate(c: &mut Connection, id: i64, r: f64) {
        set(
            c,
            &[id],
            &Change {
                rating: Some(Some(tenths(r).unwrap())),
                counts: None,
            },
        )
        .unwrap();
    }

    #[test]
    fn tenths_are_exact() {
        assert_eq!(tenths(7.4).unwrap(), 74);
        assert_eq!(tenths(0.0).unwrap(), 0);
        assert_eq!(tenths(10.0).unwrap(), 100);
        assert_eq!(tenths(7.46).unwrap(), 75);
        assert!(tenths(10.1).is_err());
        assert!(tenths(-0.1).is_err());
        assert!(tenths(f64::NAN).is_err());
    }

    #[test]
    fn set_clear_and_dont_count() {
        let mut c = db();
        track(&c, 1, "a", "X", None, 100.0);
        track(&c, 2, "b", "X", None, 100.0);
        let r = set(
            &mut c,
            &[1, 2],
            &Change {
                rating: Some(Some(74)),
                counts: None,
            },
        )
        .unwrap();
        assert_eq!(r[1].rating, Some(7.4));
        set(
            &mut c,
            &[2],
            &Change {
                rating: None,
                counts: Some(false),
            },
        )
        .unwrap();
        let g = get(&c, 2).unwrap();
        assert_eq!((g.rating, g.counts), (Some(7.4), false));
        // Clearing the rating of a counted song leaves no row behind.
        set(
            &mut c,
            &[1],
            &Change {
                rating: Some(None),
                counts: None,
            },
        )
        .unwrap();
        assert_eq!(all(&c).unwrap().len(), 1);
        assert!(matches!(
            set(
                &mut c,
                &[1, 99],
                &Change {
                    rating: Some(Some(5)),
                    counts: None
                }
            ),
            Err(Error::NotFound(_))
        ));
        assert_eq!(get(&c, 1).unwrap().rating, None, "all or nothing");
        // Deleting the song deletes its rating.
        c.execute("DELETE FROM tracks WHERE id = 2", []).unwrap();
        assert!(all(&c).unwrap().is_empty());
    }

    #[test]
    fn release_score_counts_songs_outside_the_library() {
        let mut c = db();
        track(&c, 1, "a", "X", Some("LP"), 200.0);
        rate(&mut c, 1, 8.0);
        let s = release_score(
            &c,
            &[
                ReleaseSong {
                    track_id: Some(1),
                    duration: Some(200.0),
                },
                ReleaseSong {
                    track_id: None,
                    duration: Some(180.0),
                },
            ],
        )
        .unwrap();
        assert_eq!((s.score, s.rated, s.total), (Some(8.0), 1, 2));
    }

    #[test]
    fn main_artists_leave_features_out() {
        assert_eq!(
            main_artists("JID & Kenny Mason"),
            ["jid & kenny mason", "jid", "kenny mason"]
        );
        assert_eq!(
            main_artists("Tyler, The Creator"),
            ["tyler, the creator", "tyler", "the creator"]
        );
        assert_eq!(main_artists("Drake feat. Future"), ["drake"]);
        assert_eq!(main_artists("A; B (feat. C)"), ["a; b", "a", "b"]);
    }

    #[test]
    fn artist_score_groups_albums_and_singles() {
        let mut c = db();
        track(&c, 1, "one", "Otuka", Some("Album"), 100.0);
        track(&c, 2, "two", "otuka", Some("album "), 100.0);
        track(&c, 3, "single", "Otuka", Some("single"), 100.0);
        track(&c, 4, "loose", "Otuka", None, 100.0);
        track(
            &c,
            5,
            "feature",
            "Someone feat. Otuka",
            Some("Theirs"),
            100.0,
        );
        track(&c, 6, "other", "Someone", Some("Album"), 100.0);
        rate(&mut c, 1, 9.0);
        rate(&mut c, 2, 7.0);
        rate(&mut c, 3, 6.0);
        rate(&mut c, 5, 1.0);
        rate(&mut c, 6, 1.0);
        let a = artist_score(&c, " OTUKA ").unwrap();
        // Album 8.0, singles (3 rated 6.0, 4 unrated) 6.0: (8 + 6) / 2 = 7.0.
        assert_eq!(a.score, Some(7.0));
        assert_eq!(a.albums.len(), 2);
        assert_eq!(a.albums[0].album.as_deref(), Some("Album"));
        assert_eq!(
            (
                a.albums[1].album.clone(),
                a.albums[1].score.rated,
                a.albums[1].score.total
            ),
            (None, 1, 2)
        );
        assert_eq!(artist_score(&c, "nobody").unwrap().score, None);
    }
}
