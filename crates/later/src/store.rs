//! The listen-later table and everything that reads or changes it.
//!
//! One row per saved thing: a song (by its cleaned link), an artist or a
//! release (by its page ID). Saving the same thing again finds the same row.
//! `queue_pos` is the line the picks come from: the smallest waiting one is
//! the pick, and "Not now" gives a row the next number up, so it goes to the
//! back. Done rows stay, hidden, so saving one again brings it back as new.

use murmur_core::db::Migration;
use murmur_core::pages::{self, Site};
use murmur_core::source_url;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "create later items",
        sql: "
    CREATE TABLE later_items (
        id           INTEGER PRIMARY KEY,
        kind         TEXT NOT NULL CHECK (kind IN ('song', 'artist', 'release')),
        site         TEXT NOT NULL CHECK (site IN ('youtube', 'soundcloud')),
        key          TEXT NOT NULL,
        url          TEXT NOT NULL,
        title        TEXT NOT NULL,
        artist       TEXT,
        album        TEXT,
        cover_url    TEXT,
        duration     REAL,
        source_id    TEXT,
        release_kind TEXT,
        artist_id    TEXT,
        release_id   TEXT,
        queue_pos    INTEGER NOT NULL,
        added_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        done_at      TEXT,
        UNIQUE (kind, site, key)
    );
    CREATE INDEX later_items_queue ON later_items (done_at, queue_pos);
",
    },
    Migration {
        version: 2,
        name: "release years",
        sql: "ALTER TABLE later_items ADD COLUMN year INTEGER;",
    },
];

/// Longest text kept for a name.
const MAX_TEXT: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Song,
    Artist,
    Release,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Song => "song",
            Kind::Artist => "artist",
            Kind::Release => "release",
        }
    }

    fn parse(s: &str) -> Kind {
        match s {
            "artist" => Kind::Artist,
            "release" => Kind::Release,
            _ => Kind::Song,
        }
    }
}

fn site_str(s: Site) -> &'static str {
    match s {
        Site::Youtube => "youtube",
        Site::Soundcloud => "soundcloud",
    }
}

fn site_parse(s: &str) -> Site {
    if s == "soundcloud" {
        Site::Soundcloud
    } else {
        Site::Youtube
    }
}

/// An artist or release page, as the UI opens it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageKey {
    pub site: Site,
    pub id: String,
}

/// One saved thing.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub id: i64,
    pub kind: Kind,
    pub site: Site,
    /// The song's link, or the page's ID.
    pub key: String,
    /// The thing on its site, for playing a song or "open on the site".
    pub url: String,
    /// The song's or release's title, or the artist's name.
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover_url: Option<String>,
    pub duration: Option<f64>,
    pub source_id: Option<String>,
    /// "album", "ep" or "single", for releases.
    pub release_kind: Option<String>,
    /// The release's year, when the site says.
    pub year: Option<i64>,
    /// The artist's page: the page itself for an artist, else who made it.
    pub artist_page: Option<PageKey>,
    /// The release's page: the page itself for a release, else the song's album.
    pub release_page: Option<PageKey>,
    pub added_at: String,
}

/// Something to save, as the UI (and later the browser extension) sends it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewItem {
    pub kind: Option<Kind>,
    /// A song's link. Artists and releases may send their page link too; their ID wins.
    pub url: Option<String>,
    /// An artist's or release's site and ID.
    pub site: Option<Site>,
    pub id: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover_url: Option<String>,
    pub duration: Option<f64>,
    pub source_id: Option<String>,
    pub release_kind: Option<String>,
    pub year: Option<i64>,
    pub artist_page: Option<PageKey>,
    pub release_page: Option<PageKey>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    NotFound(String),
    Invalid(String),
    Db(String),
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Error {
        Error::Db(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

fn text(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().chars().take(MAX_TEXT).collect::<String>())
        .filter(|s| !s.is_empty())
}

fn https(v: Option<String>) -> Option<String> {
    v.filter(|c| {
        c.len() <= 2048
            && url::Url::parse(c).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some())
    })
}

fn artist_page(p: Option<PageKey>) -> Option<PageKey> {
    p.and_then(|p| {
        pages::artist_id(p.site, &p.id)
            .ok()
            .map(|id| PageKey { site: p.site, id })
    })
}

fn release_page(p: Option<PageKey>) -> Option<PageKey> {
    p.and_then(|p| {
        pages::release_id(p.site, &p.id)
            .ok()
            .map(|id| PageKey { site: p.site, id })
    })
}

