//! What the module that shares playlists may do here, through the core.

use std::collections::{HashMap, HashSet};

use murmur_core::shared_lists::{Listing, Playlists, SongRef};
use rusqlite::{params, Connection, OptionalExtension};

use crate::store::{self, Error};

pub struct Access;

impl From<Error> for anyhow::Error {
    fn from(e: Error) -> Self {
        match e {
            Error::NotFound(m) | Error::Invalid(m) | Error::Db(m) => anyhow::anyhow!(m),
        }
    }
}

fn entries(conn: &Connection, id: i64) -> rusqlite::Result<Vec<(i64, i64)>> {
    let mut st = conn.prepare(
        "SELECT id, track_id FROM playlist_entries WHERE playlist_id = ?1 ORDER BY position",
    )?;
    let rows = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

impl Playlists for Access {
    fn read(&self, conn: &Connection, id: i64) -> anyhow::Result<Option<Listing>> {
        let found: Option<(String, Option<String>)> = conn
            .query_row(
                "SELECT name, description FROM playlists WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((name, description)) = found else {
            return Ok(None);
        };
        Ok(Some(Listing {
            name,
            description,
            tracks: entries(conn, id)?.into_iter().map(|(_, t)| t).collect(),
        }))
    }

    fn create(&self, conn: &Connection, name: &str) -> anyhow::Result<i64> {
        Ok(store::create(conn, name)?.id)
    }

    fn set_details(
        &self,
        conn: &Connection,
        id: i64,
        name: &str,
        description: Option<&str>,
    ) -> anyhow::Result<()> {
        let name = store::clean_name(name)?;
        let description = description.and_then(store::clean_description);
        conn.execute(
            "UPDATE playlists SET name = ?2, description = ?3
             WHERE id = ?1 AND (name <> ?2 OR description IS NOT ?3)",
            params![id, name, description],
        )?;
        Ok(())
    }

    fn set_songs(&self, conn: &Connection, id: i64, tracks: &[i64]) -> anyhow::Result<()> {
        let old = entries(conn, id)?;
        if old.iter().map(|(_, t)| t).eq(tracks) {
            return Ok(());
        }
        // Songs that stay keep their entry, and with it when they were added.
        let want: HashSet<i64> = tracks.iter().copied().collect();
        let mut have: HashMap<i64, i64> = HashMap::new();
        for (entry, track) in old {
            if want.contains(&track) {
                have.insert(track, entry);
            } else {
                conn.execute("DELETE FROM playlist_entries WHERE id = ?1", [entry])?;
            }
        }
        for (i, t) in tracks.iter().enumerate() {
            match have.get(t) {
                Some(entry) => conn.execute(
                    "UPDATE playlist_entries SET position = ?2 WHERE id = ?1",
                    params![entry, i as i64],
                )?,
                None => conn.execute(
                    "INSERT OR IGNORE INTO playlist_entries (playlist_id, track_id, position)
                     VALUES (?1, ?2, ?3)",
                    params![id, t, i as i64],
                )?,
            };
        }
        store::touch(conn, id)?;
        Ok(())
    }

    fn songs(&self, conn: &Connection, songs: &[SongRef]) -> anyhow::Result<Vec<i64>> {
        Ok(crate::murmur::bring_in(conn, songs)?)
    }
}
