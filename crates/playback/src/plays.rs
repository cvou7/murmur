//! The play log.
//!
//! Every song that plays long enough is logged as a play, with when it
//! started, which song it was and where it played from (`local`, `youtube`
//! or `soundcloud`). A song counts once it has really played for a quarter
//! of its length or two minutes, whichever comes first
//! , and only songs of 30 seconds or more count. Time skipped
//! over by seeking isn't listening, so it doesn't count.
//!
//! A song the user moved on from before it counted (next, another song,
//! clearing the queue) is logged separately as a skip, but only after
//! [`MIN_SKIP`] seconds of listening: pressing next through a playlist to
//! find something is browsing, not skipping, and leaves no trace. A song
//! that ends by itself is never a skip, even a short one.
//!
//! The log lives in `playback_plays`. Plays remember the song's link and
//! names as well as its library entry, so a stream played before it was
//! added to the library still counts for it, and later stats work for songs
//! that were never added.

use std::collections::HashMap;

use murmur_core::tracks;
use rusqlite::{params, Connection};
use serde::Serialize;

use crate::forget::{was_removed, ALONE};
use crate::queue::Uid;

/// Songs shorter than this never count (Last.fm's rule).
pub const MIN_LENGTH: f64 = 30.0;
/// The share of a song that makes a play.
pub const COUNT_SHARE: f64 = 0.25;
/// A song counts after this many seconds even if it's long.
pub const COUNT_AFTER: f64 = 120.0;
/// Seconds of listening before moving on counts as a skip. Less is
/// browsing (nexting through songs to find one) and isn't logged.
pub const MIN_SKIP: f64 = 5.0;
/// mpv reports the position several times a second; a bigger jump than
/// this between two reports is a seek, not listening.
const MAX_STEP: f64 = 3.0;

/// A song as the log records it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Song {
    pub track_id: Option<i64>,
    /// `local`, `youtube` or `soundcloud`.
    pub source: String,
    /// The song's page on its site, when it has one.
    pub url: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    /// The stream's own picture link, for a song with no library entry.
    pub cover_url: Option<String>,
}

/// Whether moving on after `listened` seconds is a skip rather than browsing.
pub fn is_skip(listened: f64) -> bool {
    listened >= MIN_SKIP
}

/// Whether `listened` seconds of a song `duration` long make a play.
pub fn counts(listened: f64, duration: Option<f64>) -> bool {
    match duration {
        Some(d) if d < MIN_LENGTH => false,
        Some(d) => listened >= (d * COUNT_SHARE).min(COUNT_AFTER),
        // Length not known yet: only the two-minute rule can apply.
        None => listened >= COUNT_AFTER,
    }
}

/// One song from when it starts playing until the player moves on.
#[derive(Debug, Clone)]
pub struct Listen {
    /// The queue item, so a song queued twice is two listens.
    pub uid: Uid,
    pub song: Song,
    /// Unix seconds when it started.
    pub started: i64,
    /// Seconds actually played.
    pub listened: f64,
    last_pos: Option<f64>,
    /// Logged as a play already.
    pub counted: bool,
    /// Announced as now playing already.
    pub announced: bool,
    /// Its row in the History list, and whether that row has the song's names.
    pub history_id: Option<i64>,
    pub history_named: bool,
    /// Its row in the play log, once it counted.
    pub play_id: Option<i64>,
}

impl Listen {
    pub fn new(uid: Uid, song: Song, started: i64) -> Listen {
        Listen {
            uid,
            song,
            started,
            listened: 0.0,
            last_pos: None,
            counted: false,
            announced: false,
            history_id: None,
            history_named: false,
            play_id: None,
        }
    }

    /// A position report while playing. True when this report is the one
    /// that made the song count, so it's logged exactly once.
    pub fn tick(&mut self, position: f64, duration: Option<f64>) -> bool {
        if let Some(last) = self.last_pos {
            let step = position - last;
            if step > 0.0 && step <= MAX_STEP {
                self.listened += step;
            }
        }
        self.last_pos = Some(position);
        if let Some(d) = duration.filter(|d| *d > 0.0) {
            self.song.duration = Some(d);
        }
        if !self.counted && counts(self.listened, self.song.duration) {
            self.counted = true;
            return true;
        }
        false
    }

    /// The user moved the position (a seek or a restart): the next report
    /// starts a new stretch of listening.
    pub fn jumped(&mut self) {
        self.last_pos = None;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Play,
    Skip,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Play => "play",
            Kind::Skip => "skip",
        }
    }
}

pub const MIGRATION_SQL: &str = "
    CREATE TABLE playback_plays (
        id        INTEGER PRIMARY KEY,
        -- When the song started, UTC.
        played_at TEXT NOT NULL,
        kind      TEXT NOT NULL CHECK (kind IN ('play', 'skip')),
        track_id  INTEGER REFERENCES tracks (id) ON DELETE SET NULL,
        source    TEXT NOT NULL,
        url       TEXT,
        title     TEXT,
        artist    TEXT,
        album     TEXT,
        duration  REAL,
        -- Seconds actually played when it was logged.
        listened  REAL NOT NULL
    );
    CREATE INDEX playback_plays_track ON playback_plays (track_id);
    CREATE INDEX playback_plays_url ON playback_plays (url);
    CREATE INDEX playback_plays_time ON playback_plays (played_at);
";

