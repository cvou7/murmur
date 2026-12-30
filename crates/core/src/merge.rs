//! Merging two library songs that are the same song into one.
//!
//! The kept song keeps its own details and file. Everything the other copy
//! gathered moves to it: plays and history, playlist places, download jobs,
//! its rating when the kept song has none, "Don't scrobble", and its links,
//! so the song is recognised from every place it was found. Then the other
//! copy's row leaves the library. The other copy's file stays on disk and
//! scans skip it, as with "Remove from library"; only when the user asked for
//! it does it go to the Recycle Bin ([`merge_and_recycle`]).
//!
//! Like `trash`, the tables are found by asking SQLite, so a module added
//! later is covered, and so are the tables of a module that's off. A table
//! with one row per song (its primary key is the song) holds facts about
//! that one copy (its file, its release, its checked credits): those aren't
//! moved, except ratings and another player's play totals.
//!
//! Every change is written down, so a merge can be undone for a week. A value
//! the user changed since stays as they left it.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::db::{Database, Migration};
use crate::tracks::{self, Track};
use crate::trash::{self, RestoreError};
use crate::{files, privacy, source_url};

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "songs merged into another",
    sql: "
    CREATE TABLE merged_tracks (
        id        INTEGER PRIMARY KEY,
        -- Merges done together are undone together.
        batch     INTEGER NOT NULL,
        merged_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        kept_id   INTEGER NOT NULL,
        lost_id   INTEGER NOT NULL,
        -- The other copy's snapshot in removed_tracks.
        removed   INTEGER NOT NULL,
        -- What moved to the kept song, as JSON.
        changes   TEXT NOT NULL
    );
    CREATE INDEX merged_tracks_lost ON merged_tracks (lost_id);
    CREATE INDEX merged_tracks_batch ON merged_tracks (batch);
    -- Streaming songs whose link was swapped for a better one (a music
    -- video for the song itself), with what to put back.
    CREATE TABLE swapped_links (
        id         INTEGER PRIMARY KEY,
        batch      INTEGER NOT NULL,
        swapped_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        track_id   INTEGER NOT NULL,
        changes    TEXT NOT NULL
    );
    CREATE INDEX swapped_links_batch ON swapped_links (batch);
",
}];

#[derive(Debug, PartialEq, Eq)]
pub enum MergeError {
    /// One of the songs isn't in the library (any more).
    NotFound(i64),
    /// A song can't be merged with itself, or merged away twice.
    Invalid(String),
    Db(String),
}

impl From<rusqlite::Error> for MergeError {
    fn from(e: rusqlite::Error) -> Self {
        MergeError::Db(e.to_string())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum UndoError {
    /// Already undone, or more than a week ago.
    Gone,
    /// The other copy was added to the library again since.
    InLibrary,
    /// The kept song was itself merged into another one: that goes first.
    MergedAgain,
    Db(String),
}

impl From<rusqlite::Error> for UndoError {
    fn from(e: rusqlite::Error) -> Self {
        UndoError::Db(e.to_string())
    }
}

/// A row that now belongs to the kept song.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Moved {
    table: String,
    col: String,
    rowid: i64,
    /// It belonged to no song before: a play known only by the copy's link.
    #[serde(default)]
    by_link: bool,
}

type Rating = (Option<i64>, i64, Option<String>);
type Totals = (String, i64, i64, Option<String>);

/// Something of the kept song's that changed, before and after.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Changed<T> {
    before: Option<T>,
    after: Option<T>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Changes {
    moved: Vec<Moved>,
    /// Row in `track_links` for the copy's own link.
    link: Option<i64>,
    /// Exclusion lists the kept song joined.
    private: Vec<String>,
    rating: Option<Changed<Rating>>,
    totals: Option<Changed<Totals>>,
    /// The highlights the kept song took over, as saved.
    #[serde(default)]
    parts: Option<String>,
    added_at: Option<Changed<String>>,
    source_url: Option<Changed<String>>,
}

pub(crate) fn has_table(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |r| r.get(0),
    )
}

