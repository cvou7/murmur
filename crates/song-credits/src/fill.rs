//! Looking up every library song's credits in the background, when the user
//! turned that on.
//!
//! Slow on purpose: one song at a time, with a pause between, and a longer one
//! after a song whose page had to be opened on its site (most downloads kept
//! theirs). A song is asked about once; the ones where a source didn't answer
//! are tried again after the rest. New songs get their turn as they come.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use murmur_core::{settings, tracks};
use tokio::sync::Notify;

use crate::{producers, SongCredits, SongRef};

const LOOK_ALL_KEY: &str = "song_credits.look_all";
/// After starting, so it's out of the way of everything else.
const FIRST: Duration = Duration::from_secs(60);
const GAP: Duration = Duration::from_secs(3);
const GAP_AFTER_PAGE: Duration = Duration::from_secs(20);
/// Nothing to look up now.
const IDLE: Duration = Duration::from_secs(60);
/// The sources didn't answer a few times in a row: likely no connection.
const TROUBLE: Duration = Duration::from_secs(10 * 60);
const MAX_SILENT: u32 = 3;
/// Times a song is tried in one run of the app when a source doesn't answer.
const TRIES: u32 = 2;

#[derive(Default)]
pub struct Fill {
    turned_on: Notify,
    /// Songs a source didn't answer for, and how often.
    tried: Mutex<HashMap<i64, u32>>,
}

/// Library songs never looked up, then those where a source didn't answer.
/// The second value says which it is.
const PENDING: &str = "SELECT t.id, c.key IS NULL FROM tracks t
     LEFT JOIN song_credits c ON c.key = 't:' || t.id
     WHERE t.hidden = 0
       AND (c.key IS NULL OR (json_array_length(c.answer, '$.unreachable') > 0
            AND julianday('now') - julianday(c.checked_at) > 1.0 / 24))
     ORDER BY c.key IS NOT NULL, t.id DESC";

impl SongCredits {
    pub fn look_all(&self) -> rusqlite::Result<bool> {
        Ok(settings::get(&self.db.conn(), LOOK_ALL_KEY)?.unwrap_or(false))
    }

    pub fn set_look_all(&self, on: bool) -> rusqlite::Result<()> {
        settings::set(&self.db.conn(), LOOK_ALL_KEY, &on)?;
        if on {
            self.fill.turned_on.notify_one();
        }
        Ok(())
    }

    /// Library songs, and how many of them were never looked up.
    pub fn left_to_look_up(&self) -> rusqlite::Result<(i64, i64)> {
        self.db.conn().query_row(
            "SELECT COUNT(*), COUNT(*) FILTER (WHERE NOT EXISTS
                (SELECT 1 FROM song_credits c WHERE c.key = 't:' || t.id))
             FROM tracks t WHERE t.hidden = 0",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    }

    fn next_to_look_up(&self) -> rusqlite::Result<Option<i64>> {
        let conn = self.db.conn();
        let tried = self.fill.tried.lock().unwrap_or_else(|e| e.into_inner());
        let mut st = conn.prepare(PENDING)?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            if tried.get(&id).is_none_or(|n| *n < TRIES) {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    /// Looks up the next song. `None` when none is left; else whether its
    /// sources answered, and whether its page had to be opened.
    pub async fn look_up_next(&self) -> rusqlite::Result<Option<(bool, bool)>> {
        let Some(id) = self.next_to_look_up()? else {
            return Ok(None);
        };
        let page = {
            let conn = self.db.conn();
            match tracks::get(&conn, id)? {
                Some(t) => t.source_url.is_some() && producers::kept_page(&conn, &t)?.is_none(),
                None => false,
            }
        };
        let song = SongRef {
            track_id: Some(id),
            ..Default::default()
        };
        let answered = match self.credits(&song, false).await {
            Ok(a) => a.unreachable.is_empty(),
            Err(e) => {
                tracing::info!(track_id = id, "couldn't look up a song's credits: {e:?}");
                false
            }
        };
        if !answered {
            let mut tried = self.fill.tried.lock().unwrap_or_else(|e| e.into_inner());
            *tried.entry(id).or_default() += 1;
        }
        Ok(Some((answered, page)))
    }
}

pub(crate) async fn run(c: SongCredits) {
    tokio::time::sleep(FIRST).await;
    let mut silent = 0;
    loop {
        let on = c.look_all().unwrap_or(false) && c.enabled().unwrap_or(false);
        let next = if on { c.look_up_next().await } else { Ok(None) };
        let wait = match next {
            Ok(Some((answered, page))) => {
                silent = if answered { 0 } else { silent + 1 };
                if silent >= MAX_SILENT {
                    silent = 0;
                    TROUBLE
                } else if page {
                    GAP_AFTER_PAGE
                } else {
                    GAP
                }
            }
            Ok(None) => IDLE,
            Err(e) => {
                tracing::warn!("couldn't look for songs without credits: {e}");
                IDLE
            }
        };
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = c.fill.turned_on.notified() => {}
        }
    }
}