/// Everything that started playing, for the History page:
/// finding a song heard once and forgotten. Unlike the play log it keeps
/// every start, even a song skipped at once or never played long enough to
/// count, and it has no say in plays, stats or scrobbles. Songs already in the
/// play log are copied in once, so History reaches back as far as that does.
pub const HISTORY_SQL: &str = "
    CREATE TABLE playback_history (
        id         INTEGER PRIMARY KEY,
        started_at TEXT NOT NULL,
        track_id   INTEGER REFERENCES tracks (id) ON DELETE SET NULL,
        source     TEXT NOT NULL,
        url        TEXT,
        title      TEXT,
        artist     TEXT,
        album      TEXT,
        duration   REAL
    );
    CREATE INDEX playback_history_time ON playback_history (started_at);
    INSERT INTO playback_history (started_at, track_id, source, url, title, artist, album, duration)
        SELECT played_at, track_id, source, url, title, artist, album, duration
          FROM playback_plays ORDER BY id;
";

/// How long a song was really heard, for the Stats page.
/// `listened` is what had played when the entry was logged, which for a play
/// is only the moment it counted; `heard` is filled in when the player moves
/// on. NULL means it wasn't measured (plays from before this, or the app was
/// killed mid-song), and stats then leave it out rather than guess. A skip is
/// logged at the end, so its `listened` is already the whole of it.
pub const HEARD_SQL: &str = "
    ALTER TABLE playback_plays ADD COLUMN heard REAL;
    UPDATE playback_plays SET heard = listened WHERE kind = 'skip';
";

/// Totals from another player (MusicBee), one row per song. They aren't
/// log entries (no dates for each play), so they're kept apart and only
/// added to the counts. Importing again replaces them.
pub const IMPORTED_SQL: &str = "
    CREATE TABLE playback_imported_counts (
        track_id    INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        source      TEXT NOT NULL,
        plays       INTEGER NOT NULL DEFAULT 0,
        skips       INTEGER NOT NULL DEFAULT 0,
        last_played TEXT
    );
";

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ImportedCount {
    pub track_id: i64,
    #[serde(default)]
    pub plays: u64,
    #[serde(default)]
    pub skips: u64,
    /// UTC, `2026-12-01T20:15:00Z`.
    #[serde(default)]
    pub last_played: Option<String>,
}

/// Saves another player's totals, replacing what that player gave before.
/// Songs no longer in the library are left out. Returns how many were saved.
pub fn import_counts(
    conn: &mut Connection,
    source: &str,
    items: &[ImportedCount],
) -> rusqlite::Result<usize> {
    let tx = conn.transaction()?;
    let mut n = 0;
    for i in items {
        n += tx.execute(
            "INSERT INTO playback_imported_counts (track_id, source, plays, skips, last_played)
             SELECT ?1, ?2, ?3, ?4, ?5 WHERE EXISTS (SELECT 1 FROM tracks WHERE id = ?1)
             ON CONFLICT (track_id) DO UPDATE SET source = ?2, plays = ?3, skips = ?4, last_played = ?5",
            params![i.track_id, source, i.plays as i64, i.skips as i64, i.last_played],
        )?;
    }
    tx.commit()?;
    Ok(n)
}

/// Removes another player's totals (undoing an import).
pub fn remove_imported(conn: &Connection, source: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM playback_imported_counts WHERE source = ?1",
        [source],
    )
}

/// Plays from another service (Last.fm), each with its own time. Kept apart
/// from Murmur's own log so an import can be undone exactly. A play whose
/// song isn't in the library is kept by name, with no `track_id`: it's flagged
/// as unmatched, and a later import fills the match in once the song exists.
pub const IMPORTED_PLAYS_SQL: &str = "
    CREATE TABLE playback_imported_plays (
        id        INTEGER PRIMARY KEY,
        source    TEXT NOT NULL,
        played_at TEXT NOT NULL,
        track_id  INTEGER REFERENCES tracks (id) ON DELETE SET NULL,
        artist    TEXT NOT NULL,
        title     TEXT NOT NULL,
        album     TEXT,
        UNIQUE (source, played_at, artist, title)
    );
    CREATE INDEX playback_imported_plays_track ON playback_imported_plays (track_id);
";

/// How far apart two plays of one song can be and still be the same play.
/// Murmur scrobbles a song with the time it started, so real duplicates are
/// seconds apart at most; a few minutes allows for clocks that disagree.
pub const SAME_PLAY_WITHIN: i64 = 180;

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ImportedPlay {
    /// UTC, `2026-12-01T20:15:00Z`.
    pub played_at: String,
    #[serde(default)]
    pub track_id: Option<i64>,
    pub artist: String,
    pub title: String,
    #[serde(default)]
    pub album: Option<String>,
}

#[derive(Debug, Clone, Default, serde::Serialize, PartialEq)]
pub struct ImportedPlaysResult {
    /// Plays that are new to Murmur (saved, unless this was a dry run).
    pub added: usize,
    /// Of those, plays whose song isn't in the library.
    pub unmatched: usize,
    /// Already in Murmur's own play log (Murmur scrobbled them itself).
    pub in_own_log: usize,
    /// Brought in by an earlier import (a match may have been filled in).
    pub already_imported: usize,
    /// Songs whose count the other player's totals (MusicBee) already cover:
    /// the larger of the two counts is used, so nothing counts twice.
    pub songs_with_other_totals: usize,
}