/// Whether the table has one row per song: `col` alone is its primary key.
pub(crate) fn one_per_song(conn: &Connection, table: &str, col: &str) -> rusqlite::Result<bool> {
    let mut st = conn.prepare(&format!("PRAGMA table_info({})", trash::quote(table)))?;
    let keys: Vec<String> = st
        .query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, i64>(5)?)))?
        .filter_map(|r| match r {
            Ok((name, pk)) => (pk > 0).then_some(Ok(name)),
            Err(e) => Some(Err(e)),
        })
        .collect::<rusqlite::Result<_>>()?;
    Ok(keys.len() == 1 && keys[0].eq_ignore_ascii_case(col))
}

/// Moves rows from one song to the other. A row the kept song has already
/// (its place in the same playlist) stays behind and leaves with the copy.
fn move_rows(
    conn: &Connection,
    table: &str,
    col: &str,
    from: i64,
    to: i64,
    out: &mut Vec<Moved>,
) -> rusqlite::Result<()> {
    let (t, c) = (trash::quote(table), trash::quote(col));
    let rows: Vec<i64> = conn
        .prepare(&format!("SELECT rowid FROM {t} WHERE {c} = ?1"))?
        .query_map([from], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut st = conn.prepare(&format!(
        "UPDATE OR IGNORE {t} SET {c} = ?1 WHERE rowid = ?2"
    ))?;
    for rowid in rows {
        if st.execute(params![to, rowid])? > 0 {
            out.push(Moved {
                table: table.into(),
                col: col.into(),
                rowid,
                by_link: false,
            });
        }
    }
    Ok(())
}

/// Plays of a stream from before its song was in the library are kept by
/// link only, and count for the song that has the link. Ties the ones with
/// this link to `id`, for when the link stops being a song's own.
fn claim_plays(
    conn: &Connection,
    url: &str,
    id: i64,
    out: &mut Vec<Moved>,
) -> rusqlite::Result<()> {
    for table in ["playback_plays", "playback_history"] {
        if !has_table(conn, table)? {
            continue;
        }
        let rows: Vec<i64> = conn
            .prepare(&format!(
                "SELECT rowid FROM {table} WHERE track_id IS NULL AND url = ?1"
            ))?
            .query_map([url], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for rowid in rows {
            conn.execute(
                &format!("UPDATE {table} SET track_id = ?1 WHERE rowid = ?2"),
                params![id, rowid],
            )?;
            out.push(Moved {
                table: table.into(),
                col: "track_id".into(),
                rowid,
                by_link: true,
            });
        }
    }
    Ok(())
}

fn rating(conn: &Connection, id: i64) -> rusqlite::Result<Option<Rating>> {
    conn.query_row(
        "SELECT rating, counts, rated_at FROM ratings WHERE track_id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()
}

fn set_rating(conn: &Connection, id: i64, r: Option<&Rating>) -> rusqlite::Result<()> {
    match r {
        None => conn.execute("DELETE FROM ratings WHERE track_id = ?1", [id]),
        Some((rating, counts, at)) => conn.execute(
            "INSERT INTO ratings (track_id, rating, counts, rated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (track_id) DO UPDATE SET rating = ?2, counts = ?3, rated_at = ?4",
            params![id, rating, counts, at],
        ),
    }
    .map(|_| ())
}

/// Whether the two copies run to the same length, so a time in one is the
/// same moment in the other (a music video's intro would shift it).
fn same_length(a: &Track, b: &Track) -> bool {
    matches!((a.duration, b.duration), (Some(a), Some(b)) if (a - b).abs() <= 2.0)
}

fn parts(conn: &Connection, id: i64) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT parts FROM highlights WHERE track_id = ?1",
        [id],
        |r| r.get(0),
    )
    .optional()
}

fn totals(conn: &Connection, id: i64) -> rusqlite::Result<Option<Totals>> {
    conn.query_row(
        "SELECT source, plays, skips, last_played FROM playback_imported_counts WHERE track_id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )
    .optional()
}

fn set_totals(conn: &Connection, id: i64, t: Option<&Totals>) -> rusqlite::Result<()> {
    match t {
        None => conn.execute(
            "DELETE FROM playback_imported_counts WHERE track_id = ?1",
            [id],
        ),
        Some((source, plays, skips, last)) => conn.execute(
            "INSERT INTO playback_imported_counts (track_id, source, plays, skips, last_played)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (track_id) DO UPDATE SET source = ?2, plays = ?3, skips = ?4, last_played = ?5",
            params![id, source, plays, skips, last],
        ),
    }
    .map(|_| ())
}

/// Remembers the copy's own link as another link to the kept song, unless
/// it's the kept song's own. Returns the row it added.
fn keep_link(conn: &Connection, keep: &Track, copy: &Track) -> rusqlite::Result<Option<i64>> {
    let Some(clean) = copy
        .source_url
        .as_deref()
        .and_then(|u| source_url::clean(u).ok())
    else {
        return Ok(None);
    };
    let source = clean.site.source();
    // A local file that carries a link has an ID only in the link itself.
    let id = clean
        .source_id
        .or_else(|| copy.source_id.clone().filter(|_| copy.source == source));
    let own = keep.source_url.as_deref() == Some(clean.url.as_str())
        || (id.is_some() && keep.source == source && keep.source_id == id);
    if own {
        return Ok(None);
    }
    let n = conn.execute(
        "INSERT OR IGNORE INTO track_links (track_id, source, source_id, source_url)
         VALUES (?1, ?2, ?3, ?4)",
        params![keep.id, source, id, clean.url],
    )?;
    Ok((n > 0).then(|| conn.last_insert_rowid()))
}

fn merge_one(tx: &Connection, batch: i64, keep: i64, lose: i64) -> Result<i64, MergeError> {
    if keep == lose {
        return Err(MergeError::Invalid(
            "a song can't be merged with itself".into(),
        ));
    }
    let kept = tracks::get(tx, keep)?.ok_or(MergeError::NotFound(keep))?;
    let copy = tracks::get(tx, lose)?.ok_or(MergeError::NotFound(lose))?;
    // Asked before anything moves: a rule on the copy's folder or playlist counts.
    let private_before: Vec<privacy::Scope> = privacy::Scope::ALL
        .into_iter()
        .filter(|s| privacy::is_excluded_in(tx, *s, Some(lose)))
        .collect();
    let removed = trash::take(tx, lose)?.ok_or(MergeError::NotFound(lose))?;
    let mut ch = Changes::default();

    for (table, col, _) in trash::pointing_at_tracks(tx)? {
        if !one_per_song(tx, &table, &col)? {
            move_rows(tx, &table, &col, lose, keep, &mut ch.moved)?;
        }
    }
    // Which artist pages the site credited on the copy: no foreign key.
    if has_table(tx, "artist_site_credits")? {
        move_rows(
            tx,
            "artist_site_credits",
            "track_id",
            lose,
            keep,
            &mut ch.moved,
        )?;
    }
    if let Some(url) = copy.source_url.as_deref() {
        claim_plays(tx, url, keep, &mut ch.moved)?;
    }
    ch.link = keep_link(tx, &kept, &copy)?;

    if has_table(tx, "ratings")? {
        let before = rating(tx, keep)?;
        if let Some((Some(r), counts, at)) = rating(tx, lose)? {
            if before.as_ref().is_none_or(|b| b.0.is_none()) {
                let after = (Some(r), before.as_ref().map_or(counts, |b| b.1), at);
                set_rating(tx, keep, Some(&after))?;
                ch.rating = Some(Changed {
                    before,
                    after: Some(after),
                });
            }
        }
    }
    if has_table(tx, "highlights")? && same_length(&kept, &copy) && parts(tx, keep)?.is_none() {
        if let Some(p) = parts(tx, lose)? {
            tx.execute(
                "INSERT INTO highlights (track_id, parts) VALUES (?1, ?2)",
                params![keep, p],
            )?;
            ch.parts = Some(p);
        }
    }
    if has_table(tx, "playback_imported_counts")? {
        if let Some((source, plays, skips, last)) = totals(tx, lose)? {
            let before = totals(tx, keep)?;
            let after = match &before {
                Some(b) => (b.0.clone(), b.1 + plays, b.2 + skips, b.3.clone().max(last)),
                None => (source, plays, skips, last),
            };
            set_totals(tx, keep, Some(&after))?;
            ch.totals = Some(Changed {
                before,
                after: Some(after),
            });
        }
    }
    // Kept out of scrobbles (or off Discord) as one copy: so is the song.
    for scope in private_before {
        if !privacy::is_excluded_in(tx, scope, Some(keep)) {
            tx.execute(
                "INSERT OR IGNORE INTO privacy_exclusions (scope, kind, ref) VALUES (?1, 'song', ?2)",
                params![scope.name(), keep.to_string()],
            )?;
            ch.private.push(scope.name().to_string());
        }
    }
    // The song has been in the library since the first copy was.
    if copy.added_at < kept.added_at {
        tx.execute(
            "UPDATE tracks SET added_at = ?2 WHERE id = ?1",
            params![keep, copy.added_at],
        )?;
        ch.added_at = Some(Changed {
            before: Some(kept.added_at.clone()),
            after: Some(copy.added_at.clone()),
        });
    }
    // A song known only by its file can stream from the copy's link if the
    // file ever goes missing.
    if kept.source_url.is_none() && copy.source_url.is_some() {
        tx.execute(
            "UPDATE tracks SET source_url = ?2 WHERE id = ?1",
            params![keep, copy.source_url],
        )?;
        ch.source_url = Some(Changed {
            before: None,
            after: copy.source_url.clone(),
        });
    }
    if let Some(path) = copy.file_path.as_deref() {
        // Unless another song plays that very file: then it's still wanted.
        let shared: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM tracks WHERE id <> ?1 AND file_path IS NOT NULL
               AND lower(replace(file_path, '/', '\\')) = ?2)",
            params![lose, files::path_key(path)],
            |r| r.get(0),
        )?;
        if !shared {
            files::leave_out(tx, path, files::LeftOut::Merged(keep))?;
        }
    }
    tx.execute("DELETE FROM tracks WHERE id = ?1", [lose])?;
    let changes = serde_json::to_string(&ch).map_err(|e| MergeError::Db(e.to_string()))?;
    tx.execute(
        "INSERT INTO merged_tracks (batch, kept_id, lost_id, removed, changes)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![batch, keep, lose, removed, changes],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Merges each `(keep, copy)` pair, all or none. Returns the token that
/// [`undo`] takes to put every one of them back.
pub fn merge(conn: &Connection, pairs: &[(i64, i64)]) -> Result<i64, MergeError> {
    if pairs.is_empty() {
        return Err(MergeError::Invalid("nothing to merge".into()));
    }
    let tx = conn.unchecked_transaction()?;
    let batch: i64 = tx.query_row(
        "SELECT COALESCE(MAX(batch), 0) + 1 FROM merged_tracks",
        [],
        |r| r.get(0),
    )?;
    for &(keep, lose) in pairs {
        merge_one(&tx, batch, keep, lose)?;
    }
    tx.commit()?;
    Ok(batch)
}

fn undo_one(
    tx: &Connection,
    kept: i64,
    lost: i64,
    removed: i64,
    ch: &Changes,
) -> Result<(), UndoError> {
    let still_here = tracks::get(tx, kept)?.is_some();
    if !still_here && successor(tx, kept)?.is_some() {
        return Err(UndoError::MergedAgain);
    }
    trash::put_back(tx, removed).map_err(|e| match e {
        RestoreError::Gone => UndoError::Gone,
        RestoreError::InLibrary => UndoError::InLibrary,
        RestoreError::Db(e) => UndoError::Db(e),
    })?;
    for m in &ch.moved {
        let (t, c) = (trash::quote(&m.table), trash::quote(&m.col));
        if !has_table(tx, &m.table)? {
            continue;
        }
        let back = (!m.by_link).then_some(lost);
        tx.execute(
            &format!("UPDATE OR IGNORE {t} SET {c} = ?1 WHERE rowid = ?2 AND {c} = ?3"),
            params![back, m.rowid, kept],
        )?;
    }
    if let Some(l) = ch.link {
        tx.execute(
            "DELETE FROM track_links WHERE id = ?1 AND track_id = ?2",
            params![l, kept],
        )?;
    }
    for scope in &ch.private {
        tx.execute(
            "DELETE FROM privacy_exclusions WHERE scope = ?1 AND kind = 'song' AND ref = ?2",
            params![scope, kept.to_string()],
        )?;
    }
    if !still_here {
        return Ok(());
    }
    if let Some(r) = &ch.rating {
        if has_table(tx, "ratings")? && rating(tx, kept)? == r.after {
            set_rating(tx, kept, r.before.as_ref())?;
        }
    }
    if let Some(p) = &ch.parts {
        if has_table(tx, "highlights")? {
            tx.execute(
                "DELETE FROM highlights WHERE track_id = ?1 AND parts = ?2",
                params![kept, p],
            )?;
        }
    }
    if let Some(t) = &ch.totals {
        if has_table(tx, "playback_imported_counts")? && totals(tx, kept)? == t.after {
            set_totals(tx, kept, t.before.as_ref())?;
        }
    }
    for (col, c) in [("added_at", &ch.added_at), ("source_url", &ch.source_url)] {
        if let Some(c) = c {
            tx.execute(
                &format!("UPDATE tracks SET {col} = ?2 WHERE id = ?1 AND {col} IS ?3"),
                params![kept, c.before, c.after],
            )?;
        }
    }
    Ok(())
}

/// Takes back a [`merge`]: the other copies are songs of their own again,
/// with what was theirs. All or none. Returns their IDs.
pub fn undo(conn: &Connection, batch: i64) -> Result<Vec<i64>, UndoError> {
    let tx = conn.unchecked_transaction()?;
    let rows: Vec<(i64, i64, i64, String)> = tx
        .prepare(
            "SELECT kept_id, lost_id, removed, changes FROM merged_tracks
              WHERE batch = ?1 ORDER BY id DESC",
        )?
        .query_map([batch], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    if rows.is_empty() {
        return Err(UndoError::Gone);
    }
    // Latest first, so a song that kept one copy and was then merged away
    // itself is back before its own copy is.
    for (kept, lost, removed, changes) in &rows {
        let ch: Changes =
            serde_json::from_str(changes).map_err(|e| UndoError::Db(e.to_string()))?;
        undo_one(&tx, *kept, *lost, *removed, &ch)?;
        tx.execute(
            "DELETE FROM merged_tracks WHERE batch = ?1 AND lost_id = ?2",
            params![batch, lost],
        )?;
    }
    tx.commit()?;
    Ok(rows.into_iter().map(|r| r.1).collect())
}

/// What [`merge_and_recycle`] did.
#[derive(Debug, Default, PartialEq)]
pub struct Recycled {
    /// Takes the merge back, see [`undo_with_files`].
    pub undo: i64,
    /// Files that went to the Recycle Bin.
    pub recycled: usize,
    /// Files that stayed on disk, and why.
    pub stayed: Vec<(String, String)>,
}

/// [`merge`], and then the other copies' files go to the Recycle Bin. A file
/// that can't go stays where it is, left out of the library as after a plain
/// merge; so does one that's still wanted: another song plays it, or the kept
/// song has no file of its own, which would leave the user with none.
pub fn merge_and_recycle(
    db: &Database,
    pairs: &[(i64, i64)],
    bin: &dyn files::Bin,
) -> Result<Recycled, MergeError> {
    let undo = merge(&db.conn(), pairs)?;
    let mut out = Recycled {
        undo,
        ..Default::default()
    };
    let rows: Vec<(i64, i64)> = db
        .conn()
        .prepare("SELECT kept_id, removed FROM merged_tracks WHERE batch = ?1 ORDER BY id")?
        .query_map([undo], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // The merge is done and stands, whatever happens to a file from here on.
    // The database is let go between files: the bin can take a moment.
    for (kept, removed) in rows {
        let conn = db.conn();
        let Ok(Some(path)) = trash::file_of(&conn, removed) else {
            continue;
        };
        if tracks::is_missing(Some(&path)) {
            continue;
        }
        match recycle_copy(&conn, kept, removed, &path, bin) {
            Ok(()) => out.recycled += 1,
            Err(why) => out.stayed.push((path, why)),
        }
    }
    Ok(out)
}

fn recycle_copy(
    conn: &Connection,
    kept: i64,
    removed: i64,
    path: &str,
    bin: &dyn files::Bin,
) -> Result<(), String> {
    let db = |e: rusqlite::Error| e.to_string();
    let song = resolve(conn, kept).map_err(db)?;
    if !song.is_some_and(|t| t.file_path.is_some() && !t.file_missing) {
        return Err("The song you kept has no file of its own".into());
    }
    if files::in_library(conn, Path::new(path)).map_err(db)? {
        return Err("Another song in your library plays it".into());
    }
    // Noted first, so Undo knows even if Murmur stops right after.
    trash::note_recycled(conn, removed).map_err(db)?;
    files::recycle(bin, Path::new(path)).map_err(|e| {
        if let Err(e) = trash::not_recycled(conn, removed) {
            tracing::warn!("couldn't note that {path} stayed: {e}");
        }
        e.to_string()
    })
}

/// What [`undo_with_files`] did.
#[derive(Debug, PartialEq)]
pub struct Undone {
    pub restored: Vec<i64>,
    /// Files that went to the Recycle Bin and couldn't be brought back.
    pub files_missing: Vec<String>,
}

/// [`undo`], and the files that went to the Recycle Bin come back too.
pub fn undo_with_files(
    db: &Database,
    batch: i64,
    bin: &dyn files::Bin,
) -> Result<Undone, UndoError> {
    let (restored, binned) = {
        let conn = db.conn();
        let tokens: Vec<i64> = conn
            .prepare("SELECT removed FROM merged_tracks WHERE batch = ?1")?
            .query_map([batch], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let binned: Vec<String> = tokens
            .into_iter()
            .filter_map(|t| trash::recycled_file(&conn, t))
            .collect();
        (undo(&conn, batch)?, binned)
    };
    let files_missing = binned
        .into_iter()
        .filter(|path| match bin.put_back(Path::new(path)) {
            Ok(back) => !back,
            Err(e) => {
                tracing::warn!("couldn't take {path} out of the Recycle Bin: {e}");
                true
            }
        })
        .collect();
    Ok(Undone {
        restored,
        files_missing,
    })
}

/// The files of copies merged in the last week (while a merge can be undone),
/// as `path_key`, with the song each went into.
pub fn merged_files(conn: &Connection) -> rusqlite::Result<Vec<(String, i64)>> {
    let mut st = conn.prepare(
        "SELECT json_extract(r.snapshot, '$.path'), m.kept_id
           FROM merged_tracks m JOIN removed_tracks r ON r.id = m.removed
          WHERE json_extract(r.snapshot, '$.path') IS NOT NULL",
    )?;
    let rows = st.query_map([], |r| {
        Ok((files::path_key(&r.get::<_, String>(0)?), r.get(1)?))
    })?;
    rows.collect()
}

/// The song a merged copy went into, following later merges. `None` when
/// `id` was never merged away.
pub fn successor(conn: &Connection, id: i64) -> rusqlite::Result<Option<i64>> {
    let mut st =
        conn.prepare("SELECT kept_id FROM merged_tracks WHERE lost_id = ?1 ORDER BY id DESC")?;
    let mut at = None;
    let mut cur = id;
    // Each step goes to a later merge; the limit only guards a broken table.
    for _ in 0..100 {
        match st.query_row([cur], |r| r.get::<_, i64>(0)).optional()? {
            Some(next) => {
                at = Some(next);
                cur = next;
            }
            None => break,
        }
    }
    Ok(at)
}

/// The song with this ID or, when it was merged away since the caller
/// learned the ID (a queue saved before the merge), the song it's in now.
pub fn resolve(conn: &Connection, id: i64) -> rusqlite::Result<Option<Track>> {
    if let Some(t) = tracks::get(conn, id)? {
        return Ok(Some(t));
    }
    match successor(conn, id)? {
        Some(next) => tracks::get(conn, next),
        None => Ok(None),
    }
}

/// The link a streaming song gets instead of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct NewLink {
    pub track_id: i64,
    pub url: String,
    /// Seconds, when the site says.
    pub duration: Option<f64>,
    /// An https picture.
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Place {
    source: String,
    source_id: Option<String>,
    source_url: Option<String>,
    duration: Option<f64>,
    cover_url: Option<String>,
}

/// What the site said about the release, as `track_releases` keeps it.
type Release = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
);

#[derive(Debug, Serialize, Deserialize)]
struct Swap {
    before: Place,
    after: Place,
    link: Option<i64>,
    plays: Vec<Moved>,
    release: Option<Release>,
    /// The kept release date, when it was the old link's.
    released: Option<String>,
}

fn place(conn: &Connection, id: i64) -> rusqlite::Result<Option<Place>> {
    conn.query_row(
        "SELECT source, source_id, source_url, duration, cover_url FROM tracks WHERE id = ?1",
        [id],
        |r| {
            Ok(Place {
                source: r.get(0)?,
                source_id: r.get(1)?,
                source_url: r.get(2)?,
                duration: r.get(3)?,
                cover_url: r.get(4)?,
            })
        },
    )
    .optional()
}

fn set_place(conn: &Connection, id: i64, p: &Place) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE tracks SET source = ?2, source_id = ?3, source_url = ?4, duration = ?5, cover_url = ?6
          WHERE id = ?1",
        params![
            id,
            p.source,
            p.source_id,
            p.source_url,
            p.duration,
            p.cover_url
        ],
    )?;
    // The release is asked for at the link the song has.
    conn.execute("DELETE FROM track_releases WHERE track_id = ?1", [id])?;
    Ok(())
}

fn swap_one(tx: &Connection, batch: i64, new: &NewLink) -> Result<(), MergeError> {
    let id = new.track_id;
    let t = tracks::get(tx, id)?.ok_or(MergeError::NotFound(id))?;
    if t.file_path.is_some() {
        return Err(MergeError::Invalid(format!(
            "“{}” has a file, so its link stays",
            t.title
        )));
    }
    let clean = source_url::clean(&new.url).map_err(|e| MergeError::Invalid(e.to_string()))?;
    let source = clean.site.source();
    if let Some(other) =
        tracks::find_song(tx, source, clean.source_id.as_deref(), Some(&clean.url))?
    {
        if other.id != id {
            return Err(MergeError::Invalid(format!(
                "“{}” is in your library already",
                other.title
            )));
        }
    }
    let before = place(tx, id)?.ok_or(MergeError::NotFound(id))?;
    let after = Place {
        source: source.into(),
        source_id: clean.source_id,
        source_url: Some(clean.url),
        duration: new
            .duration
            .filter(|d| d.is_finite() && *d > 0.0)
            .or(before.duration),
        cover_url: new
            .cover_url
            .clone()
            .filter(|c| c.starts_with("https://"))
            .or_else(|| before.cover_url.clone()),
    };
    let release = tx
        .query_row(
            "SELECT site, release_id, title, kind, checked_at FROM track_releases WHERE track_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    // The old link's date (a video's own) isn't the song's, unless the
    // user chose it.
    let released = match tracks::chosen(tx, id)?.date_taken {
        true => None,
        false => tracks::kept_released(tx, id)?,
    };
    let mut plays = Vec::new();
    if let Some(url) = before.source_url.as_deref() {
        claim_plays(tx, url, id, &mut plays)?;
    }
    set_place(tx, id, &after)?;
    if released.is_some() {
        tracks::restore_released(tx, id, None)?;
    }
    let now = tracks::get(tx, id)?.ok_or(MergeError::NotFound(id))?;
    let link = keep_link(tx, &now, &t)?;
    let changes = serde_json::to_string(&Swap {
        before,
        after,
        link,
        plays,
        release,
        released,
    })
    .map_err(|e| MergeError::Db(e.to_string()))?;
    tx.execute(
        "INSERT INTO swapped_links (batch, track_id, changes) VALUES (?1, ?2, ?3)",
        params![batch, id, changes],
    )?;
    Ok(())
}

/// Gives streaming songs another link, all or none. The song stays the same
/// row, so its plays, rating and playlist places stay, and its old link
/// still finds it. Returns the token for [`undo_swap`].
pub fn swap_links(conn: &Connection, new: &[NewLink]) -> Result<i64, MergeError> {
    if new.is_empty() {
        return Err(MergeError::Invalid("nothing to swap".into()));
    }
    let tx = conn.unchecked_transaction()?;
    let batch: i64 = tx.query_row(
        "SELECT COALESCE(MAX(batch), 0) + 1 FROM swapped_links",
        [],
        |r| r.get(0),
    )?;
    for n in new {
        swap_one(&tx, batch, n)?;
    }
    tx.commit()?;
    Ok(batch)
}

/// Puts the old links back. A song removed, downloaded or given yet another
/// link since is left alone. Returns the songs put back.
pub fn undo_swap(conn: &Connection, batch: i64) -> Result<Vec<i64>, UndoError> {
    let tx = conn.unchecked_transaction()?;
    let rows: Vec<(i64, String)> = tx
        .prepare("SELECT track_id, changes FROM swapped_links WHERE batch = ?1 ORDER BY id DESC")?
        .query_map([batch], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if rows.is_empty() {
        return Err(UndoError::Gone);
    }
    let mut back = Vec::new();
    for (id, changes) in rows {
        let s: Swap = serde_json::from_str(&changes).map_err(|e| UndoError::Db(e.to_string()))?;
        let Some(t) = tracks::get(&tx, id)? else {
            continue;
        };
        if t.file_path.is_some() || t.source_url != s.after.source_url {
            continue;
        }
        if let Some(l) = s.link {
            tx.execute(
                "DELETE FROM track_links WHERE id = ?1 AND track_id = ?2",
                params![l, id],
            )?;
        }
        set_place(&tx, id, &s.before)?;
        if let Some(r) = s.release {
            tx.execute(
                "INSERT INTO track_releases (track_id, site, release_id, title, kind, checked_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, r.0, r.1, r.2, r.3, r.4],
            )?;
        }
        if s.released.is_some() {
            tracks::restore_released(&tx, id, s.released.as_deref())?;
        }
        for m in &s.plays {
            tx.execute(
                &format!(
                    "UPDATE {} SET track_id = NULL WHERE rowid = ?1 AND track_id = ?2",
                    trash::quote(&m.table)
                ),
                params![m.rowid, id],
            )?;
        }
        back.push(id);
    }
    tx.execute("DELETE FROM swapped_links WHERE batch = ?1", [batch])?;
    tx.commit()?;
    Ok(back)
}
