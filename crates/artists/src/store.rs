//! The module's tables: what lookups found (so MusicBrainz isn't asked on
//! every page), MusicBrainz's artist data, and links the user added.

use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::discogs::DiscogsArtist;
use crate::mb::MbArtist;
use crate::sites::Seen;

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "artist lookups, MusicBrainz artists, own links",
        sql: "
    -- Which MusicBrainz artist a page is, when that's certain.
    CREATE TABLE artist_lookups (
        -- 'local:<name key>', 'youtube:<channel>', 'soundcloud:<profile>'
        key        TEXT PRIMARY KEY,
        mbid       TEXT,
        -- link · recording · none
        how        TEXT NOT NULL,
        checked_at INTEGER NOT NULL
    );
    CREATE TABLE artist_mb (
        mbid       TEXT PRIMARY KEY,
        data       TEXT NOT NULL,
        fetched_at INTEGER NOT NULL
    );
    -- Links the user added on a page. Kept only in Murmur.
    CREATE TABLE artist_links (
        id       INTEGER PRIMARY KEY,
        key      TEXT NOT NULL,
        url      TEXT NOT NULL,
        added_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        UNIQUE (key, url)
    );
    CREATE INDEX artist_links_key ON artist_links (key);
",
    },
    Migration {
        version: 2,
        name: "read untyped aliases and pick accounts named like the artist",
        sql: "
    -- MusicBrainz data is read differently now: fetch it again.
    DELETE FROM artist_mb;
    DELETE FROM artist_lookups;
",
    },
    Migration {
        version: 3,
        name: "other names the owner ties together",
        sql: "
    -- Two pages that are the same person under different names (alter egos,
    -- demo accounts), tied by the user. Both stay their own page.
    CREATE TABLE artist_aliases (
        id       INTEGER PRIMARY KEY,
        a        TEXT NOT NULL,
        a_name   TEXT NOT NULL,
        b        TEXT NOT NULL,
        b_name   TEXT NOT NULL,
        added_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        UNIQUE (a, b)
    );
",
    },
    Migration {
        version: 4,
        name: "the artist pages a site credited on a saved song",
        sql: "
    -- When a song is saved from YouTube Music or SoundCloud, the site says
    -- which artist page each credited name is. Kept so a library name is
    -- tied to its account without searching for it later.
    CREATE TABLE artist_site_credits (
        track_id INTEGER NOT NULL,
        name     TEXT NOT NULL,
        site     TEXT NOT NULL,
        site_id  TEXT NOT NULL,
        PRIMARY KEY (track_id, site, site_id)
    );
",
    },
    Migration {
        version: 5,
        name: "Discogs artists, and links MusicBrainz marks as ended",
        sql: "
    -- `data` is null when Discogs has no such artist.
    CREATE TABLE artist_discogs (
        id         INTEGER PRIMARY KEY,
        data       TEXT,
        fetched_at INTEGER NOT NULL
    );
    -- Ended links are kept now: fetch the artists again.
    DELETE FROM artist_mb;
",
    },
    Migration {
        version: 6,
        name: "whether listed pages on other sites still exist",
        sql: "
    CREATE TABLE artist_site_pages (
        -- 'tidal:<number>', 'deezer:<number>', 'apple:<number>'
        key        TEXT PRIMARY KEY,
        gone       INTEGER NOT NULL,
        -- The name on the page, when the site gives one.
        name       TEXT,
        checked_at INTEGER NOT NULL
    );
",
    },
];

/// A name on a saved song and the artist page the site linked it to.
#[derive(Debug, Clone, PartialEq)]
pub struct SiteCredit {
    pub track_id: i64,
    pub name: String,
    pub site: String,
    pub site_id: String,
}

pub fn site_credits(conn: &Connection) -> rusqlite::Result<Vec<SiteCredit>> {
    let mut stmt = conn.prepare(
        "SELECT c.track_id, c.name, c.site, c.site_id FROM artist_site_credits c
         JOIN tracks t ON t.id = c.track_id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SiteCredit {
            track_id: r.get(0)?,
            name: r.get(1)?,
            site: r.get(2)?,
            site_id: r.get(3)?,
        })
    })?;
    rows.collect()
}