fn own_play_exists(conn: &Connection, p: &ImportedPlay) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (
            SELECT 1 FROM playback_plays
             WHERE kind = 'play'
               AND ABS(CAST(strftime('%s', played_at) AS INTEGER) - CAST(strftime('%s', ?1) AS INTEGER)) <= ?2
               AND ((?3 IS NOT NULL AND track_id = ?3)
                    OR (lower(artist) = lower(?4) AND lower(title) = lower(?5))))",
        params![p.played_at, SAME_PLAY_WITHIN, p.track_id, p.artist, p.title],
        |r| r.get(0),
    )
}

/// The same play, already brought in from another service (Last.fm and
/// ListenBrainz hold the same listening when one was copied to the other).
fn other_service_play_exists(
    conn: &Connection,
    source: &str,
    p: &ImportedPlay,
) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (
            SELECT 1 FROM playback_imported_plays
             WHERE source <> ?6
               AND ABS(CAST(strftime('%s', played_at) AS INTEGER) - CAST(strftime('%s', ?1) AS INTEGER)) <= ?2
               AND ((?3 IS NOT NULL AND track_id = ?3)
                    OR (lower(artist) = lower(?4) AND lower(title) = lower(?5))))",
        params![p.played_at, SAME_PLAY_WITHIN, p.track_id, p.artist, p.title, source],
        |r| r.get(0),
    )
}

/// Saves plays from another service. A play already in Murmur's own log, or
/// brought in before, isn't added again. With `dry_run`, only counts.
pub fn import_plays(
    conn: &mut Connection,
    source: &str,
    items: &[ImportedPlay],
    dry_run: bool,
) -> rusqlite::Result<ImportedPlaysResult> {
    let tx = conn.transaction()?;
    let mut r = ImportedPlaysResult::default();
    let mut other_totals = std::collections::HashSet::new();
    // Plays of songs the user removed stay with those songs.
    let archived = murmur_core::archive::archived_plays(&tx)?;
    for p in items {
        let track_id: Option<i64> = match p.track_id {
            Some(id) => tx
                .query_row("SELECT id FROM tracks WHERE id = ?1", [id], |r| r.get(0))
                .ok(),
            None => None,
        };
        let p = ImportedPlay {
            track_id,
            ..p.clone()
        };
        if own_play_exists(&tx, &p)? {
            r.in_own_log += 1;
            continue;
        }
        let at: Option<i64> = tx.query_row(
            "SELECT CAST(strftime('%s', ?1) AS INTEGER)",
            [&p.played_at],
            |r| r.get(0),
        )?;
        if at.is_some_and(|at| archived.has(&p.title, &p.artist, at, SAME_PLAY_WITHIN)) {
            r.already_imported += 1;
            continue;
        }
        // Deleted here before: it doesn't come back.
        if let Some(at) = at {
            if was_removed(&tx, at, p.track_id, &p.artist, &p.title, SAME_PLAY_WITHIN)? {
                continue;
            }
        }
        if other_service_play_exists(&tx, source, &p)? {
            r.already_imported += 1;
            continue;
        }
        let known: Option<Option<i64>> = tx
            .query_row(
                "SELECT track_id FROM playback_imported_plays
                  WHERE source = ?1 AND played_at = ?2 AND artist = ?3 AND title = ?4",
                params![source, p.played_at, p.artist, p.title],
                |r| r.get(0),
            )
            .ok();
        if let Some(had) = known {
            r.already_imported += 1;
            if had.is_none() && p.track_id.is_some() && !dry_run {
                tx.execute(
                    "UPDATE playback_imported_plays SET track_id = ?5
                      WHERE source = ?1 AND played_at = ?2 AND artist = ?3 AND title = ?4",
                    params![source, p.played_at, p.artist, p.title, p.track_id],
                )?;
            }
            continue;
        }
        r.added += 1;
        if p.track_id.is_none() {
            r.unmatched += 1;
        } else if let Some(id) = p.track_id {
            let has: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM playback_imported_counts WHERE track_id = ?1 AND plays > 0)",
                [id],
                |r| r.get(0),
            )?;
            if has {
                other_totals.insert(id);
            }
        }
        if !dry_run {
            tx.execute(
                "INSERT INTO playback_imported_plays (source, played_at, track_id, artist, title, album)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![source, p.played_at, p.track_id, p.artist, p.title, p.album],
            )?;
        }
    }
    r.songs_with_other_totals = other_totals.len();
    if dry_run {
        tx.rollback()?;
    } else {
        tx.commit()?;
    }
    Ok(r)
}

/// Removes the plays one service brought in (undoing its import).
pub fn remove_imported_plays(conn: &Connection, source: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM playback_imported_plays WHERE source = ?1",
        [source],
    )
}

/// Writes one entry to the log.
pub fn log(conn: &Connection, l: &Listen, kind: Kind) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO playback_plays
            (played_at, kind, track_id, source, url, title, artist, album, duration, listened, heard)
         VALUES (strftime('%Y-%m-%dT%H:%M:%SZ', ?1, 'unixepoch'), ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10,
                 CASE WHEN ?2 = 'skip' THEN ?10 END)",
        params![
            l.started,
            kind.as_str(),
            l.song.track_id,
            l.song.source,
            l.song.url,
            l.song.title,
            l.song.artist,
            l.song.album,
            l.song.duration,
            (l.listened * 10.0).round() / 10.0,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Fills in how long a counted play was heard in the end.
pub fn finish(conn: &Connection, id: i64, listened: f64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE playback_plays SET heard = ?2 WHERE id = ?1",
        params![id, (listened * 10.0).round() / 10.0],
    )?;
    Ok(())
}

