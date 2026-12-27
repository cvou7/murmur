//! Songs, playlists and folders the user doesn't want sent to Last.fm or
//! ListenBrainz, and, as a separate list, ones they don't want
//! shown on their Discord profile. Each list is a `Scope`. Their plays still go into Murmur's own play log,
//! and everything else about them is as before; they're just never told to
//! another service, now playing included.
//!
//! The rules live in the core so the services (which never know each other)
//! ask the same question. A song is excluded when
//! - it's excluded itself,
//! - its file is in an excluded folder (or below one), or
//! - it's in an excluded playlist (checked while the playlists module is on).

use rusqlite::{params, Connection};
use serde::Serialize;

use crate::db::Migration;

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "create privacy exclusions",
        sql: "
        CREATE TABLE privacy_exclusions (
            kind TEXT NOT NULL CHECK (kind IN ('song', 'folder', 'playlist')),
            ref  TEXT NOT NULL,
            PRIMARY KEY (kind, ref)
        );
    ",
    },
    Migration {
        version: 2,
        name: "give each exclusion list its own scope",
        sql: "
        CREATE TABLE privacy_exclusions_v2 (
            scope TEXT NOT NULL DEFAULT 'scrobble' CHECK (scope IN ('scrobble', 'discord')),
            kind  TEXT NOT NULL CHECK (kind IN ('song', 'folder', 'playlist')),
            ref   TEXT NOT NULL,
            PRIMARY KEY (scope, kind, ref)
        );
        INSERT INTO privacy_exclusions_v2 (scope, kind, ref)
            SELECT 'scrobble', kind, ref FROM privacy_exclusions ORDER BY rowid;
        DROP TABLE privacy_exclusions;
        ALTER TABLE privacy_exclusions_v2 RENAME TO privacy_exclusions;
    ",
    },
];

/// Which list: what's kept out of Last.fm and ListenBrainz, or off Discord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    #[default]
    Scrobble,
    Discord,
}

impl Scope {
    pub const ALL: [Scope; 2] = [Scope::Scrobble, Scope::Discord];

    pub fn name(self) -> &'static str {
        match self {
            Scope::Scrobble => "scrobble",
            Scope::Discord => "discord",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Song,
    Folder,
    Playlist,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Song => "song",
            Kind::Folder => "folder",
            Kind::Playlist => "playlist",
        }
    }
}

/// A folder path as compared: forward slashes, no trailing slash, lower case
/// (Windows paths don't care about case).
pub fn normalize_folder(p: &str) -> String {
    p.trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

fn in_folder(file: &str, folder: &str) -> bool {
    let f = normalize_folder(file);
    !folder.is_empty() && (f == folder || f.starts_with(&format!("{folder}/")))
}

/// Whether plays of this library song must stay out of Last.fm and ListenBrainz.
pub fn is_excluded(conn: &Connection, track_id: Option<i64>) -> bool {
    is_excluded_in(conn, Scope::Scrobble, track_id)
}

/// Whether this library song is kept out of the given list.
pub fn is_excluded_in(conn: &Connection, scope: Scope, track_id: Option<i64>) -> bool {
    why_excluded(conn, scope, track_id).is_some()
}

/// What keeps a song off a list: the song itself, a playlist it's in, or a
/// folder its file is in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "ref", rename_all = "lowercase")]
pub enum Reason {
    Song,
    Playlist(i64),
    Folder(String),
}

/// Why this library song is kept out of the given list, or none.
pub fn why_excluded(conn: &Connection, scope: Scope, track_id: Option<i64>) -> Option<Reason> {
    let id = track_id?;
    let sc = scope.name();
    let song: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM privacy_exclusions WHERE scope = ?2 AND kind = 'song' AND ref = CAST(?1 AS TEXT))",
            rusqlite::params![id, sc],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if song {
        return Some(Reason::Song);
    }
    let has_playlists: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'playlist_entries')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if has_playlists {
        let playlist: Option<i64> = conn
            .query_row(
                "SELECT e.playlist_id FROM playlist_entries e
                   JOIN privacy_exclusions x ON x.scope = ?2 AND x.kind = 'playlist' AND x.ref = CAST(e.playlist_id AS TEXT)
                  WHERE e.track_id = ?1 ORDER BY e.playlist_id LIMIT 1",
                rusqlite::params![id, sc],
                |r| r.get(0),
            )
            .ok();
        if let Some(p) = playlist {
            return Some(Reason::Playlist(p));
        }
    }
    let file: Option<String> = conn
        .query_row("SELECT file_path FROM tracks WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .ok()
        .flatten();
    let file = file?;
    folders(conn, scope)
        .ok()?
        .into_iter()
        .find(|f| in_folder(&file, &normalize_folder(f)))
        .map(Reason::Folder)
}

