//! Saved site playlists: a YouTube Music or SoundCloud community playlist
//! kept in the library as the site has it.
//!
//! Only the playlist itself is kept: its site, its ID there, and what the
//! library panel shows (title, who made it, cover, song count). Its songs are
//! read from the site whenever it's opened (through the search module, by the
//! UI), so it always matches the site and can't be edited here. Nothing goes
//! into the library until the user adds songs or makes a Murmur copy. It sits
//! in folders like any playlist.

use murmur_core::pages::{playlist_id, playlist_link, Site};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::folders;
use crate::store::{Error, Result, MAX_NAME};

/// Longest "who made it" kept.
const MAX_OWNER: usize = 200;
/// Longest cover link kept.
const MAX_COVER: usize = 2000;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SitePlaylist {
    pub id: i64,
    pub site: Site,
    /// The playlist's ID on the site (`PL…`, or `<name>/sets/<set>`).
    pub site_id: String,
    pub title: String,
    pub owner: Option<String>,
    pub cover_url: Option<String>,
    /// How many songs the site said it had when it was last read.
    pub track_count: Option<u32>,
    /// The folder it's in, or none for the top level.
    pub folder_id: Option<i64>,
    /// The playlist on the site.
    pub link: String,
    pub added_at: String,
    pub updated_at: String,
}

/// What the UI read from the site, to save or refresh a saved playlist.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Details {
    pub title: String,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub track_count: Option<u32>,
}

fn one_line(s: &str, max: usize) -> Option<String> {
    let t: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let t: String = t.chars().take(max).collect();
    (!t.is_empty()).then_some(t)
}

/// Checked and tidied details: a title is needed, a cover only over https.
fn clean(d: &Details) -> Result<Details> {
    let title = one_line(&d.title, MAX_NAME)
        .ok_or_else(|| Error::Invalid("a saved playlist needs a title".into()))?;
    let owner = d.owner.as_deref().and_then(|o| one_line(o, MAX_OWNER));
    let cover_url = d
        .cover_url
        .as_deref()
        .map(str::trim)
        .filter(|u| {
            u.starts_with("https://") && u.len() <= MAX_COVER && !u.contains(char::is_whitespace)
        })
        .map(str::to_string);
    Ok(Details {
        title,
        owner,
        cover_url,
        track_count: d.track_count,
    })
}

fn site_text(site: Site) -> &'static str {
    match site {
        Site::Youtube => "youtube",
        Site::Soundcloud => "soundcloud",
    }
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SitePlaylist> {
    let site: String = r.get(1)?;
    let site = if site == "soundcloud" {
        Site::Soundcloud
    } else {
        Site::Youtube
    };
    let site_id: String = r.get(2)?;
    Ok(SitePlaylist {
        id: r.get(0)?,
        link: playlist_link(site, &site_id),
        site,
        site_id,
        title: r.get(3)?,
        owner: r.get(4)?,
        cover_url: r.get(5)?,
        track_count: r.get(6)?,
        folder_id: r.get(7)?,
        added_at: r.get(8)?,
        updated_at: r.get(9)?,
    })
}

const COLUMNS: &str =
    "id, site, site_id, title, owner, cover_url, track_count, folder_id, added_at, updated_at";

pub fn get(conn: &Connection, id: i64) -> Result<SitePlaylist> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM site_playlists WHERE id = ?1"),
        [id],
        row,
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(format!("no saved playlist {id}")))
}

/// Every saved site playlist, by title.
pub fn list(conn: &Connection) -> Result<Vec<SitePlaylist>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM site_playlists ORDER BY title COLLATE NOCASE, id"
    ))?;
    let out = stmt
        .query_map([], row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(out)
}

/// Saves a site playlist, in `folder` (none: the top level). Saving one
/// that's already saved refreshes its details and leaves it where it is,
/// unless a folder is given.
pub fn save(
    conn: &Connection,
    site: Site,
    site_id: &str,
    details: &Details,
    folder: Option<i64>,
) -> Result<SitePlaylist> {
    let site_id = playlist_id(site, site_id).map_err(|e| Error::Invalid(e.to_string()))?;
    let d = clean(details)?;
    if let Some(f) = folder {
        folders::exists(conn, f)?;
    }
    let found: Option<i64> = conn
        .query_row(
            "SELECT id FROM site_playlists WHERE site = ?1 AND site_id = ?2",
            params![site_text(site), site_id],
            |r| r.get(0),
        )
        .optional()?;
    let id = match found {
        Some(id) => {
            refresh(conn, id, &d)?;
            if folder.is_some() {
                set_folder(conn, id, folder)?;
            }
            id
        }
        None => {
            conn.execute(
                "INSERT INTO site_playlists (site, site_id, title, owner, cover_url, track_count, folder_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    site_text(site),
                    site_id,
                    d.title,
                    d.owner,
                    d.cover_url,
                    d.track_count,
                    folder
                ],
            )?;
            conn.last_insert_rowid()
        }
    };
    get(conn, id)
}