/// How close two plays of one song have to start to be the same play, sent
/// twice (a phone that got no answer asks again).
const SENT_TWICE: i64 = 30;

/// Logs a library song played somewhere else (a phone app), in the play log
/// and in History. The other player decided that it counts, so only this
/// log's own floor is kept: songs under [`MIN_LENGTH`] never do. Nothing is
/// logged, and `None` comes back, for those and for a play sent before.
pub fn log_elsewhere(
    conn: &Connection,
    t: &tracks::Track,
    started: i64,
) -> rusqlite::Result<Option<Listen>> {
    if t.duration.is_some_and(|d| d < MIN_LENGTH) {
        return Ok(None);
    }
    let known: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM playback_plays WHERE kind = 'play' AND track_id = ?1
            AND ABS(CAST(strftime('%s', played_at) AS INTEGER) - ?2) <= ?3)",
        params![t.id, started, SENT_TWICE],
        |r| r.get(0),
    )?;
    if known {
        return Ok(None);
    }
    let has_file = t.file_path.is_some() && !t.file_missing;
    let song = Song {
        track_id: Some(t.id),
        source: if has_file {
            "local".into()
        } else {
            t.source.clone()
        },
        url: t.source_url.clone(),
        title: Some(t.title.clone()),
        artist: t.artist.clone(),
        album: t.album.clone(),
        duration: t.duration,
        cover_url: t.cover_url.clone(),
    };
    let mut l = Listen::new(0, song, started);
    // The usual point where a scrobbler counts a song. How much was really
    // played isn't told.
    l.listened = t.duration.map_or(COUNT_AFTER, |d| (d / 2.0).min(240.0));
    log(conn, &l, Kind::Play)?;
    start(conn, &l)?;
    Ok(Some(l))
}

/// Notes that a song started playing (History). Returns the row, so names
/// learned later can be filled in with [`name_start`].
pub fn start(conn: &Connection, l: &Listen) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO playback_history (started_at, track_id, source, url, title, artist, album, duration)
         VALUES (strftime('%Y-%m-%dT%H:%M:%SZ', ?1, 'unixepoch'), ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            l.started,
            l.song.track_id,
            l.song.source,
            l.song.url,
            l.song.title,
            l.song.artist,
            l.song.album,
            l.song.duration,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Fills in what a stream learned after it started.
pub fn name_start(conn: &Connection, id: i64, l: &Listen) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE playback_history SET title = ?2, artist = ?3, album = COALESCE(?4, album),
                duration = COALESCE(?5, duration) WHERE id = ?1",
        params![
            id,
            l.song.title,
            l.song.artist,
            l.song.album,
            l.song.duration
        ],
    )?;
    Ok(())
}

/// One entry of the log, as the API shows it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Entry {
    pub id: i64,
    pub played_at: String,
    pub kind: String,
    pub track_id: Option<i64>,
    pub source: String,
    pub url: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    pub listened: f64,
}

/// The newest entries first.
pub fn recent(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Entry>> {
    let mut stmt = conn.prepare(
        "SELECT id, played_at, kind, track_id, source, url, title, artist, album, duration, listened
         FROM playback_plays ORDER BY id DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], |r| {
        Ok(Entry {
            id: r.get(0)?,
            played_at: r.get(1)?,
            kind: r.get(2)?,
            track_id: r.get(3)?,
            source: r.get(4)?,
            url: r.get(5)?,
            title: r.get(6)?,
            artist: r.get(7)?,
            album: r.get(8)?,
            duration: r.get(9)?,
            listened: r.get(10)?,
        })
    })?;
    rows.collect()
}

/// One listen in the history, from Murmur's own log or an imported one.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct HistoryEntry {
    /// Unique across both logs, `own-12` or `lastfm-7`.
    pub key: String,
    /// UTC, `2026-12-01T20:15:00Z`.
    pub played_at: String,
    pub track_id: Option<i64>,
    /// `local`, `youtube` or `soundcloud`; empty for an imported play with no library song.
    pub source: String,
    pub url: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    /// The service an imported play came from; null for Murmur's own.
    pub imported: Option<String>,
}

