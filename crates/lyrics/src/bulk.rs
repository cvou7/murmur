//! "Find new lyrics" for many songs: picked ones, a playlist or the whole
//! library, looked up one at a time in the background.
//!
//! Only lyrics that could be better are asked about: none, or words that
//! aren't synced, wherever they came from (the file's tags too). The user's
//! own lyrics and a version they picked are never touched, and no music file
//! is written. What each song had is kept, so the whole run can be undone.
//! The run is in the database: it goes on after a restart.
//!
//! The user can also stop using the lyrics that came with songs' files: those
//! are dropped from Murmur (the files keep them), stay dropped when files are
//! read again, and the sites are asked instead. A song they have nothing for
//! is left with none.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::netease::Possible;
use crate::store::{self, Found};
use crate::{LookupError, Lyrics, Song, SongRef};

pub const CREATE: &str = "
    CREATE TABLE lyrics_finds (
        track_id INTEGER PRIMARY KEY,
        -- waiting, synced, plain, same, kept or failed.
        state    TEXT NOT NULL DEFAULT 'waiting',
        tries    INTEGER NOT NULL DEFAULT 0,
        -- JSON, for a song that changed: what it had, and what it shows now.
        before   TEXT,
        after    TEXT
    );
";

/// Songs whose file lyrics the user stopped using.
pub const CREATE_FILES_OFF: &str = "
    CREATE TABLE lyrics_files_off (
        track_id INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE
    );
    ALTER TABLE lyrics_finds ADD COLUMN dropped INTEGER NOT NULL DEFAULT 0;
";

pub(crate) fn file_off(conn: &rusqlite::Connection, id: i64) -> bool {
    conn.query_row(
        "SELECT 1 FROM lyrics_files_off WHERE track_id = ?1",
        [id],
        |_| Ok(()),
    )
    .is_ok()
}

fn from_a_file(f: &Found) -> bool {
    matches!(f.source.as_str(), "file" | "lrc_file")
}

/// A song a site keeps not answering for is given up on.
const MAX_TRIES: u32 = 5;
/// With a site down but another answering, the answer counts after this many.
const PARTIAL_TRIES: u32 = 2;
/// Songs in a row nobody answered for before pausing: offline, most likely.
const OFFLINE_AFTER: u32 = 3;
/// The pause then, in gaps between songs (five minutes at two seconds).
const OFFLINE_PAUSE: u32 = 150;

#[derive(Default)]
pub struct Worker {
    wake: Notify,
    offline: AtomicBool,
    /// One pass at a time.
    busy: tokio::sync::Mutex<()>,
}

/// How the latest run is going.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Status {
    pub total: i64,
    pub waiting: i64,
    /// Now synced.
    pub synced: i64,
    /// Had none, now have words that aren't synced.
    pub plain: i64,
    /// Nothing better on the sites.
    pub same: i64,
    /// Left alone: already synced, instrumental, the user's own or picked.
    pub kept: i64,
    pub failed: i64,
    /// The sites aren't answering; it tries again by itself.
    pub offline: bool,
    /// Songs whose file lyrics were dropped that now have none.
    pub none: i64,
    /// Songs, in all, whose file lyrics aren't used.
    pub files_off: i64,
    /// Something changed that Undo would put back.
    pub undo: bool,
}

/// What a song had before the run.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Had {
    pub(crate) found: Option<Found>,
    pub(crate) others: Vec<Found>,
    possible: Vec<Possible>,
    tried: Vec<String>,
}

/// 0 nothing, 1 words, 2 synced (or nothing to sing).
fn rank(f: Option<&Found>) -> u8 {
    match f {
        None => 0,
        Some(f) if f.lyrics.synced.is_some() || f.lyrics.instrumental => 2,
        Some(_) => 1,
    }
}