/// What the site says now (the playlist was opened): title, owner, cover
/// and count follow the site.
pub fn refresh(conn: &Connection, id: i64, details: &Details) -> Result<SitePlaylist> {
    let d = clean(details)?;
    let n = conn.execute(
        "UPDATE site_playlists SET title = ?2, owner = ?3, cover_url = ?4,
             track_count = COALESCE(?5, track_count),
             updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = ?1",
        params![id, d.title, d.owner, d.cover_url, d.track_count],
    )?;
    if n == 0 {
        return Err(Error::NotFound(format!("no saved playlist {id}")));
    }
    get(conn, id)
}

/// Puts it in a folder, or at the top level with none.
pub fn set_folder(conn: &Connection, id: i64, folder: Option<i64>) -> Result<SitePlaylist> {
    get(conn, id)?;
    if let Some(f) = folder {
        folders::exists(conn, f)?;
    }
    conn.execute(
        "UPDATE site_playlists SET folder_id = ?2 WHERE id = ?1",
        params![id, folder],
    )?;
    get(conn, id)
}

/// Takes it out of the library. Nothing else is touched: it held no songs.
pub fn remove(conn: &Connection, id: i64) -> Result<()> {
    let n = conn.execute("DELETE FROM site_playlists WHERE id = ?1", [id])?;
    if n == 0 {
        return Err(Error::NotFound(format!("no saved playlist {id}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;
    use murmur_core::Database;

    fn setup() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.migrate("playlists", store::MIGRATIONS).unwrap();
        db
    }

    fn details(title: &str) -> Details {
        Details {
            title: title.into(),
            owner: Some("  Someone \n".into()),
            cover_url: Some("https://i.ytimg.com/x.jpg".into()),
            track_count: Some(12),
        }
    }

    const PL: &str = "PL6W8_Tj9ix7zLi-zY19nprluehUAZVtV9";

    #[test]
    fn saves_once_and_refreshes() {
        let db = setup();
        let conn = db.conn();
        let a = save(&conn, Site::Youtube, PL, &details("Late night"), None).unwrap();
        assert_eq!(a.title, "Late night");
        assert_eq!(a.owner.as_deref(), Some("Someone"));
        assert_eq!(
            a.link,
            format!("https://music.youtube.com/playlist?list={PL}")
        );
        // The VL browse form is the same playlist.
        let b = save(
            &conn,
            Site::Youtube,
            &format!("VL{PL}"),
            &details("Late night 2"),
            None,
        )
        .unwrap();
        assert_eq!(a.id, b.id);
        assert_eq!(b.title, "Late night 2");
        assert_eq!(list(&conn).unwrap().len(), 1);
        let mut d = details("Renamed on the site");
        d.track_count = None;
        let c = refresh(&conn, a.id, &d).unwrap();
        assert_eq!(c.title, "Renamed on the site");
        assert_eq!(
            c.track_count,
            Some(12),
            "an unknown count keeps the last one"
        );
    }

    #[test]
    fn refuses_bad_ids_titles_and_covers() {
        let db = setup();
        let conn = db.conn();
        for bad in ["OLAK5uy_abcdefghijklmnop", "x", "PL../../etc"] {
            assert!(
                save(&conn, Site::Youtube, bad, &details("x"), None).is_err(),
                "{bad}"
            );
        }
        assert!(save(
            &conn,
            Site::Soundcloud,
            "kennymason/hit",
            &details("x"),
            None
        )
        .is_err());
        assert!(save(&conn, Site::Youtube, PL, &details("  \n "), None).is_err());
        let mut d = details("Fine");
        d.cover_url = Some("http://insecure/x.jpg".into());
        let s = save(
            &conn,
            Site::Soundcloud,
            "KennyMason/sets/Bulldawg",
            &d,
            None,
        )
        .unwrap();
        assert_eq!(s.cover_url, None);
        assert_eq!(s.site_id, "kennymason/sets/bulldawg");
        assert_eq!(s.link, "https://soundcloud.com/kennymason/sets/bulldawg");
    }

    #[test]
    fn folders_hold_them_and_deleting_a_folder_moves_them_up() {
        let db = setup();
        let mut conn = db.conn();
        let outer = folders::create(&conn, "Rap", None).unwrap();
        let inner = folders::create(&conn, "Internet", Some(outer.id)).unwrap();
        let s = save(&conn, Site::Youtube, PL, &details("x"), Some(inner.id)).unwrap();
        assert_eq!(s.folder_id, Some(inner.id));
        assert!(save(&conn, Site::Youtube, PL, &details("x"), Some(999)).is_err());
        folders::delete(&mut conn, inner.id).unwrap();
        assert_eq!(get(&conn, s.id).unwrap().folder_id, Some(outer.id));
        let s = set_folder(&conn, s.id, None).unwrap();
        assert_eq!(s.folder_id, None);
        remove(&conn, s.id).unwrap();
        assert!(get(&conn, s.id).is_err());
        assert!(remove(&conn, s.id).is_err());
    }
}