/// Everything played, newest first: each start Murmur logged and the imported
/// plays together. A play whose song is in the library shows the library's names.
/// Returns one more than `limit` at most, so the caller can tell if more follow.
pub fn history(
    conn: &Connection,
    q: &str,
    limit: u32,
    offset: u32,
) -> rusqlite::Result<Vec<HistoryEntry>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT key, played_at, track_id, source, url, title, artist, album, duration, imported FROM (
            SELECT 'own-' || p.id AS key, p.started_at AS played_at, t.id AS track_id,
                   COALESCE(t.source, p.source) AS source,
                   COALESCE(t.source_url, p.url) AS url,
                   COALESCE(t.title, p.title, '') AS title,
                   COALESCE(t.artist, p.artist) AS artist,
                   COALESCE(t.album, p.album) AS album,
                   COALESCE(t.duration, p.duration) AS duration,
                   NULL AS imported, p.id AS sort_id
              FROM playback_history p
              LEFT JOIN tracks t ON t.id = COALESCE(
                   p.track_id,
                   (SELECT id FROM tracks WHERE source_url = p.url AND p.url IS NOT NULL LIMIT 1))
            UNION ALL
            SELECT i.source || '-' || i.id, i.played_at, t.id,
                   COALESCE(t.source, ''), t.source_url,
                   COALESCE(t.title, i.title), COALESCE(t.artist, i.artist),
                   COALESCE(t.album, i.album), t.duration, i.source, i.id
              FROM playback_imported_plays i
              LEFT JOIN tracks t ON t.id = i.track_id
            UNION ALL
            -- A play whose entry is gone still counts, so it's listed to be deleted.
            SELECT 'play-' || q.id, q.played_at, t.id, COALESCE(t.source, q.source),
                   COALESCE(t.source_url, q.url), COALESCE(t.title, q.title, ''),
                   COALESCE(t.artist, q.artist), COALESCE(t.album, q.album),
                   COALESCE(t.duration, q.duration), NULL, q.id
              FROM playback_plays q
              LEFT JOIN tracks t ON t.id = COALESCE(
                   q.track_id,
                   (SELECT id FROM tracks WHERE source_url = q.url AND q.url IS NOT NULL LIMIT 1))
             WHERE {ALONE}
         ) WHERE ?3 = '' OR instr(lower(title || ' ' || COALESCE(artist, '') || ' ' || COALESCE(album, '')), lower(?3)) > 0
         ORDER BY played_at DESC, sort_id DESC LIMIT ?1 OFFSET ?2"
    ))?;
    let rows = stmt.query_map(params![limit, offset, q.trim()], |r| {
        Ok(HistoryEntry {
            key: r.get(0)?,
            played_at: r.get(1)?,
            track_id: r.get(2)?,
            source: r.get(3)?,
            url: r.get(4)?,
            title: r.get(5)?,
            artist: r.get(6)?,
            album: r.get(7)?,
            duration: r.get(8)?,
            imported: r.get(9)?,
        })
    })?;
    rows.collect()
}

