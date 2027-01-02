//! The shared playlists' tables.
//!
//! The playlist itself is an ordinary one, in the playlists module's tables.
//! Here is what makes it shared: who this Murmur is, the signed changes, and
//! which library song each shared song is.

use std::collections::HashMap;

use iroh::{PublicKey, SecretKey};
use murmur_core::db::Migration;
use rusqlite::{params, Connection, OptionalExtension};

use crate::ops::{self, Checked, ListId, Op};
use crate::state::State;

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "shared playlists",
    sql: "
    -- This Murmur's own identity, made the first time a playlist is shared or
    -- joined. The secret never leaves this database and its backups.
    CREATE TABLE shared_me (
        id     INTEGER PRIMARY KEY CHECK (id = 1),
        secret BLOB NOT NULL,
        name   TEXT NOT NULL
    );
    CREATE TABLE shared_lists (
        id          TEXT PRIMARY KEY,
        owner       TEXT NOT NULL,
        nonce       TEXT NOT NULL,
        -- The ordinary playlist it shows as; none until it has arrived.
        playlist_id INTEGER,
        -- waiting, on, left, removed, closed
        status      TEXT NOT NULL,
        -- While waiting: the signed request to join and who to ask, as JSON.
        request     TEXT,
        added_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    CREATE TABLE shared_changes (
        list TEXT NOT NULL REFERENCES shared_lists (id) ON DELETE CASCADE,
        key  TEXT NOT NULL,
        by   TEXT NOT NULL,
        at   INTEGER NOT NULL,
        body TEXT NOT NULL,
        sig  TEXT NOT NULL,
        PRIMARY KEY (list, key)
    ) WITHOUT ROWID;
    -- `here` is 0 for a song the user took out of their own library: it
    -- stays in the shared playlist but isn't put back here.
    CREATE TABLE shared_songs (
        list     TEXT NOT NULL REFERENCES shared_lists (id) ON DELETE CASCADE,
        key      TEXT NOT NULL,
        track_id INTEGER NOT NULL,
        here     INTEGER NOT NULL DEFAULT 1,
        PRIMARY KEY (list, key)
    ) WITHOUT ROWID;
",
}];

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Joined with a code, but nobody has answered yet.
    Waiting,
    On,
    /// The user left. Kept only so the others can still be told.
    Left,
    /// The owner took the user out. The playlist stays as an ordinary one.
    Removed,
    /// The owner stopped sharing. The playlist stays as an ordinary one.
    Closed,
}

impl Status {
    fn text(self) -> &'static str {
        match self {
            Status::Waiting => "waiting",
            Status::On => "on",
            Status::Left => "left",
            Status::Removed => "removed",
            Status::Closed => "closed",
        }
    }

    fn parse(s: &str) -> Status {
        match s {
            "waiting" => Status::Waiting,
            "on" => Status::On,
            "removed" => Status::Removed,
            "closed" => Status::Closed,
            _ => Status::Left,
        }
    }
}

/// What a join still has to send, and who to.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Request {
    pub ops: Vec<Op>,
    pub ask: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct List {
    pub id: ListId,
    pub owner: PublicKey,
    pub nonce: [u8; 16],
    pub playlist: Option<i64>,
    pub status: Status,
    pub request: Option<Request>,
}

pub fn me(conn: &Connection) -> rusqlite::Result<Option<(SecretKey, String)>> {
    let row = conn
        .query_row("SELECT secret, name FROM shared_me WHERE id = 1", [], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get(1)?))
        })
        .optional()?;
    Ok(row.and_then(|(s, n)| Some((SecretKey::from_bytes(&s.try_into().ok()?), n))))
}

/// This Murmur's identity, made now if there is none, under the name given.
pub fn set_me(conn: &Connection, name: &str) -> rusqlite::Result<SecretKey> {
    let secret = match me(conn)? {
        Some((s, _)) => s,
        None => SecretKey::generate(),
    };
    conn.execute(
        "INSERT INTO shared_me (id, secret, name) VALUES (1, ?1, ?2)
         ON CONFLICT (id) DO UPDATE SET secret = ?1, name = ?2",
        params![secret.to_bytes().to_vec(), name],
    )?;
    Ok(secret)
}