pub fn save_site_credits(
    conn: &Connection,
    track_id: i64,
    credits: &[(String, String, String)],
) -> rusqlite::Result<()> {
    for (name, site, id) in credits {
        conn.execute(
            "INSERT INTO artist_site_credits (track_id, name, site, site_id) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (track_id, site, site_id) DO UPDATE SET name = excluded.name",
            params![track_id, name, site, id],
        )?;
    }
    Ok(())
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lookup {
    pub mbid: Option<String>,
    pub how: String,
    pub checked_at: i64,
}

pub fn lookup(conn: &Connection, key: &str) -> rusqlite::Result<Option<Lookup>> {
    conn.query_row(
        "SELECT mbid, how, checked_at FROM artist_lookups WHERE key = ?1",
        [key],
        |r| {
            Ok(Lookup {
                mbid: r.get(0)?,
                how: r.get(1)?,
                checked_at: r.get(2)?,
            })
        },
    )
    .optional()
}

pub fn save_lookup(
    conn: &Connection,
    key: &str,
    mbid: Option<&str>,
    how: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO artist_lookups (key, mbid, how, checked_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (key) DO UPDATE SET mbid = ?2, how = ?3, checked_at = ?4",
        params![key, mbid, how, now()],
    )?;
    Ok(())
}

/// Something these pages are tied by changed: they're looked up again next
/// time. What was found stays for a first look until then, so an artist page
/// doesn't lose its links while MusicBrainz is asked.
pub fn recheck(conn: &Connection, keys: &[String]) -> rusqlite::Result<()> {
    for k in keys {
        conn.execute(
            "UPDATE artist_lookups SET checked_at = 0 WHERE key = ?1",
            [k],
        )?;
    }
    Ok(())
}

pub fn forget(conn: &Connection, keys: &[String], mbid: Option<&str>) -> rusqlite::Result<()> {
    for k in keys {
        conn.execute("DELETE FROM artist_lookups WHERE key = ?1", [k])?;
    }
    if let Some(m) = mbid {
        conn.execute("DELETE FROM artist_mb WHERE mbid = ?1", [m])?;
    }
    Ok(())
}

pub fn mb_artist(conn: &Connection, mbid: &str) -> rusqlite::Result<Option<(MbArtist, i64)>> {
    let row: Option<(String, i64)> = conn
        .query_row(
            "SELECT data, fetched_at FROM artist_mb WHERE mbid = ?1",
            [mbid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(d, t)| serde_json::from_str(&d).ok().map(|a| (a, t))))
}

pub fn save_mb_artist(conn: &Connection, a: &MbArtist) -> rusqlite::Result<()> {
    let data = serde_json::to_string(a).unwrap_or_default();
    conn.execute(
        "INSERT INTO artist_mb (mbid, data, fetched_at) VALUES (?1, ?2, ?3)
         ON CONFLICT (mbid) DO UPDATE SET data = ?2, fetched_at = ?3",
        params![a.id, data, now()],
    )?;
    Ok(())
}

/// Discogs' terms: nothing older than this is shown.
pub const DISCOGS_FOR: i64 = 6 * 3600;

/// What Discogs said lately about an artist: `Some(None)` is "no such artist".
pub fn discogs_artist(
    conn: &Connection,
    id: u64,
) -> rusqlite::Result<Option<Option<DiscogsArtist>>> {
    let row: Option<Option<String>> = conn
        .query_row(
            "SELECT data FROM artist_discogs WHERE id = ?1 AND fetched_at > ?2",
            params![id as i64, now() - DISCOGS_FOR],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match row {
        None => None,
        Some(None) => Some(None),
        Some(Some(d)) => serde_json::from_str(&d).ok().map(Some),
    })
}

/// Keeps an answer, and drops every one that's too old to show.
pub fn save_discogs_artist(
    conn: &Connection,
    id: u64,
    a: Option<&DiscogsArtist>,
) -> rusqlite::Result<()> {
    let data = a.and_then(|a| serde_json::to_string(a).ok());
    conn.execute(
        "INSERT INTO artist_discogs (id, data, fetched_at) VALUES (?1, ?2, ?3)
         ON CONFLICT (id) DO UPDATE SET data = ?2, fetched_at = ?3",
        params![id as i64, data, now()],
    )?;
    conn.execute(
        "DELETE FROM artist_discogs WHERE fetched_at <= ?1",
        [now() - DISCOGS_FOR],
    )?;
    Ok(())
}

/// What a site last said about a page, and when.
pub fn site_page(conn: &Connection, key: &str) -> rusqlite::Result<Option<(Seen, i64)>> {
    conn.query_row(
        "SELECT gone, name, checked_at FROM artist_site_pages WHERE key = ?1",
        [key],
        |r| {
            let seen = if r.get(0)? {
                Seen::Gone
            } else {
                Seen::There(r.get(1)?)
            };
            Ok((seen, r.get(2)?))
        },
    )
    .optional()
}

pub fn save_site_page(conn: &Connection, key: &str, seen: &Seen) -> rusqlite::Result<()> {
    let (gone, name) = match seen {
        Seen::Gone => (true, None),
        Seen::There(n) => (false, n.as_deref()),
    };
    conn.execute(
        "INSERT INTO artist_site_pages (key, gone, name, checked_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (key) DO UPDATE SET gone = ?2, name = ?3, checked_at = ?4",
        params![key, gone, name, now()],
    )?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OwnLink {
    pub id: i64,
    pub key: String,
    pub url: String,
}

pub fn links_for(conn: &Connection, keys: &[String]) -> rusqlite::Result<Vec<OwnLink>> {
    let mut out = Vec::new();
    let mut stmt =
        conn.prepare("SELECT id, key, url FROM artist_links WHERE key = ?1 ORDER BY id")?;
    for k in keys {
        let rows = stmt.query_map([k], |r| {
            Ok(OwnLink {
                id: r.get(0)?,
                key: r.get(1)?,
                url: r.get(2)?,
            })
        })?;
        for l in rows {
            let l = l?;
            if !out.iter().any(|x: &OwnLink| x.id == l.id) {
                out.push(l);
            }
        }
    }
    Ok(out)
}

pub fn all_links(conn: &Connection) -> rusqlite::Result<Vec<OwnLink>> {
    let mut stmt = conn.prepare("SELECT id, key, url FROM artist_links ORDER BY id")?;
    let rows = stmt.query_map([], |r| {
        Ok(OwnLink {
            id: r.get(0)?,
            key: r.get(1)?,
            url: r.get(2)?,
        })
    })?;
    rows.collect()
}

pub fn add_link(conn: &Connection, key: &str, url: &str) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO artist_links (key, url) VALUES (?1, ?2) ON CONFLICT (key, url) DO NOTHING",
        params![key, url],
    )?;
    conn.query_row(
        "SELECT id FROM artist_links WHERE key = ?1 AND url = ?2",
        params![key, url],
        |r| r.get(0),
    )
}