/// A checked row, ready to store.
struct Checked {
    kind: Kind,
    site: Site,
    key: String,
    url: String,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    cover_url: Option<String>,
    duration: Option<f64>,
    source_id: Option<String>,
    release_kind: Option<String>,
    year: Option<i64>,
    artist_id: Option<String>,
    release_id: Option<String>,
}

/// Checks what was sent. Links and IDs follow the same rules as everywhere
/// else in Murmur; everything else is display text.
fn check(n: NewItem) -> Result<Checked> {
    let kind = n.kind.unwrap_or(Kind::Song);
    let title = text(n.title).ok_or_else(|| Error::Invalid("a name is needed".into()))?;
    let cover_url = https(n.cover_url);
    match kind {
        Kind::Song => {
            let raw = n
                .url
                .ok_or_else(|| Error::Invalid("a song needs its link".into()))?;
            let clean = source_url::clean(&raw).map_err(|e| Error::Invalid(e.to_string()))?;
            let site = site_parse(clean.site.source());
            let source_id = clean.source_id.clone().or(n.source_id.filter(|id| {
                !id.is_empty() && id.len() <= 20 && id.bytes().all(|c| c.is_ascii_digit())
            }));
            // A song's pages are on its own site.
            let same_site = |p: &PageKey| p.site == site;
            Ok(Checked {
                kind,
                site,
                // One video is one song, on YouTube or YouTube Music.
                key: clean.source_id.clone().unwrap_or_else(|| clean.url.clone()),
                url: clean.url,
                title,
                artist: text(n.artist),
                album: text(n.album),
                cover_url,
                duration: n
                    .duration
                    .filter(|d| d.is_finite() && *d > 0.0 && *d < 86_400.0),
                source_id,
                release_kind: None,
                year: None,
                artist_id: artist_page(n.artist_page).filter(same_site).map(|p| p.id),
                release_id: release_page(n.release_page).filter(same_site).map(|p| p.id),
            })
        }
        Kind::Artist | Kind::Release => {
            let site = n
                .site
                .ok_or_else(|| Error::Invalid("a page needs its site".into()))?;
            let raw =
                n.id.ok_or_else(|| Error::Invalid("a page needs its ID".into()))?;
            let (id, url) = if kind == Kind::Artist {
                let id = pages::artist_id(site, &raw).map_err(|e| Error::Invalid(e.to_string()))?;
                let url = pages::artist_link(site, &id);
                (id, url)
            } else {
                let id =
                    pages::release_id(site, &raw).map_err(|e| Error::Invalid(e.to_string()))?;
                let url = pages::release_link(site, &id);
                (id, url)
            };
            let release_kind = n.release_kind.filter(|k| {
                kind == Kind::Release && matches!(k.as_str(), "album" | "ep" | "single")
            });
            let artist_id = if kind == Kind::Artist {
                Some(id.clone())
            } else {
                artist_page(n.artist_page)
                    .filter(|p| p.site == site)
                    .map(|p| p.id)
            };
            let release_id = (kind == Kind::Release).then(|| id.clone());
            Ok(Checked {
                kind,
                site,
                key: id,
                url,
                title,
                artist: if kind == Kind::Artist {
                    None
                } else {
                    text(n.artist)
                },
                album: None,
                cover_url,
                duration: None,
                source_id: None,
                release_kind,
                year: n
                    .year
                    .filter(|y| kind == Kind::Release && (1000..=9999).contains(y)),
                artist_id,
                release_id,
            })
        }
    }
}

const COLUMNS: &str = "id, kind, site, key, url, title, artist, album, cover_url, duration, \
    source_id, release_kind, artist_id, release_id, added_at, year";

fn row(r: &Row) -> rusqlite::Result<Item> {
    let site = site_parse(&r.get::<_, String>(2)?);
    let page = |id: Option<String>| id.map(|id| PageKey { site, id });
    Ok(Item {
        id: r.get(0)?,
        kind: Kind::parse(&r.get::<_, String>(1)?),
        site,
        key: r.get(3)?,
        url: r.get(4)?,
        title: r.get(5)?,
        artist: r.get(6)?,
        album: r.get(7)?,
        cover_url: r.get(8)?,
        duration: r.get(9)?,
        source_id: r.get(10)?,
        release_kind: r.get(11)?,
        artist_page: page(r.get(12)?),
        release_page: page(r.get(13)?),
        added_at: r.get(14)?,
        year: r.get(15)?,
    })
}

fn next_pos(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT COALESCE(MAX(queue_pos), 0) + 1 FROM later_items",
        [],
        |r| r.get(0),
    )
}