pub fn insert(conn: &Connection, l: &List) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO shared_lists (id, owner, nonce, playlist_id, status, request)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            l.id.to_string(),
            ops::id_text(&l.owner),
            ops::hex(&l.nonce),
            l.playlist,
            l.status.text(),
            l.request
                .as_ref()
                .and_then(|r| serde_json::to_string(r).ok()),
        ],
    )?;
    Ok(())
}

/// Saves where a list stands. The request goes once it isn't waiting.
pub fn set_status(
    conn: &Connection,
    id: &ListId,
    status: Status,
    playlist: Option<i64>,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE shared_lists SET status = ?2, playlist_id = ?3,
             request = CASE WHEN ?2 = 'waiting' THEN request END
         WHERE id = ?1",
        params![id.to_string(), status.text(), playlist],
    )?;
    Ok(())
}

pub fn delete(conn: &Connection, id: &ListId) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM shared_lists WHERE id = ?1", [id.to_string()])?;
    Ok(())
}

pub fn lists(conn: &Connection) -> rusqlite::Result<Vec<List>> {
    let mut st = conn.prepare(
        "SELECT id, owner, nonce, playlist_id, status, request FROM shared_lists ORDER BY added_at, id",
    )?;
    let rows = st
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, owner, nonce, playlist, status, request)| {
            Some(List {
                id: ListId::parse(&id)?,
                owner: ops::person(&owner)?,
                nonce: ops::unhex(&nonce)?,
                playlist,
                status: Status::parse(&status),
                request: request.and_then(|r| serde_json::from_str(&r).ok()),
            })
        })
        .collect())
}

pub fn list(conn: &Connection, id: &ListId) -> rusqlite::Result<Option<List>> {
    Ok(lists(conn)?.into_iter().find(|l| l.id == *id))
}

pub fn state(conn: &Connection, l: &List) -> rusqlite::Result<State> {
    let mut st = conn.prepare("SELECT by, at, body, sig FROM shared_changes WHERE list = ?1")?;
    let ops = st
        .query_map([l.id.to_string()], |r| {
            Ok(Op {
                by: r.get(0)?,
                at: r.get::<_, i64>(1)? as u64,
                body: r.get(2)?,
                sig: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(State::new(
        l.id,
        l.owner,
        ops.into_iter().filter_map(ops::stored),
    ))
}

/// Writes what differs between two versions of a list.
pub fn save(conn: &Connection, before: &State, after: &State) -> rusqlite::Result<()> {
    let list = after.id.to_string();
    let old: HashMap<&str, &str> = before
        .ops()
        .map(|c| (c.key.as_str(), c.hash.as_str()))
        .collect();
    let mut put = conn.prepare(
        "INSERT OR REPLACE INTO shared_changes (list, key, by, at, body, sig)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    let mut kept = std::collections::HashSet::new();
    for Checked { op, key, hash, .. } in after.ops() {
        kept.insert(key.as_str());
        if old.get(key.as_str()) != Some(&hash.as_str()) {
            put.execute(params![list, key, op.by, op.at as i64, op.body, op.sig])?;
        }
    }
    let mut del = conn.prepare("DELETE FROM shared_changes WHERE list = ?1 AND key = ?2")?;
    for key in old.keys().filter(|k| !kept.contains(*k)) {
        del.execute(params![list, key])?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Here {
    pub track: i64,
    pub here: bool,
}

pub fn songs(conn: &Connection, id: &ListId) -> rusqlite::Result<HashMap<String, Here>> {
    let mut st = conn.prepare("SELECT key, track_id, here FROM shared_songs WHERE list = ?1")?;
    let rows = st.query_map([id.to_string()], |r| {
        Ok((
            r.get(0)?,
            Here {
                track: r.get(1)?,
                here: r.get(2)?,
            },
        ))
    })?;
    rows.collect()
}

pub fn set_song(conn: &Connection, id: &ListId, key: &str, h: Here) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO shared_songs (list, key, track_id, here) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (list, key) DO UPDATE SET track_id = ?3, here = ?4",
        params![id.to_string(), key, h.track, h.here],
    )?;
    Ok(())
}