/// Plays per library song. A stream played before its song was added to
/// the library counts for it through its link.
pub fn counts_by_track(conn: &Connection) -> rusqlite::Result<HashMap<i64, u64>> {
    let mut stmt = conn.prepare(
        "SELECT id, SUM(n) FROM (
            SELECT track_id AS id, COUNT(*) AS n FROM playback_plays
             WHERE kind = 'play' AND track_id IS NOT NULL GROUP BY track_id
            UNION ALL
            SELECT t.id AS id, COUNT(*) AS n FROM playback_plays p
              JOIN tracks t ON t.source_url = p.url
             WHERE p.kind = 'play' AND p.track_id IS NULL GROUP BY t.id
            UNION ALL
            -- Another player's totals and another service's dated plays
            -- describe the same past listening: the larger one is used.
            SELECT id, MAX(n) FROM (
                SELECT track_id AS id, plays AS n FROM playback_imported_counts WHERE plays > 0
                UNION ALL
                SELECT track_id AS id, COUNT(*) AS n FROM playback_imported_plays
                 WHERE track_id IS NOT NULL GROUP BY track_id
            ) GROUP BY id
         ) GROUP BY id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? as u64))
    })?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forget::{deleted_while_playing, forget, restore, Which};

    #[test]
    fn a_play_from_elsewhere_counts_once() {
        let db = murmur_core::Database::open_in_memory().unwrap();
        db.migrate(crate::NAME, crate::store::MIGRATIONS).unwrap();
        let conn = db.conn();
        let add = |title: &str, duration| {
            let t = tracks::NewTrack {
                source: "local".into(),
                title: title.into(),
                duration: Some(duration),
                ..Default::default()
            };
            tracks::insert_or_get(&conn, &t).unwrap().0
        };
        let song = add("a", 200.0);
        let l = log_elsewhere(&conn, &song, 1000).unwrap().unwrap();
        assert_eq!((l.song.track_id, l.listened), (Some(song.id), 100.0));
        assert!(log_elsewhere(&conn, &song, 1005).unwrap().is_none());
        assert!(log_elsewhere(&conn, &song, 1300).unwrap().is_some());
        let short = add("b", 12.0);
        assert!(log_elsewhere(&conn, &short, 1000).unwrap().is_none());
        assert_eq!(counts_by_track(&conn).unwrap()[&song.id], 2);
        assert_eq!(history(&conn, "", 10, 0).unwrap().len(), 2);
    }

    fn song(duration: Option<f64>) -> Song {
        Song {
            source: "local".into(),
            duration,
            ..Default::default()
        }
    }

    /// Plays from `from` to `to` in quarter-second reports.
    fn play(l: &mut Listen, from: f64, to: f64) -> usize {
        let mut fired = 0;
        let mut p = from;
        while p <= to + 1e-9 {
            if l.tick(p, None) {
                fired += 1;
            }
            p += 0.25;
        }
        fired
    }

    #[test]
    fn the_rule_is_a_quarter_or_two_minutes() {
        assert!(!counts(29.0, Some(29.0)), "under 30 seconds never counts");
        assert!(counts(7.5, Some(30.0)));
        assert!(!counts(44.0, Some(180.0)));
        assert!(counts(45.0, Some(180.0)));
        assert!(
            counts(120.0, Some(1200.0)),
            "a long song counts at two minutes"
        );
        assert!(!counts(119.0, Some(1200.0)));
        assert!(!counts(100.0, None));
        assert!(counts(120.0, None));
    }

    #[test]
    fn short_listens_are_browsing_not_skips() {
        assert!(!is_skip(0.0));
        assert!(!is_skip(4.9));
        assert!(is_skip(5.0));
    }

    #[test]
    fn counts_once_at_a_quarter() {
        let mut l = Listen::new(1, song(Some(100.0)), 0);
        assert_eq!(play(&mut l, 0.0, 24.0), 0);
        assert!(!l.counted);
        assert_eq!(play(&mut l, 24.25, 100.0), 1, "logged exactly once");
        assert!(l.counted);
    }

    #[test]
    fn seeking_ahead_is_not_listening() {
        let mut l = Listen::new(1, song(Some(100.0)), 0);
        play(&mut l, 0.0, 10.0);
        // Jumped to near the end: the time skipped over doesn't count.
        assert_eq!(play(&mut l, 95.0, 100.0), 0);
        assert!((l.listened - 15.0).abs() < 0.5, "listened {}", l.listened);
        assert!(!l.counted);
    }

    #[test]
    fn seeking_back_keeps_counting() {
        let mut l = Listen::new(1, song(Some(100.0)), 0);
        play(&mut l, 0.0, 15.0);
        assert!(!l.counted);
        play(&mut l, 0.0, 12.0);
        assert!(l.counted, "15 + 12 seconds of a 100-second song");
    }

    #[test]
    fn length_learned_while_playing() {
        let mut l = Listen::new(1, song(None), 0);
        assert!(!l.tick(0.0, None));
        assert!(!l.tick(0.25, Some(20.0)));
        assert_eq!(l.song.duration, Some(20.0));
        play(&mut l, 0.5, 20.0);
        assert!(!l.counted, "a 20-second song never counts");
    }

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE tracks (id INTEGER PRIMARY KEY, source_url TEXT, source TEXT, title TEXT, artist TEXT, album TEXT, duration REAL);
             INSERT INTO tracks (id, source_url, source, title) VALUES (1, NULL, 'local', 'Lights'), (2, 'https://soundcloud.com/a/b', 'soundcloud', 'B');",
        )
        .unwrap();
        c.execute_batch(MIGRATION_SQL).unwrap();
        c.execute_batch(IMPORTED_SQL).unwrap();
        c.execute_batch(IMPORTED_PLAYS_SQL).unwrap();
        c.execute_batch(HISTORY_SQL).unwrap();
        c.execute_batch(HEARD_SQL).unwrap();
        c.execute_batch(crate::forget::FORGOTTEN_SQL).unwrap();
        c
    }

    #[test]
    fn imported_totals_add_to_the_counts_and_come_out_again() {
        let mut c = db();
        let item = |id, plays| ImportedCount {
            track_id: id,
            plays,
            skips: 1,
            last_played: None,
        };
        // Song 9 isn't in the library: left out.
        let n = import_counts(&mut c, "musicbee", &[item(1, 12), item(9, 3)]).unwrap();
        assert_eq!(n, 1);
        assert_eq!(counts_by_track(&c).unwrap().get(&1), Some(&12));
        // Importing again replaces, never adds up.
        import_counts(&mut c, "musicbee", &[item(1, 13)]).unwrap();
        assert_eq!(counts_by_track(&c).unwrap().get(&1), Some(&13));
        remove_imported(&c, "musicbee").unwrap();
        assert_eq!(counts_by_track(&c).unwrap().get(&1), None);
    }

    #[test]
    fn heard_is_filled_in_when_the_song_is_over() {
        let c = db();
        let heard = |id: i64| -> Option<f64> {
            c.query_row(
                "SELECT heard FROM playback_plays WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
        };
        let mut l = Listen::new(1, song(Some(200.0)), 1_764_900_000);
        l.listened = 50.0;
        let play = log(&c, &l, Kind::Play).unwrap();
        assert_eq!(heard(play), None, "not known until the song is over");
        finish(&c, play, 187.34).unwrap();
        assert_eq!(heard(play), Some(187.3));
        let skip = log(&c, &l, Kind::Skip).unwrap();
        assert_eq!(heard(skip), Some(50.0));
    }

    #[test]
    fn log_and_count() {
        let c = db();
        let mut l = Listen::new(1, song(Some(100.0)), 1_764_900_000);
        l.song.track_id = Some(1);
        l.listened = 50.04;
        log(&c, &l, Kind::Play).unwrap();
        log(&c, &l, Kind::Play).unwrap();
        log(&c, &l, Kind::Skip).unwrap();
        // A stream played before it was in the library counts by its link.
        let mut s = Listen::new(2, song(Some(100.0)), 1_764_900_100);
        s.song.source = "soundcloud".into();
        s.song.url = Some("https://soundcloud.com/a/b".into());
        log(&c, &s, Kind::Play).unwrap();
        let n = counts_by_track(&c).unwrap();
        assert_eq!(n.get(&1), Some(&2), "skips aren't plays");
        assert_eq!(n.get(&2), Some(&1));
        let r = recent(&c, 10).unwrap();
        assert_eq!(r.len(), 4);
        assert_eq!(r[3].played_at, "2025-12-05T02:00:00Z");
        assert_eq!(r[3].listened, 50.0);
        assert_eq!(r[1].kind, "skip");
        assert_eq!(r[0].source, "soundcloud");
    }

    fn lf(at: &str, id: Option<i64>, artist: &str, title: &str) -> ImportedPlay {
        ImportedPlay {
            played_at: at.into(),
            track_id: id,
            artist: artist.into(),
            title: title.into(),
            album: None,
        }
    }

    #[test]
    fn imported_plays_skip_what_murmur_logged_and_what_came_before() {
        let mut c = db();
        // Murmur logged song 1 at 02:00:00 (and scrobbled it).
        let mut l = Listen::new(1, song(Some(100.0)), 1_764_900_000);
        l.song.track_id = Some(1);
        l.song.artist = Some("Otuka".into());
        l.song.title = Some("Lights".into());
        l.listened = 50.0;
        log(&c, &l, Kind::Play).unwrap();
        let items = vec![
            // The same play, a few seconds off: Murmur's own, not added again.
            lf("2025-12-05T02:00:04Z", Some(1), "Otuka", "Lights"),
            // Same song hours later, a different play.
            lf("2025-12-05T09:00:00Z", Some(1), "Otuka", "Lights"),
            // No library song: kept by name, flagged by having no track.
            lf("2025-12-05T10:00:00Z", None, "Nobody", "Unknown"),
            // A song id that isn't in the library counts as unmatched.
            lf("2025-12-05T11:00:00Z", Some(99), "Ghost", "Gone"),
        ];
        let dry = import_plays(&mut c, "lastfm", &items, true).unwrap();
        assert_eq!((dry.added, dry.unmatched, dry.in_own_log), (3, 2, 1));
        assert_eq!(
            counts_by_track(&c).unwrap().get(&1),
            Some(&1),
            "a dry run saves nothing"
        );
        let done = import_plays(&mut c, "lastfm", &items, false).unwrap();
        assert_eq!(done, dry);
        assert_eq!(counts_by_track(&c).unwrap().get(&1), Some(&2));
        // Importing again adds nothing.
        let again = import_plays(&mut c, "lastfm", &items, false).unwrap();
        assert_eq!((again.added, again.already_imported), (0, 3));
        // A later import fills in a match that wasn't there before.
        let found = vec![lf("2025-12-05T10:00:00Z", Some(2), "Nobody", "Unknown")];
        import_plays(&mut c, "lastfm", &found, false).unwrap();
        assert_eq!(counts_by_track(&c).unwrap().get(&2), Some(&1));
        assert_eq!(remove_imported_plays(&c, "lastfm").unwrap(), 3);
        assert_eq!(counts_by_track(&c).unwrap().get(&1), Some(&1));
    }

    #[test]
    fn history_keeps_every_start_and_the_imported_plays() {
        let mut c = db();
        let mut l = Listen::new(1, song(Some(100.0)), 1_764_900_000);
        l.song.track_id = Some(1);
        start(&c, &l).unwrap();
        // Skipped at once: no play, no skip in the log, but it's in History.
        let mut s = Listen::new(2, song(Some(100.0)), 1_764_900_100);
        let id = {
            s.song.source = "youtube".into();
            s.song.url = Some("https://music.youtube.com/watch?v=x".into());
            start(&c, &s).unwrap()
        };
        // The stream's names arrive after it started.
        s.song.title = Some("Quick".into());
        s.song.artist = Some("Someone".into());
        name_start(&c, id, &s).unwrap();
        import_plays(
            &mut c,
            "lastfm",
            &[lf("2025-12-05T09:00:00Z", None, "Nobody", "Unknown")],
            false,
        )
        .unwrap();
        let h = history(&c, "", 10, 0).unwrap();
        let titles: Vec<_> = h.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["Unknown", "Quick", "Lights"]);
        assert_eq!(h[0].imported.as_deref(), Some("lastfm"));
        assert_eq!(h[1].imported, None);
        assert_eq!(h[2].track_id, Some(1));
        assert_eq!(history(&c, "", 1, 1).unwrap()[0].title, "Quick");
        let found = history(&c, " someone ", 10, 0).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Quick");
        // Nothing here counted as a play.
        assert!(!counts_by_track(&c).unwrap().contains_key(&1));
    }

    /// A song heard and counted, one skipped at once, and a Last.fm play.
    fn heard() -> Connection {
        let mut c = db();
        let mut l = Listen::new(1, song(Some(100.0)), 1_764_900_000);
        l.song.track_id = Some(1);
        l.song.title = Some("Lights".into());
        l.song.artist = Some("Band".into());
        l.listened = 60.0;
        start(&c, &l).unwrap();
        log(&c, &l, Kind::Play).unwrap();
        let mut s = Listen::new(2, song(Some(100.0)), 1_764_900_100);
        s.song.title = Some("Quick".into());
        start(&c, &s).unwrap();
        import_plays(&mut c, "lastfm", &[old()], false).unwrap();
        c
    }

    fn old() -> ImportedPlay {
        lf("2025-12-05T09:00:00Z", Some(1), "Band", "Lights")
    }

    fn keys(c: &Connection) -> Vec<String> {
        let h = history(c, "", 50, 0).unwrap();
        h.into_iter().map(|e| e.key).collect()
    }

    #[test]
    fn a_deleted_play_leaves_history_and_counts_and_stays_gone() {
        let mut c = heard();
        let before = keys(&c);
        assert_eq!(before, ["lastfm-1", "own-2", "own-1"]);
        let gone = forget(&mut c, &Which::All).unwrap();
        assert_eq!(gone.entries, 3);
        assert!(keys(&c).is_empty());
        assert!(counts_by_track(&c).unwrap().is_empty());
        // Neither what was imported nor what Murmur scrobbled comes back.
        let scrobbled = lf("2025-12-05T02:00:01Z", None, "band", "lights");
        let r = import_plays(&mut c, "lastfm", &[old(), scrobbled], false).unwrap();
        assert_eq!(r.added, 0);
        restore(&mut c, &gone).unwrap();
        assert_eq!(keys(&c), before);
        assert_eq!(counts_by_track(&c).unwrap().get(&1), Some(&2));
    }

    #[test]
    fn deleting_a_time_range_takes_only_what_started_in_it() {
        let mut c = heard();
        let which = Which::Between {
            from: 1_764_900_100,
            to: 1_764_900_101,
        };
        assert_eq!(forget(&mut c, &which).unwrap().entries, 1);
        assert_eq!(keys(&c), ["lastfm-1", "own-1"]);
        assert_eq!(counts_by_track(&c).unwrap().get(&1), Some(&2));
    }

    #[test]
    fn one_entry_takes_its_play_with_it() {
        let mut c = heard();
        let gone = forget(&mut c, &Which::Keys(vec!["own-1".into()])).unwrap();
        assert_eq!(gone.entries, 1);
        assert_eq!(counts_by_track(&c).unwrap().get(&1), Some(&1));
        // Undo after a newer start took the row's number.
        let gone2 = forget(&mut c, &Which::Keys(vec!["own-2".into()])).unwrap();
        start(&c, &Listen::new(3, song(None), 1_764_900_200)).unwrap();
        restore(&mut c, &gone2).unwrap();
        restore(&mut c, &gone).unwrap();
        assert_eq!(keys(&c).len(), 4);
        assert_eq!(counts_by_track(&c).unwrap().get(&1), Some(&2));
    }

    /// An earlier test version could take an entry off History and leave its
    /// play counting, or only hide an imported one. Both are listed again.
    #[test]
    fn a_play_left_behind_is_listed_and_can_be_deleted() {
        let mut c = heard();
        c.execute_batch(
            "DELETE FROM playback_history;
             INSERT INTO playback_forgotten (source, at, artist, title, removed)
             SELECT source, CAST(strftime('%s', played_at) AS INTEGER), artist, title, 0
               FROM playback_imported_plays;",
        )
        .unwrap();
        assert_eq!(keys(&c), ["lastfm-1", "play-1"]);
        let which = Which::Keys(keys(&c));
        assert_eq!(forget(&mut c, &which).unwrap().entries, 2);
        assert!(keys(&c).is_empty());
        assert!(counts_by_track(&c).unwrap().is_empty());
    }

    #[test]
    fn a_song_deleted_while_it_plays_is_not_logged() {
        let mut c = db();
        let l = Listen::new(1, song(Some(100.0)), 1_764_900_000);
        start(&c, &l).unwrap();
        assert!(!deleted_while_playing(&c, &l, Kind::Play).unwrap());
        let gone = forget(&mut c, &Which::All).unwrap();
        assert!(deleted_while_playing(&c, &l, Kind::Play).unwrap());
        restore(&mut c, &gone).unwrap();
        assert!(!deleted_while_playing(&c, &l, Kind::Play).unwrap());
    }

    #[test]
    fn imported_plays_and_musicbee_totals_never_count_twice() {
        let mut c = db();
        import_counts(
            &mut c,
            "musicbee",
            &[ImportedCount {
                track_id: 1,
                plays: 5,
                skips: 0,
                last_played: None,
            }],
        )
        .unwrap();
        let plays: Vec<_> = (0..3)
            .map(|d| lf(&format!("2025-11-0{}T10:00:00Z", d + 1), Some(1), "A", "B"))
            .collect();
        let r = import_plays(&mut c, "lastfm", &plays, false).unwrap();
        assert_eq!(r.songs_with_other_totals, 1);
        // MusicBee says 5, Last.fm 3 of the same listening: 5, not 8.
        assert_eq!(counts_by_track(&c).unwrap().get(&1), Some(&5));
        let more: Vec<_> = (3..9)
            .map(|d| lf(&format!("2025-11-0{}T10:00:00Z", d + 1), Some(1), "A", "B"))
            .collect();
        import_plays(&mut c, "lastfm", &more, false).unwrap();
        assert_eq!(counts_by_track(&c).unwrap().get(&1), Some(&9));
    }

    #[test]
    fn the_same_listening_from_two_services_counts_once() {
        let mut c = db();
        let a = vec![lf("2025-11-01T10:00:00Z", Some(1), "A", "B")];
        import_plays(&mut c, "lastfm", &a, false).unwrap();
        // ListenBrainz holds a copy of the same play, a few seconds off, plus a new one.
        let b = vec![
            lf("2025-11-01T10:00:03Z", Some(1), "A", "B"),
            lf("2025-11-02T10:00:00Z", Some(1), "A", "B"),
        ];
        let r = import_plays(&mut c, "listenbrainz", &b, false).unwrap();
        assert_eq!((r.added, r.already_imported), (1, 1));
        assert_eq!(counts_by_track(&c).unwrap().get(&1), Some(&2));
    }
}