impl Lyrics {
    /// Adds songs to the run (all of the library's for `None`). With nothing
    /// waiting it's a new run, and the last one can no longer be undone.
    pub fn bulk_start(&self, ids: Option<&[i64]>) -> Result<Status, LookupError> {
        {
            let mut conn = self.db.conn();
            let tx = conn.transaction()?;
            let running: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM lyrics_finds WHERE state = 'waiting')",
                [],
                |r| r.get(0),
            )?;
            if !running {
                tx.execute("DELETE FROM lyrics_finds", [])?;
            }
            // A song already dealt with in this run keeps what it had.
            match ids {
                Some(ids) => {
                    let mut add = tx.prepare(
                        "INSERT OR IGNORE INTO lyrics_finds (track_id)
                         SELECT id FROM tracks WHERE id = ?1",
                    )?;
                    for id in ids {
                        add.execute([id])?;
                    }
                }
                None => {
                    tx.execute(
                        "INSERT OR IGNORE INTO lyrics_finds (track_id) SELECT id FROM tracks",
                        [],
                    )?;
                }
            }
            tx.commit()?;
        }
        self.bulk.wake.notify_one();
        self.bulk_status()
    }

    pub fn bulk_status(&self) -> Result<Status, LookupError> {
        let conn = self.db.conn();
        let mut s = conn.query_row(
            "SELECT COUNT(*),
                    COALESCE(SUM(state = 'waiting'), 0), COALESCE(SUM(state = 'synced'), 0),
                    COALESCE(SUM(state = 'plain'), 0), COALESCE(SUM(state = 'same'), 0),
                    COALESCE(SUM(state = 'kept'), 0), COALESCE(SUM(state = 'failed'), 0),
                    COALESCE(SUM(dropped AND state NOT IN ('waiting', 'kept') AND after = 'null'
                                 AND json_extract(before, '$.found') IS NOT NULL), 0),
                    (SELECT COUNT(*) FROM lyrics_files_off),
                    COALESCE(SUM(after IS NOT NULL OR dropped), 0) > 0
             FROM lyrics_finds",
            [],
            |r| {
                Ok(Status {
                    total: r.get(0)?,
                    waiting: r.get(1)?,
                    synced: r.get(2)?,
                    plain: r.get(3)?,
                    same: r.get(4)?,
                    kept: r.get(5)?,
                    failed: r.get(6)?,
                    offline: false,
                    none: r.get(7)?,
                    files_off: r.get(8)?,
                    undo: r.get(9)?,
                })
            },
        )?;
        s.offline = s.waiting > 0 && self.bulk.offline.load(Ordering::Relaxed);
        Ok(s)
    }

    /// Stops using the lyrics that came with these songs' files (all songs
    /// for `None`) and looks for others online. The files aren't touched;
    /// the user's own lyrics stay. Part of the run, so Undo brings them back.
    pub fn drop_file_lyrics(&self, ids: Option<&[i64]>) -> Result<Status, LookupError> {
        let ids: Vec<i64> = match ids {
            Some(ids) => ids.to_vec(),
            None => {
                let conn = self.db.conn();
                let mut st = conn.prepare("SELECT id FROM tracks")?;
                let rows = st.query_map([], |r| r.get(0))?;
                rows.collect::<rusqlite::Result<_>>()?
            }
        };
        self.bulk_start(Some(&ids))?;
        for id in ids {
            // A song that has left the library is passed over.
            let Ok(song) = self.of_track(id) else {
                continue;
            };
            let mut had = self.had(&song.key);
            // Not looked at yet: the file's own lyrics are what it has.
            if had.is_none() {
                had = self.unread_file(&song)?;
            }
            self.db.conn().execute(
                "INSERT OR IGNORE INTO lyrics_files_off (track_id) VALUES (?1)",
                [id],
            )?;
            self.without_file(&song)?;
            let now = self.cached(&song.key).and_then(|e| e.found);
            let had = had.map(|h| serde_json::to_string(&h).expect("lyrics serialize"));
            self.db.conn().execute(
                "UPDATE lyrics_finds SET state = 'waiting', tries = 0, dropped = 1,
                        before = CASE WHEN after IS NULL THEN ?2 ELSE before END, after = ?3
                 WHERE track_id = ?1",
                params![
                    id,
                    had,
                    serde_json::to_string(&now).expect("lyrics serialize")
                ],
            )?;
        }
        self.bulk.wake.notify_one();
        self.bulk_status()
    }

    /// Reads and keeps the lyrics of a file nothing has looked at, so what
    /// the song loses is known.
    fn unread_file(&self, song: &Song) -> Result<Option<Had>, LookupError> {
        if file_off(&self.db.conn(), song.track_id.unwrap_or_default()) {
            return Ok(None);
        }
        let Some((lyrics, from)) = song.file.as_deref().and_then(crate::local::read) else {
            return Ok(None);
        };
        let found = Found {
            lyrics,
            source: from.source().to_string(),
            note: None,
        };
        store::put(&self.db.conn(), &song.entry(Some(found), &["file"]))?;
        Ok(self.had(&song.key))
    }

    /// Takes the file's versions out of what's kept for a song. A site's
    /// version kept beside them takes their place.
    fn without_file(&self, song: &Song) -> Result<(), LookupError> {
        let Some(mut had) = self.had(&song.key) else {
            return Ok(());
        };
        had.others.retain(|f| !from_a_file(f));
        if had.found.as_ref().is_some_and(from_a_file) {
            had.tried.retain(|t| t != "chosen");
            had.found = crate::best_of(&had.others).map(|i| had.others.remove(i));
        }
        // Nothing left: as if never looked at, so the sites get asked.
        let keep = had.found.is_some();
        self.put_back(song, keep.then_some(had))
    }

    /// Uses the files' own lyrics again, wherever they were dropped. Songs a
    /// site has words for keep those, with the file's to switch to.
    pub fn use_file_lyrics(&self) -> Result<Status, LookupError> {
        let ids: Vec<i64> = {
            let conn = self.db.conn();
            let mut st = conn.prepare("SELECT track_id FROM lyrics_files_off")?;
            let rows = st.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        // The run that dropped them is over with them.
        self.db.conn().execute_batch(
            "DELETE FROM lyrics_files_off; DELETE FROM lyrics_finds WHERE dropped;",
        )?;
        for id in ids {
            let Ok(song) = self.of_track(id) else {
                continue;
            };
            // Forgotten, so the file is read and compared again when the song
            // plays. A picked version stays.
            let picked = self.cached(&song.key).is_some_and(|e| e.tried("chosen"));
            if !picked {
                store::forget(&self.db.conn(), &song.key)?;
            }
        }
        self.wake.notify_one();
        self.bulk_status()
    }

    pub(crate) fn bulk_waiting(&self) -> bool {
        self.bulk_status().is_ok_and(|s| s.waiting > 0)
    }

    /// Stops the run. What it found stays, and can still be undone.
    pub fn bulk_stop(&self) -> Result<Status, LookupError> {
        // Songs whose file lyrics were dropped stay listed, for Undo.
        self.db.conn().execute_batch(
            "UPDATE lyrics_finds SET state = 'same' WHERE state = 'waiting' AND dropped;
             DELETE FROM lyrics_finds WHERE state = 'waiting';",
        )?;
        self.bulk_status()
    }

    /// Stops the run and gives every changed song back what it had, unless it
    /// shows something else by now.
    pub fn bulk_undo(&self) -> Result<Status, LookupError> {
        let changed: Vec<(i64, Option<String>, String)> = {
            let conn = self.db.conn();
            // Files count again first, so what comes back stays.
            conn.execute(
                "DELETE FROM lyrics_files_off WHERE track_id IN
                     (SELECT track_id FROM lyrics_finds WHERE dropped)",
                [],
            )?;
            let mut st = conn.prepare(
                "SELECT track_id, before, after FROM lyrics_finds WHERE after IS NOT NULL",
            )?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for (id, before, after) in changed {
            let Ok(song) = self.of_track(id) else {
                continue;
            };
            let now = self.cached(&song.key);
            let found = now.and_then(|e| e.found);
            let untouched = serde_json::to_string(&found).ok() == Some(after);
            if untouched {
                self.put_back(&song, before.and_then(|b| serde_json::from_str(&b).ok()))?;
            }
        }
        self.db.conn().execute("DELETE FROM lyrics_finds", [])?;
        self.bulk_status()
    }

    fn of_track(&self, id: i64) -> Result<Song, LookupError> {
        self.resolve(&SongRef {
            track_id: Some(id),
            ..Default::default()
        })
    }

    pub(crate) fn had(&self, key: &str) -> Option<Had> {
        self.cached(key).map(|e| Had {
            found: e.found,
            others: e.others.unwrap_or_default(),
            possible: e.possible.unwrap_or_default(),
            tried: e.tried,
        })
    }

    pub(crate) fn put_back(&self, song: &Song, had: Option<Had>) -> Result<(), LookupError> {
        store::forget(&self.db.conn(), &song.key)?;
        if let Some(h) = had {
            let mut e = song.entry(h.found, &[]);
            e.tried = h.tried;
            e.others = Some(h.others);
            e.possible = Some(h.possible);
            store::put(&self.db.conn(), &e)?;
        }
        Ok(())
    }

    fn mark(&self, id: i64, state: &str) -> rusqlite::Result<()> {
        self.db.conn().execute(
            "UPDATE lyrics_finds SET state = ?2 WHERE track_id = ?1",
            params![id, state],
        )?;
        Ok(())
    }

    /// One song of the run. `Ok(false)`: no site was asked, so no pause is due.
    async fn bulk_one(&self, id: i64, tries: u32) -> Result<bool, LookupError> {
        let song = self.of_track(id)?;
        let mut had = self.had(&song.key);
        // Not looked at yet: the file's own lyrics are what it has.
        if had.is_none() {
            if let Some(f) = self.file_lyrics(&song).await {
                store::put(&self.db.conn(), &song.entry(Some(f), &["file"]))?;
                had = self.had(&song.key);
            }
        }
        let found = had.as_ref().and_then(|h| h.found.as_ref());
        let picked = had
            .as_ref()
            .is_some_and(|h| h.tried.iter().any(|t| t == "chosen"));
        if self.own(&song).is_some() || picked || rank(found) == 2 {
            self.mark(id, "kept")?;
            return Ok(false);
        }
        let was = rank(found);
        let answer = self
            .lyrics(
                &SongRef {
                    track_id: Some(id),
                    ..Default::default()
                },
                true,
            )
            .await?;
        // Stopped or undone while the sites were being asked: nothing changes.
        let still: Option<i64> = self
            .db
            .conn()
            .query_row(
                "SELECT 1 FROM lyrics_finds WHERE track_id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        if still.is_none() {
            self.put_back(&song, had)?;
            return Ok(true);
        }
        let now = self.cached(&song.key).and_then(|e| e.found);
        let state = match rank(now.as_ref()) {
            2 => "synced",
            1 if was == 0 => "plain",
            // A site that didn't answer may have it: once more, later.
            _ if answer.unanswered && tries + 1 < PARTIAL_TRIES => "waiting",
            _ => "same",
        };
        let json = |v: &Option<Found>| serde_json::to_string(v).expect("lyrics serialize");
        let old = had.as_ref().and_then(|h| h.found.clone());
        let (before, after) = match json(&old) == json(&now) {
            true => (None, None),
            false => (
                had.map(|h| serde_json::to_string(&h).expect("lyrics serialize")),
                Some(json(&now)),
            ),
        };
        self.db.conn().execute(
            "UPDATE lyrics_finds SET state = ?2, tries = tries + 1,
                    before = COALESCE(before, ?3), after = COALESCE(?4, after)
             WHERE track_id = ?1",
            params![id, state, before, after],
        )?;
        Ok(true)
    }

    /// Works through the songs waiting, pausing between lookups so a large
    /// library doesn't hammer the sites.
    pub async fn find_waiting(&self) {
        let _one = self.bulk.busy.lock().await;
        let mut silent = 0;
        loop {
            let next: Option<(i64, u32)> = self
                .db
                .conn()
                .query_row(
                    "SELECT track_id, tries FROM lyrics_finds WHERE state = 'waiting'
                     ORDER BY tries, track_id LIMIT 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .unwrap_or_default();
            let Some((id, tries)) = next else {
                return;
            };
            let asked = match self.bulk_one(id, tries).await {
                Ok(asked) => {
                    silent = 0;
                    self.bulk.offline.store(false, Ordering::Relaxed);
                    asked
                }
                Err(LookupError::Db(m)) => {
                    tracing::info!(error = %m, "finding new lyrics failed for a song");
                    silent += 1;
                    let state = match tries + 1 >= MAX_TRIES {
                        true => "failed",
                        false => "waiting",
                    };
                    let marked = self.db.conn().execute(
                        "UPDATE lyrics_finds SET state = ?2, tries = tries + 1 WHERE track_id = ?1",
                        params![id, state],
                    );
                    if marked.is_err() {
                        return;
                    }
                    true
                }
                // The song left the library.
                Err(_) => {
                    if self
                        .db
                        .conn()
                        .execute("DELETE FROM lyrics_finds WHERE track_id = ?1", [id])
                        .is_err()
                    {
                        return;
                    }
                    false
                }
            };
            if silent >= OFFLINE_AFTER {
                self.bulk.offline.store(true, Ordering::Relaxed);
                tokio::time::sleep(self.gap * OFFLINE_PAUSE).await;
            } else if asked {
                tokio::time::sleep(self.gap).await;
            }
        }
    }

    pub(crate) fn spawn_bulk(&self) {
        let me = self.clone();
        tokio::spawn(async move {
            // Let the app start first.
            tokio::time::sleep(Duration::from_secs(10)).await;
            loop {
                me.find_waiting().await;
                me.bulk.wake.notified().await;
            }
        });
    }
}