fn refs(conn: &Connection, scope: Scope, kind: Kind) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT ref FROM privacy_exclusions WHERE scope = ?1 AND kind = ?2 ORDER BY rowid",
    )?;
    let rows = stmt.query_map([scope.name(), kind.name()], |r| r.get(0))?;
    rows.collect()
}

pub fn folders(conn: &Connection, scope: Scope) -> rusqlite::Result<Vec<String>> {
    refs(conn, scope, Kind::Folder)
}

#[derive(Debug, Serialize, PartialEq)]
pub struct SongRef {
    pub id: i64,
    pub title: String,
    pub artist: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Exclusions {
    pub songs: Vec<SongRef>,
    pub folders: Vec<String>,
    pub playlists: Vec<i64>,
}

pub fn list(conn: &Connection) -> rusqlite::Result<Exclusions> {
    list_in(conn, Scope::Scrobble)
}

pub fn list_in(conn: &Connection, scope: Scope) -> rusqlite::Result<Exclusions> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.title, t.artist FROM privacy_exclusions x
           JOIN tracks t ON CAST(t.id AS TEXT) = x.ref WHERE x.scope = ?1 AND x.kind = 'song' ORDER BY x.rowid",
    )?;
    let songs = stmt
        .query_map([scope.name()], |r| {
            Ok(SongRef {
                id: r.get(0)?,
                title: r.get(1)?,
                artist: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Exclusions {
        songs,
        folders: folders(conn, scope)?,
        playlists: refs(conn, scope, Kind::Playlist)?
            .iter()
            .filter_map(|s| s.parse().ok())
            .collect(),
    })
}

/// Most exclusions one change carries.
pub const MAX_CHANGE: usize = 5000;

/// Adds or removes exclusions. Songs and playlists are by ID, folders by path.
/// Unknown songs are skipped; all or nothing otherwise.
pub fn set(
    conn: &mut Connection,
    kind: Kind,
    refs: &[String],
    excluded: bool,
) -> rusqlite::Result<usize> {
    set_in(conn, Scope::Scrobble, kind, refs, excluded)
}

pub fn set_in(
    conn: &mut Connection,
    scope: Scope,
    kind: Kind,
    refs: &[String],
    excluded: bool,
) -> rusqlite::Result<usize> {
    let sc = scope.name();
    let tx = conn.transaction()?;
    let mut n = 0;
    for r in refs {
        let r = match kind {
            Kind::Folder => r.trim().trim_end_matches(['/', '\\']).to_string(),
            _ => r.trim().to_string(),
        };
        if excluded {
            let exists = match kind {
                Kind::Song => tx.query_row(
                    "SELECT EXISTS (SELECT 1 FROM tracks WHERE CAST(id AS TEXT) = ?1)",
                    [&r],
                    |x| x.get(0),
                )?,
                _ => true,
            };
            if !exists {
                continue;
            }
            // A folder differing only by case or slashes is the same folder.
            if kind == Kind::Folder
                && folders(&tx, scope)?
                    .iter()
                    .any(|f| normalize_folder(f) == normalize_folder(&r))
            {
                continue;
            }
            n += tx.execute(
                "INSERT OR IGNORE INTO privacy_exclusions (scope, kind, ref) VALUES (?1, ?2, ?3)",
                params![sc, kind.name(), r],
            )?;
        } else if kind == Kind::Folder {
            let want = normalize_folder(&r);
            for f in folders(&tx, scope)? {
                if normalize_folder(&f) == want {
                    n += tx.execute(
                        "DELETE FROM privacy_exclusions WHERE scope = ?1 AND kind = 'folder' AND ref = ?2",
                        params![sc, f],
                    )?;
                }
            }
        } else {
            n += tx.execute(
                "DELETE FROM privacy_exclusions WHERE scope = ?1 AND kind = ?2 AND ref = ?3",
                params![sc, kind.name(), r],
            )?;
        }
    }
    tx.commit()?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracks::{insert_or_get, NewTrack};
    use crate::Database;

    fn add(db: &Database, id: &str, file: Option<&str>) -> i64 {
        insert_or_get(
            &db.conn(),
            &NewTrack {
                source: "youtube".into(),
                source_id: Some(id.into()),
                title: id.into(),
                artist: Some("A".into()),
                file_path: file.map(str::to_string),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id
    }

    #[test]
    fn a_song_a_folder_or_a_playlist_keeps_plays_out() {
        let db = Database::open_in_memory().unwrap();
        db.conn()
            .execute_batch("CREATE TABLE playlist_entries (playlist_id INTEGER, track_id INTEGER);")
            .unwrap();
        let a = add(&db, "a", None);
        let b = add(&db, "b", Some("D:\\Music\\Private\\x.mp3"));
        let c = add(&db, "c", Some("D:\\Music\\Privateer\\y.mp3"));
        let d = add(&db, "d", None);
        db.conn()
            .execute("INSERT INTO playlist_entries VALUES (7, ?1)", [d])
            .unwrap();
        let mut conn = db.conn();
        assert!(!is_excluded(&conn, Some(a)) && !is_excluded(&conn, None));
        set(&mut conn, Kind::Song, &[a.to_string()], true).unwrap();
        set(&mut conn, Kind::Folder, &["d:/music/PRIVATE/".into()], true).unwrap();
        set(&mut conn, Kind::Playlist, &["7".into()], true).unwrap();
        assert!(is_excluded(&conn, Some(a)), "the song itself");
        assert!(
            is_excluded(&conn, Some(b)),
            "in the folder, whatever the case or slashes"
        );
        assert!(
            !is_excluded(&conn, Some(c)),
            "a folder with a longer name isn't the folder"
        );
        assert!(is_excluded(&conn, Some(d)), "in the playlist");
        set(&mut conn, Kind::Playlist, &["7".into()], false).unwrap();
        assert!(!is_excluded(&conn, Some(d)));
        set(
            &mut conn,
            Kind::Folder,
            &["D:\\Music\\Private".into()],
            false,
        )
        .unwrap();
        assert!(
            !is_excluded(&conn, Some(b)),
            "taken off by another spelling of the path"
        );
    }

    #[test]
    fn says_why_a_song_is_kept_off() {
        let db = Database::open_in_memory().unwrap();
        db.conn()
            .execute_batch("CREATE TABLE playlist_entries (playlist_id INTEGER, track_id INTEGER);")
            .unwrap();
        let a = add(&db, "a", None);
        let b = add(&db, "b", Some("D:\\Media\\Hidden\\x.mp3"));
        let c = add(&db, "c", None);
        db.conn()
            .execute("INSERT INTO playlist_entries VALUES (9, ?1)", [c])
            .unwrap();
        let mut conn = db.conn();
        let d = Scope::Discord;
        assert_eq!(why_excluded(&conn, d, Some(a)), None);
        set_in(&mut conn, d, Kind::Song, &[a.to_string()], true).unwrap();
        set_in(
            &mut conn,
            d,
            Kind::Folder,
            &["D:\\Media\\Hidden".into()],
            true,
        )
        .unwrap();
        set_in(&mut conn, d, Kind::Playlist, &["9".into()], true).unwrap();
        assert_eq!(why_excluded(&conn, d, Some(a)), Some(Reason::Song));
        assert_eq!(
            why_excluded(&conn, d, Some(b)),
            Some(Reason::Folder("D:\\Media\\Hidden".into()))
        );
        assert_eq!(why_excluded(&conn, d, Some(c)), Some(Reason::Playlist(9)));
        assert_eq!(why_excluded(&conn, Scope::Scrobble, Some(c)), None);
    }

    #[test]
    fn discord_has_its_own_list() {
        let db = Database::open_in_memory().unwrap();
        let a = add(&db, "a", None);
        let mut conn = db.conn();
        set_in(
            &mut conn,
            Scope::Discord,
            Kind::Song,
            &[a.to_string()],
            true,
        )
        .unwrap();
        assert!(is_excluded_in(&conn, Scope::Discord, Some(a)));
        assert!(
            !is_excluded(&conn, Some(a)),
            "scrobbling is a separate list"
        );
        set(&mut conn, Kind::Song, &[a.to_string()], true).unwrap();
        set_in(
            &mut conn,
            Scope::Discord,
            Kind::Song,
            &[a.to_string()],
            false,
        )
        .unwrap();
        assert!(is_excluded(&conn, Some(a)) && !is_excluded_in(&conn, Scope::Discord, Some(a)));
        assert_eq!(list_in(&conn, Scope::Discord).unwrap().songs.len(), 0);
        assert_eq!(list(&conn).unwrap().songs.len(), 1);
    }

    #[test]
    fn listing_adding_twice_and_unknown_songs() {
        let db = Database::open_in_memory().unwrap();
        let a = add(&db, "a", None);
        let mut conn = db.conn();
        let n = set(
            &mut conn,
            Kind::Song,
            &[a.to_string(), a.to_string(), "999".into()],
            true,
        )
        .unwrap();
        assert_eq!(
            n, 1,
            "once, and a song that isn't in the library is skipped"
        );
        set(
            &mut conn,
            Kind::Folder,
            &["D:\\X".into(), "d:/x/".into()],
            true,
        )
        .unwrap();
        let l = list(&conn).unwrap();
        assert_eq!(l.songs.len(), 1);
        assert_eq!(l.songs[0].title, "a");
        assert_eq!(
            l.folders,
            vec!["D:\\X".to_string()],
            "the same folder isn't listed twice"
        );
        assert!(!is_excluded(&conn, Some(999)));
    }
}