pub fn get(conn: &Connection, id: i64) -> Result<Item> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM later_items WHERE id = ?1"),
        [id],
        row,
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(format!("nothing saved with ID {id}")))
}

/// Saves something. Returns the entry and whether it's new to the list: a
/// thing already waiting is returned as it is (its names refreshed), and a
/// thing that was done comes back as new.
pub fn save(conn: &Connection, n: NewItem) -> Result<(Item, bool)> {
    let c = check(n)?;
    let existing: Option<(i64, Option<String>)> = conn
        .query_row(
            "SELECT id, done_at FROM later_items WHERE kind = ?1 AND site = ?2 AND key = ?3",
            params![c.kind.as_str(), site_str(c.site), c.key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let pos = next_pos(conn)?;
    match existing {
        Some((id, done)) => {
            // Fresh names win; a missing one keeps what was there.
            conn.execute(
                "UPDATE later_items SET
                    title = ?2,
                    artist = COALESCE(?3, artist),
                    album = COALESCE(?4, album),
                    cover_url = COALESCE(?5, cover_url),
                    duration = COALESCE(?6, duration),
                    source_id = COALESCE(?7, source_id),
                    release_kind = COALESCE(?8, release_kind),
                    artist_id = COALESCE(?9, artist_id),
                    release_id = COALESCE(?10, release_id),
                    year = COALESCE(?11, year)
                 WHERE id = ?1",
                params![
                    id,
                    c.title,
                    c.artist,
                    c.album,
                    c.cover_url,
                    c.duration,
                    c.source_id,
                    c.release_kind,
                    c.artist_id,
                    c.release_id,
                    c.year
                ],
            )?;
            let back = done.is_some();
            if back {
                conn.execute(
                    "UPDATE later_items SET done_at = NULL, queue_pos = ?2,
                        added_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                     WHERE id = ?1",
                    params![id, pos],
                )?;
            }
            Ok((get(conn, id)?, back))
        }
        None => {
            conn.execute(
                "INSERT INTO later_items (kind, site, key, url, title, artist, album, cover_url,
                    duration, source_id, release_kind, artist_id, release_id, queue_pos, year)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                params![
                    c.kind.as_str(),
                    site_str(c.site),
                    c.key,
                    c.url,
                    c.title,
                    c.artist,
                    c.album,
                    c.cover_url,
                    c.duration,
                    c.source_id,
                    c.release_kind,
                    c.artist_id,
                    c.release_id,
                    pos,
                    c.year
                ],
            )?;
            Ok((get(conn, conn.last_insert_rowid())?, true))
        }
    }
}

/// Everything waiting, newest first.
pub fn waiting(conn: &Connection) -> Result<Vec<Item>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM later_items WHERE done_at IS NULL ORDER BY added_at DESC, id DESC"
    ))?;
    let items = stmt.query_map([], row)?.collect::<rusqlite::Result<_>>()?;
    Ok(items)
}

pub fn waiting_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM later_items WHERE done_at IS NULL",
        [],
        |r| r.get(0),
    )?)
}

/// The one thing to bring back now: the front of the line.
pub fn pick(conn: &Connection) -> Result<Option<Item>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM later_items WHERE done_at IS NULL
                 ORDER BY queue_pos, id LIMIT 1"
            ),
            [],
            row,
        )
        .optional()?)
}

fn change(conn: &Connection, id: i64, sql: &str, extra: Option<i64>) -> Result<()> {
    let n = match extra {
        Some(x) => conn.execute(sql, params![id, x])?,
        None => conn.execute(sql, params![id])?,
    };
    if n == 0 {
        return Err(Error::NotFound(format!("nothing waiting with ID {id}")));
    }
    Ok(())
}

/// "Not now": to the back of the line.
pub fn not_now(conn: &Connection, id: i64) -> Result<()> {
    let pos = next_pos(conn)?;
    change(
        conn,
        id,
        "UPDATE later_items SET queue_pos = ?2 WHERE id = ?1 AND done_at IS NULL",
        Some(pos),
    )
}

/// Listened to: off the list, but remembered.
pub fn done(conn: &Connection, id: i64) -> Result<()> {
    change(
        conn,
        id,
        "UPDATE later_items SET done_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = ?1 AND done_at IS NULL",
        None,
    )
}

/// Forgets it.
pub fn remove(conn: &Connection, id: i64) -> Result<()> {
    let n = conn.execute("DELETE FROM later_items WHERE id = ?1", [id])?;
    if n == 0 {
        return Err(Error::NotFound(format!("nothing saved with ID {id}")));
    }
    Ok(())
}