/// Removes a link; returns the page key it was on.
pub fn remove_link(conn: &Connection, id: i64) -> rusqlite::Result<Option<String>> {
    let key: Option<String> = conn
        .query_row("SELECT key FROM artist_links WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?;
    conn.execute("DELETE FROM artist_links WHERE id = ?1", [id])?;
    Ok(key)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alias {
    pub id: i64,
    pub a: String,
    pub a_name: String,
    pub b: String,
    pub b_name: String,
}

pub fn all_aliases(conn: &Connection) -> rusqlite::Result<Vec<Alias>> {
    let mut stmt =
        conn.prepare("SELECT id, a, a_name, b, b_name FROM artist_aliases ORDER BY id")?;
    let rows = stmt.query_map([], |r| {
        Ok(Alias {
            id: r.get(0)?,
            a: r.get(1)?,
            a_name: r.get(2)?,
            b: r.get(3)?,
            b_name: r.get(4)?,
        })
    })?;
    rows.collect()
}

/// Ties two pages; the same pair the other way round is the same tie.
pub fn add_alias(conn: &Connection, a: (&str, &str), b: (&str, &str)) -> rusqlite::Result<i64> {
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM artist_aliases WHERE (a = ?1 AND b = ?2) OR (a = ?2 AND b = ?1)",
            params![a.0, b.0],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    conn.execute(
        "INSERT INTO artist_aliases (a, a_name, b, b_name) VALUES (?1, ?2, ?3, ?4)",
        params![a.0, a.1, b.0, b.1],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn remove_alias(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM artist_aliases WHERE id = ?1", [id])? > 0)
}
