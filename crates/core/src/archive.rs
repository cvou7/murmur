//! What removed songs leave behind, kept where nothing reads it.
//!
//! When a song leaves the library its plays, history, rating, playlist places
//! and the rest go into its snapshot ([`crate::trash`]) in the same
//! transaction that takes the song out, so stats, History, Wrapped, artist
//! numbers and auto playlists no longer see them. For a week the snapshot
//! stays in the database, for Undo. After that it moves to
//! `removed-songs.db`, a file of its own beside the database, for good.
//!
//! The archive is looked at only when a song is added to the library
//! ([`bring_back`]: the same link, the same file, or a file with the same
//! names and length gets its data back), when a listening history is imported
//! (so archived plays aren't brought in a second time), and when a backup is
//! made (it carries the archive along).
//!
//! Nothing is lost halfway: a snapshot is written to the file before it
//! leaves the database, and each has an ID of its own, so one that is in both
//! after a crash is still one. No song is ever deleted from the file; what
//! was brought back is noted in the database, together with the data itself.
//! Only listening the user deletes from History is cut out of a snapshot
//! ([`cut_listening`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde_json::{json, Map, Value as Json};

use crate::db::Migration;
use crate::files::path_key;
use crate::merge::{has_table, one_per_song};
use crate::tracks::Track;
use crate::trash::{self, from_json, insert, quote, KEEP_DAYS};
use crate::{privacy, settings};

/// Numbered on its own, apart from `core.trash`, so it can't be skipped by a
/// change merged in another order. Runs after `core.merge`, whose table it reads.
pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "removed songs' data kept for good",
    sql: "
    -- 1 for a song the user removed: its data is kept for good. 0 for a copy
    -- merged into another song or an add taken back: only there for Undo.
    ALTER TABLE removed_tracks ADD COLUMN archive INTEGER NOT NULL DEFAULT 0;
    -- The same in the database, the archive file and backups.
    ALTER TABLE removed_tracks ADD COLUMN uid TEXT;
    -- What the song is recognised by when it's added again.
    ALTER TABLE removed_tracks ADD COLUMN source TEXT;
    ALTER TABLE removed_tracks ADD COLUMN source_id TEXT;
    ALTER TABLE removed_tracks ADD COLUMN url TEXT;
    ALTER TABLE removed_tracks ADD COLUMN path_key TEXT;
    ALTER TABLE removed_tracks ADD COLUMN names TEXT;
    UPDATE removed_tracks SET archive = 1, uid = lower(hex(randomblob(16)))
     WHERE NOT EXISTS (SELECT 1 FROM merged_tracks m
                        WHERE m.removed = removed_tracks.id AND m.lost_id = removed_tracks.track_id);
    CREATE UNIQUE INDEX removed_tracks_uid ON removed_tracks (uid);
    CREATE INDEX removed_tracks_source ON removed_tracks (source, source_id);
    CREATE INDEX removed_tracks_url ON removed_tracks (url);
    CREATE INDEX removed_tracks_path ON removed_tracks (path_key);
    CREATE INDEX removed_tracks_names ON removed_tracks (names);
    -- Archived songs that are in the library again with their data.
    CREATE TABLE removed_brought_back (uid TEXT PRIMARY KEY);
",
}];

/// The archive, beside the database.
pub const FILE: &str = "removed-songs.db";

const FILE_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS removed_songs (
        uid        TEXT PRIMARY KEY,
        removed_at TEXT NOT NULL,
        track_id   INTEGER NOT NULL,
        source     TEXT,
        source_id  TEXT,
        url        TEXT,
        path_key   TEXT,
        names      TEXT,
        snapshot   TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS removed_songs_source ON removed_songs (source, source_id);
    CREATE INDEX IF NOT EXISTS removed_songs_url ON removed_songs (url);
    CREATE INDEX IF NOT EXISTS removed_songs_path ON removed_songs (path_key);
    CREATE INDEX IF NOT EXISTS removed_songs_names ON removed_songs (names);
";

const COLUMNS: &str =
    "uid, removed_at, track_id, source, source_id, url, path_key, names, snapshot";

/// The tables that say what was listened to, and the column with the time.
/// Their rows outlive the song by themselves (they lose only their link to
/// it), so removing a song takes them out by name.
const LISTENING: [(&str, &str); 3] = [
    ("playback_plays", "played_at"),
    ("playback_history", "started_at"),
    ("playback_imported_plays", "played_at"),
];

/// Set once the plays of songs removed before the archive existed are in it.
const LEFTOVERS_DONE: &str = "core.archive.leftovers_done";

/// Lengths this close (seconds) are the same song's, as in the app's other
/// exact matches.
const SAME_LENGTH: f64 = 3.0;
/// With no artist to go by, the length has to be the same.
const SAME_LENGTH_NO_ARTIST: f64 = 0.5;

pub(crate) fn time_column(table: &str) -> Option<&'static str> {
    LISTENING.iter().find(|(t, _)| *t == table).map(|(_, c)| *c)
}

/// Title and artist as compared.
fn names(title: &str, artist: Option<&str>) -> String {
    format!(
        "{}\u{1f}{}",
        title.trim().to_lowercase(),
        artist.unwrap_or_default().trim().to_lowercase()
    )
}

fn same_length(names: &str, a: Option<f64>, b: Option<f64>) -> bool {
    let within = if names.ends_with('\u{1f}') {
        SAME_LENGTH_NO_ARTIST
    } else {
        SAME_LENGTH
    };
    matches!((a, b), (Some(a), Some(b)) if (a - b).abs() <= within)
}

/// The archive file for this database; `None` for one in memory.
fn file_for(conn: &Connection) -> Option<PathBuf> {
    let p = conn.path().filter(|p| !p.is_empty())?;
    Some(Path::new(p).with_file_name(FILE))
}

fn open_to_read(path: &Path) -> rusqlite::Result<Option<Connection>> {
    if !path.is_file() {
        return Ok(None);
    }
    let c = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    c.busy_timeout(std::time::Duration::from_secs(5))?;
    // A file whose first write never finished holds nothing yet.
    Ok(has_table(&c, "removed_songs")?.then_some(c))
}

/// The archive file, open for reading, when there is one.
fn read_file(conn: &Connection) -> rusqlite::Result<Option<Connection>> {
    match file_for(conn) {
        Some(path) => open_to_read(&path),
        None => Ok(None),
    }
}

/// Saves a snapshot for good. Returns its undo token.
fn keep(
    conn: &Connection,
    track_id: i64,
    snapshot: &Json,
    removed_at: Option<&str>,
) -> rusqlite::Result<i64> {
    let v = &snapshot["track"]["values"];
    conn.execute(
        "INSERT INTO removed_tracks (track_id, snapshot, archive, uid, source, source_id, url, path_key, names, removed_at)
         VALUES (?1, ?2, 1, lower(hex(randomblob(16))), ?3, ?4, ?5, ?6, ?7,
                 COALESCE(?8, strftime('%Y-%m-%dT%H:%M:%SZ', 'now')))",
        params![
            track_id,
            snapshot.to_string(),
            v["source"].as_str(),
            v["source_id"].as_str(),
            v["source_url"].as_str(),
            v["file_path"].as_str().map(path_key),
            names(v["title"].as_str().unwrap_or_default(), v["artist"].as_str()),
            removed_at,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Plays known only by a link of this song (streamed before it was saved) or,
/// for ones imported from a service, only by its names. They counted for the
/// song, unless another song in the library has that link or those names.
fn loose_plays(
    conn: &Connection,
    id: i64,
    urls: &[String],
    title: &str,
    artist: Option<&str>,
) -> rusqlite::Result<Vec<(&'static str, Vec<Json>)>> {
    let mut out = Vec::new();
    for (table, _) in LISTENING {
        if !has_table(conn, table)? {
            continue;
        }
        let mut found = Vec::new();
        if table == "playback_imported_plays" {
            let artist = artist.map(str::trim).filter(|a| !a.is_empty());
            let shared = || -> rusqlite::Result<bool> {
                conn.query_row(
                    "SELECT EXISTS (SELECT 1 FROM tracks
                      WHERE lower(trim(title)) = lower(trim(?1)) AND lower(trim(artist)) = lower(?2) AND id <> ?3)",
                    params![title, artist, id],
                    |r| r.get(0),
                )
            };
            if artist.is_some() && !shared()? {
                found = trash::rows_where(
                    conn,
                    table,
                    "track_id IS NULL AND lower(trim(title)) = lower(trim(?1)) AND lower(trim(artist)) = lower(?2)",
                    &[&title, &artist],
                )?;
            }
        } else {
            for url in urls {
                found.extend(trash::rows_where(
                    conn,
                    table,
                    "track_id IS NULL AND url = ?1",
                    &[url],
                )?);
            }
        }
        if !found.is_empty() {
            out.push((table, found));
        }
    }
    Ok(out)
}

/// The song's links that no other song in the library has.
fn own_links(conn: &Connection, id: i64) -> rusqlite::Result<Vec<String>> {
    conn.prepare(
        "SELECT url FROM (
             SELECT source_url AS url FROM tracks WHERE id = ?1
             UNION SELECT source_url FROM track_links WHERE track_id = ?1)
          WHERE url IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM tracks WHERE source_url = url AND id <> ?1)
            AND NOT EXISTS (SELECT 1 FROM track_links WHERE source_url = url AND track_id <> ?1)",
    )?
    .query_map([id], |r| r.get(0))?
    .collect()
}

fn delete_rows(conn: &Connection, table: &str, rows: &[Json]) -> rusqlite::Result<()> {
    let mut st = conn.prepare(&format!("DELETE FROM {} WHERE rowid = ?1", quote(table)))?;
    for r in rows {
        st.execute([r["rowid"].as_i64()])?;
    }
    Ok(())
}

fn related(table: &str, rows: Vec<Json>) -> Json {
    json!({ "table": table, "col": "track_id", "action": "SET NULL", "rows": rows })
}

/// Puts everything there is about a song into the archive and takes its plays
/// out of the log and the history. Inside the transaction that then deletes
/// the song. Returns the undo token; `None` when there's no such song.
pub(crate) fn take_out(tx: &Connection, id: i64) -> rusqlite::Result<Option<i64>> {
    let Some(mut snapshot) = trash::snapshot(tx, id)? else {
        return Ok(None);
    };
    let song = snapshot["track"]["values"].clone();
    let loose = loose_plays(
        tx,
        id,
        &own_links(tx, id)?,
        song["title"].as_str().unwrap_or_default(),
        song["artist"].as_str(),
    )?;
    // Kept out of scrobbles or off Discord: that's by the song's ID, which a
    // later song may get.
    let private: Vec<&str> = privacy::Scope::ALL
        .into_iter()
        .map(privacy::Scope::name)
        .filter_map(|scope| {
            tx.execute(
                "DELETE FROM privacy_exclusions WHERE scope = ?1 AND kind = 'song' AND ref = ?2",
                params![scope, id.to_string()],
            )
            .map(|n| (n > 0).then_some(scope))
            .transpose()
        })
        .collect::<rusqlite::Result<_>>()?;
    snapshot["private"] = json!(private);
    if let Some(all) = snapshot["related"].as_array_mut() {
        for (table, rows) in &loose {
            all.push(related(table, rows.clone()));
        }
    }
    let token = keep(tx, id, &snapshot, None)?;
    for (table, _) in LISTENING {
        if has_table(tx, table)? {
            tx.execute(
                &format!("DELETE FROM {} WHERE track_id = ?1", quote(table)),
                [id],
            )?;
        }
    }
    for (table, rows) in &loose {
        delete_rows(tx, table, rows)?;
    }
    Ok(Some(token))
}

pub(crate) fn private_again(tx: &Connection, snapshot: &Json, id: i64) -> rusqlite::Result<()> {
    for scope in snapshot["private"].as_array().into_iter().flatten() {
        tx.execute(
            "INSERT OR IGNORE INTO privacy_exclusions (scope, kind, ref) VALUES (?1, 'song', ?2)",
            params![scope.as_str(), id.to_string()],
        )?;
    }
    Ok(())
}

/// Whether this archived song's data is in the library again.
pub(crate) fn is_back(conn: &Connection, uid: Option<&str>) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM removed_brought_back WHERE uid = ?1)",
        [uid],
        |r| r.get(0),
    )
}

/// Whether any of this song's data came out of the archive when it was added.
/// Taking that add back must put it there again.
pub(crate) fn has_archived_data(conn: &Connection, t: &Track) -> rusqlite::Result<bool> {
    for e in entries_for(conn, t)? {
        if is_back(conn, Some(&e.uid))? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn occupied(conn: &Connection, table: &str, rowid: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        &format!(
            "SELECT EXISTS (SELECT 1 FROM {} WHERE rowid = ?1)",
            quote(table)
        ),
        [rowid],
        |r| r.get(0),
    )
}

/// The table's own row number, when it has one apart from the song: free to
/// change when another row has taken it since.
fn row_number(conn: &Connection, table: &str) -> rusqlite::Result<Option<String>> {
    let mut st = conn.prepare("SELECT name, type, pk FROM pragma_table_info(?1) WHERE pk > 0")?;
    let keys: Vec<(String, String)> = st
        .query_map([table], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(match keys.as_slice() {
        [(name, kind)] if kind.eq_ignore_ascii_case("INTEGER") => Some(name.clone()),
        _ => None,
    })
}

/// Puts a row back, under a new row number if its own is taken, leaving out
/// columns the table no longer has.
fn put_row(conn: &Connection, table: &str, values: &Map<String, Json>) -> rusqlite::Result<usize> {
    let columns: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info(?1)")?
        .query_map([table], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut values = values.clone();
    values.retain(|k, _| columns.contains(k));
    if let Some(pk) = row_number(conn, table)? {
        if let Some(id) = values.get(&pk).and_then(Json::as_i64) {
            if occupied(conn, table, id)? {
                values.remove(&pk);
            }
        }
    }
    insert(conn, table, &values)
}

/// Puts a play back for the song. One that's in the log already isn't added
/// again; it only gets its song when it has none.
pub(crate) fn put_play(
    conn: &Connection,
    table: &str,
    time: &str,
    values: &Map<String, Json>,
    song: Option<i64>,
) -> rusqlite::Result<()> {
    let t = quote(table);
    let null = Json::Null;
    let col = |n: &str| from_json(values.get(n).unwrap_or(&null));
    // The service it came from for an imported play, else its link.
    let from = if table == "playback_imported_plays" {
        "source"
    } else {
        "url"
    };
    let there: Option<(i64, Option<i64>)> = conn
        .query_row(
            &format!(
                "SELECT rowid, track_id FROM {t}
                  WHERE {time} = ?1 AND title IS ?2 AND artist IS ?3 AND {from} IS ?4"
            ),
            params![col(time), col("title"), col("artist"), col(from)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match there {
        Some((rowid, None)) if song.is_some() => {
            conn.execute(
                &format!("UPDATE {t} SET track_id = ?1 WHERE rowid = ?2"),
                params![song, rowid],
            )?;
        }
        Some(_) => {}
        None => {
            let mut values = values.clone();
            values.insert("track_id".into(), json!(song));
            put_row(conn, table, &values)?;
        }
    }
    Ok(())
}

/// A snapshot as it was before [`cut_listening`] took rows out of it.
#[derive(Debug)]
pub struct Cut {
    /// The snapshot's ID in the database, or in the archive file.
    at: Result<i64, String>,
    uid: Option<String>,
    before: String,
    /// The rows taken out, with their tables.
    rows: Vec<(String, Json)>,
}

/// Takes listening rows out of every removed song's snapshot, in the database
/// and in the archive file, so what was deleted from History doesn't come back
/// with the song. `take` is asked about each row, by table and values, and
/// says whether it goes. Returns what [`uncut_listening`] needs to undo it.
pub fn cut_listening(
    conn: &Connection,
    mut take: impl FnMut(&str, &Map<String, Json>) -> rusqlite::Result<bool>,
) -> rusqlite::Result<Vec<Cut>> {
    let mut cuts = Vec::new();
    if has_table(conn, "removed_tracks")? {
        let all: Vec<(i64, Option<String>, String)> = conn
            .prepare("SELECT id, uid, snapshot FROM removed_tracks")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, uid, before) in all {
            if let Some((after, rows)) = without(&before, &mut take)? {
                conn.execute(
                    "UPDATE removed_tracks SET snapshot = ?2 WHERE id = ?1",
                    params![id, after],
                )?;
                cuts.push(Cut {
                    at: Ok(id),
                    uid,
                    before,
                    rows,
                });
            }
        }
    }
    if let Some(file) = write_file(conn)? {
        let tx = file.unchecked_transaction()?;
        let all: Vec<(String, String)> = tx
            .prepare("SELECT uid, snapshot FROM removed_songs")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (uid, before) in all {
            if let Some((after, rows)) = without(&before, &mut take)? {
                tx.execute(
                    "UPDATE removed_songs SET snapshot = ?2 WHERE uid = ?1",
                    params![uid, after],
                )?;
                cuts.push(Cut {
                    at: Err(uid.clone()),
                    uid: Some(uid),
                    before,
                    rows,
                });
            }
        }
        tx.commit()?;
    }
    Ok(cuts)
}

/// Puts back what [`cut_listening`] took.
pub fn uncut_listening(conn: &Connection, cuts: &[Cut]) -> rusqlite::Result<()> {
    let file = write_file(conn)?;
    for cut in cuts {
        let mut snapshot = cut.before.clone();
        // The song was added again meanwhile, so its snapshot has been used.
        if is_back(conn, cut.uid.as_deref())? {
            let mut was: Json = serde_json::from_str(&cut.before)
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
            let song = &was["track"]["values"];
            let id: Option<i64> = conn
                .query_row(
                    "SELECT id FROM tracks WHERE source_url = ?1 OR file_path = ?2",
                    params![song["source_url"].as_str(), song["file_path"].as_str()],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(id) = id {
                for (table, row) in &cut.rows {
                    let values = row["values"].as_object();
                    if let (Some(time), Some(values)) = (time_column(table), values) {
                        put_play(conn, table, time, values, Some(id))?;
                    }
                }
                continue;
            }
            // Gone again: keep just these rows for its next return.
            was["related"] = cut
                .rows
                .iter()
                .map(|(table, row)| related(table, vec![row.clone()]))
                .collect();
            snapshot = was.to_string();
            conn.execute(
                "DELETE FROM removed_brought_back WHERE uid = ?1",
                [&cut.uid],
            )?;
        }
        match (&cut.at, &file) {
            (Ok(id), _) => {
                conn.execute(
                    "UPDATE removed_tracks SET snapshot = ?2 WHERE id = ?1",
                    params![id, snapshot],
                )?;
            }
            (Err(uid), Some(file)) => {
                file.execute(
                    "UPDATE removed_songs SET snapshot = ?2 WHERE uid = ?1",
                    params![uid, snapshot],
                )?;
            }
            (Err(_), None) => {}
        }
    }
    Ok(())
}

/// The archive file, open for writing, when there is one.
fn write_file(conn: &Connection) -> rusqlite::Result<Option<Connection>> {
    let Some(path) = file_for(conn).filter(|p| p.is_file()) else {
        return Ok(None);
    };
    let file = Connection::open(path)?;
    file.busy_timeout(std::time::Duration::from_secs(5))?;
    file.pragma_update(None, "synchronous", "FULL")?;
    Ok(has_table(&file, "removed_songs")?.then_some(file))
}

/// A snapshot without some rows, and those rows with their tables.
type Without = (String, Vec<(String, Json)>);

/// The snapshot without the listening rows `take` picks; `None` if it keeps all.
fn without(
    snapshot: &str,
    take: &mut impl FnMut(&str, &Map<String, Json>) -> rusqlite::Result<bool>,
) -> rusqlite::Result<Option<Without>> {
    let Ok(mut snapshot) = serde_json::from_str::<Json>(snapshot) else {
        return Ok(None);
    };
    let mut cut = Vec::new();
    for rel in snapshot["related"].as_array_mut().into_iter().flatten() {
        let table = rel["table"].as_str().unwrap_or_default().to_string();
        if time_column(&table).is_none() {
            continue;
        }
        let Some(rows) = rel["rows"].as_array_mut() else {
            continue;
        };
        let mut kept = Vec::with_capacity(rows.len());
        for row in rows.drain(..) {
            match row["values"].as_object() {
                Some(values) if take(&table, values)? => cut.push((table.clone(), row)),
                _ => kept.push(row),
            }
        }
        *rows = kept;
    }
    Ok((!cut.is_empty()).then(|| (snapshot.to_string(), cut)))
}

struct Entry {
    uid: String,
    removed_at: String,
    snapshot: String,
}

/// The snapshots of this song in one place, newest first.
fn matching(conn: &Connection, table: &str, t: &Track) -> rusqlite::Result<Vec<Entry>> {
    let only = if table == "removed_tracks" {
        "archive = 1 AND"
    } else {
        ""
    };
    let ours = names(&t.title, t.artist.as_deref());
    let path = t.file_path.as_deref().map(path_key);
    // A local file has no ID on a site.
    let site_id = t.source_id.as_deref().filter(|_| t.source != "local");
    let mut st = conn.prepare(&format!(
        "SELECT uid, removed_at, snapshot,
                (source = ?1 AND source_id = ?2) OR url = ?3,
                path_key = ?4, names = ?5, path_key IS NOT NULL OR source = 'local',
                json_extract(snapshot, '$.track.values.duration')
           FROM {table}
          WHERE {only} ((source = ?1 AND source_id = ?2) OR url = ?3 OR path_key = ?4 OR names = ?5)
          ORDER BY removed_at DESC"
    ))?;
    let rows = st.query_map(params![t.source, site_id, t.source_url, path, ours], |r| {
        let yes = |i| r.get::<_, Option<bool>>(i).map(|b| b.unwrap_or(false));
        let (link, file, name, had_file) = (yes(3)?, yes(4)?, yes(5)?, yes(6)?);
        let length = same_length(&ours, r.get(7)?, t.duration);
        // A file at the same place may be another song by now, and two songs
        // can share their names: the length has to agree too.
        let same =
            link || (file && (name || length)) || (name && had_file && path.is_some() && length);
        Ok((
            same,
            Entry {
                uid: r.get(0)?,
                removed_at: r.get(1)?,
                snapshot: r.get(2)?,
            },
        ))
    })?;
    rows.filter_map(|r| match r {
        Ok((same, e)) => same.then_some(Ok(e)),
        Err(e) => Some(Err(e)),
    })
    .collect()
}

fn entries_for(conn: &Connection, t: &Track) -> rusqlite::Result<Vec<Entry>> {
    let mut out = matching(conn, "removed_tracks", t)?;
    if let Some(file) = read_file(conn)? {
        let known: Vec<String> = out.iter().map(|e| e.uid.clone()).collect();
        out.extend(
            matching(&file, "removed_songs", t)?
                .into_iter()
                .filter(|e| !known.contains(&e.uid)),
        );
    }
    out.sort_by(|a, b| b.removed_at.cmp(&a.removed_at));
    Ok(out)
}

/// Whether what a row belonged to (its playlist) was made after the song was
/// removed: then it's another one that got the same ID.
fn belongs_elsewhere(
    conn: &Connection,
    table: &str,
    values: &Map<String, Json>,
    removed_at: &str,
) -> rusqlite::Result<bool> {
    let parents: Vec<(String, String)> = conn
        .prepare("SELECT \"table\", \"from\" FROM pragma_foreign_key_list(?1)")?
        .query_map([table], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (parent, from) in parents {
        let dated: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = 'created_at')",
            [&parent],
            |r| r.get(0),
        )?;
        let Some(id) = values.get(&from).and_then(Json::as_i64) else {
            continue;
        };
        if dated
            && conn.query_row(
                &format!(
                    "SELECT EXISTS (SELECT 1 FROM {} WHERE rowid = ?1 AND created_at > ?2)",
                    quote(&parent)
                ),
                params![id, removed_at],
                |r| r.get(0),
            )?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Gives the song, under the ID it has now, what an archived snapshot holds.
fn give(conn: &Connection, id: i64, e: &Entry) -> rusqlite::Result<()> {
    let snapshot: Json = serde_json::from_str(&e.snapshot)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let links = trash::pointing_at_tracks(conn)?;
    for rel in snapshot["related"].as_array().into_iter().flatten() {
        let (Some(table), Some(col)) = (rel["table"].as_str(), rel["col"].as_str()) else {
            continue;
        };
        if !has_table(conn, table)? {
            continue;
        }
        let rows = rel["rows"].as_array().into_iter().flatten();
        let rows = rows.filter_map(|r| Some((r["rowid"].as_i64()?, r["values"].as_object()?)));
        if let Some(time) = time_column(table) {
            for (_, values) in rows {
                put_play(conn, table, time, values, Some(id))?;
            }
            continue;
        }
        if rel["action"].as_str() != Some("CASCADE") {
            // The row stayed when the song went: tie it to the song again,
            // if it's still that row.
            for (rowid, values) in rows {
                let now = trash::rows_where(conn, table, "rowid = ?1", &[&rowid])?;
                let same = now.first().is_some_and(|r| {
                    let mut was = values.clone();
                    was.insert(col.to_string(), Json::Null);
                    r["values"].as_object() == Some(&was)
                });
                if same {
                    conn.execute(
                        &format!(
                            "UPDATE OR IGNORE {} SET {} = ?1 WHERE rowid = ?2",
                            quote(table),
                            quote(col)
                        ),
                        params![id, rowid],
                    )?;
                }
            }
            continue;
        }
        // One row per song is a fact about the copy that left (its file's
        // tags, what its site said): the new one is looked at afresh. Except
        // what the user gave the song. Edits' undo is for the old file, and
        // a row about two songs names the other by an ID it may not have now.
        let theirs = matches!(table, "ratings" | "playback_imported_counts");
        let pair = links.iter().filter(|(t, ..)| t == table).count() > 1;
        if (one_per_song(conn, table, col)? && !theirs) || table == "tag_edits" || pair {
            continue;
        }
        for (_, values) in rows {
            if belongs_elsewhere(conn, table, values, &e.removed_at)? {
                continue;
            }
            let mut values = values.clone();
            values.insert(col.to_string(), json!(id));
            put_row(conn, table, &values)?;
        }
    }
    private_again(conn, &snapshot, id)?;
    conn.execute(
        "INSERT INTO removed_brought_back (uid) VALUES (?1)",
        [&e.uid],
    )?;
    Ok(())
}

/// A song was just added: if it was in the library before, it gets its plays,
/// rating, playlist places and the rest back. Returns whether it did. All or
/// nothing, inside the caller's transaction if there is one. The song is
/// added either way, and what couldn't be brought back stays archived.
pub(crate) fn bring_back(conn: &Connection, t: &Track) -> bool {
    let work = || -> rusqlite::Result<bool> {
        let mut entries = Vec::new();
        for e in entries_for(conn, t)? {
            if !is_back(conn, Some(&e.uid))? {
                entries.push(e);
            }
        }
        if entries.is_empty() {
            return Ok(false);
        }
        conn.execute_batch("SAVEPOINT bring_back")?;
        // Newest first: the last rating is the one that counts.
        let done = entries.iter().try_for_each(|e| give(conn, t.id, e));
        if done.is_err() {
            conn.execute_batch("ROLLBACK TO bring_back")?;
        }
        conn.execute_batch("RELEASE bring_back")?;
        done.map(|()| true)
    };
    match work() {
        Ok(back) => back,
        Err(e) => {
            tracing::warn!("couldn't bring back what song {} had before: {e}", t.id);
            false
        }
    }
}

/// Once, at start: takes the plays of songs removed before there was an
/// archive out of the log and the history. Then moves snapshots older than
/// the undo week to the archive file. Call when the modules have started.
pub fn settle(conn: &Connection) -> rusqlite::Result<()> {
    let done = settings::get::<bool>(conn, LEFTOVERS_DONE)?.unwrap_or(false);
    if !done && has_table(conn, "playback_plays")? && has_table(conn, "playback_history")? {
        let tx = conn.unchecked_transaction()?;
        let songs = archive_leftovers(&tx)?;
        settings::set(&tx, LEFTOVERS_DONE, &true)?;
        tx.commit()?;
        if songs > 0 {
            tracing::info!(songs, "archived the plays of songs removed earlier");
        }
    }
    let moved = move_to_file(conn)?;
    if moved > 0 {
        tracing::info!(songs = moved, "moved removed songs' data to {FILE}");
    }
    Ok(())
}

/// Songs in the library by names, with their lengths.
type ByNames = HashMap<String, Vec<(i64, Option<f64>)>>;

enum InLibrary {
    /// This song: its plays only lost their link to it.
    Yes(i64),
    /// A song with these names, not surely this one: nothing is touched.
    Maybe,
    No,
}

fn in_library(
    conn: &Connection,
    by_names: &ByNames,
    url: Option<&str>,
    names: &str,
    duration: Option<f64>,
) -> rusqlite::Result<InLibrary> {
    let linked: Option<i64> = conn
        .query_row(
            "SELECT id FROM tracks WHERE source_url = ?1
             UNION ALL SELECT track_id FROM track_links WHERE source_url = ?1 LIMIT 1",
            [url],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = linked {
        return Ok(InLibrary::Yes(id));
    }
    let Some(named) = by_names.get(names) else {
        return Ok(InLibrary::No);
    };
    let same: Vec<i64> = named
        .iter()
        .filter(|(_, d)| same_length(names, *d, duration))
        .map(|(id, _)| *id)
        .collect();
    Ok(match same.as_slice() {
        [id] => InLibrary::Yes(*id),
        _ => InLibrary::Maybe,
    })
}

/// A play with no song, from any of the three tables.
struct Loose {
    table: &'static str,
    at: String,
    row: Json,
}

impl Loose {
    fn text(&self, col: &str) -> Option<&str> {
        self.row["values"][col].as_str()
    }
    fn names(&self) -> String {
        names(self.text("title").unwrap_or_default(), self.text("artist"))
    }
    /// Only a library song's play says `local`, and only a library song's
    /// stream was logged with an album. Any other stream may never have been
    /// saved, and counts as before.
    fn was_in_library(&self) -> bool {
        self.table != "playback_imported_plays"
            && (self.text("source") == Some("local") || self.text("album").is_some())
    }
}

fn link(conn: &Connection, plays: &[Loose], id: i64) -> rusqlite::Result<()> {
    for p in plays {
        conn.execute(
            &format!(
                "UPDATE {} SET track_id = ?1 WHERE rowid = ?2",
                quote(p.table)
            ),
            params![id, p.row["rowid"].as_i64()],
        )?;
    }
    Ok(())
}

fn take_plays(conn: &Connection, plays: Vec<Loose>) -> rusqlite::Result<Vec<Json>> {
    let mut by_table: Vec<(&str, Vec<Json>)> = Vec::new();
    for p in plays {
        match by_table.iter_mut().find(|(t, _)| *t == p.table) {
            Some((_, rows)) => rows.push(p.row),
            None => by_table.push((p.table, vec![p.row])),
        }
    }
    for (table, rows) in &by_table {
        delete_rows(conn, table, rows)?;
    }
    Ok(by_table.into_iter().map(|(t, r)| related(t, r)).collect())
}

/// Returns how many songs' plays went to the archive.
fn archive_leftovers(tx: &Connection) -> rusqlite::Result<usize> {
    let mut by_names = ByNames::new();
    let mut st = tx.prepare("SELECT id, title, artist, duration FROM tracks")?;
    let all = st.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            names(
                &r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?.as_deref(),
            ),
            r.get::<_, Option<f64>>(3)?,
        ))
    })?;
    for row in all {
        let (id, names, duration) = row?;
        by_names.entry(names).or_default().push((id, duration));
    }
    let mut loose: Vec<Loose> = Vec::new();
    for (table, time) in LISTENING {
        if has_table(tx, table)? {
            for row in trash::rows_where(tx, table, "track_id IS NULL", &[])? {
                let at = row["values"][time].as_str().unwrap_or_default().to_string();
                loose.push(Loose { table, at, row });
            }
        }
    }
    let mut songs = 0;

    // Songs removed in the last week have a snapshot: their plays are the
    // ones it lists, and any other with their link.
    let snapshots: Vec<(i64, String)> = tx
        .prepare("SELECT id, snapshot FROM removed_tracks WHERE archive = 1 AND names IS NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (token, text) in snapshots {
        let Ok(mut snapshot) = serde_json::from_str::<Json>(&text) else {
            continue;
        };
        let song = snapshot["track"]["values"].clone();
        let url = song["source_url"].as_str();
        let key = names(
            song["title"].as_str().unwrap_or_default(),
            song["artist"].as_str(),
        );
        let listed: Vec<(String, i64, String)> = snapshot["related"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|rel| {
                let table = rel["table"].as_str()?;
                Some((table, time_column(table)?, rel["rows"].as_array()?))
            })
            .flat_map(|(table, time, rows)| {
                rows.iter().filter_map(move |r| {
                    let at = r["values"][time].as_str()?.to_string();
                    Some((table.to_string(), r["rowid"].as_i64()?, at))
                })
            })
            .collect();
        let is_listed = |p: &Loose| {
            listed.iter().any(|(t, rowid, at)| {
                t == p.table && Some(*rowid) == p.row["rowid"].as_i64() && *at == p.at
            })
        };
        let (ours, rest): (Vec<Loose>, Vec<Loose>) = loose.into_iter().partition(|p| {
            is_listed(p)
                || (url.is_some() && p.text("url") == url)
                || (p.table == "playback_imported_plays"
                    && song["artist"].is_string()
                    && p.names() == key)
        });
        loose = rest;
        match in_library(tx, &by_names, url, &key, song["duration"].as_f64())? {
            InLibrary::Yes(id) => link(tx, &ours, id)?,
            InLibrary::Maybe => {}
            InLibrary::No => {
                let extra: Vec<Json> = ours
                    .iter()
                    .filter(|p| !is_listed(p))
                    .map(|p| related(p.table, vec![p.row.clone()]))
                    .collect();
                take_plays(tx, ours)?;
                if let Some(all) = snapshot["related"].as_array_mut() {
                    all.extend(extra);
                }
                songs += 1;
            }
        }
        tx.execute(
            "UPDATE removed_tracks SET snapshot = ?2, source = ?3, source_id = ?4, url = ?5,
                    path_key = ?6, names = ?7 WHERE id = ?1",
            params![
                token,
                snapshot.to_string(),
                song["source"].as_str(),
                song["source_id"].as_str(),
                url,
                song["file_path"].as_str().map(path_key),
                key
            ],
        )?;
    }

    // Songs removed before that left only their plays.
    let mut wanted: Vec<(Option<String>, String)> = Vec::new();
    for p in loose.iter().filter(|p| p.was_in_library()) {
        let k = (p.text("url").map(str::to_string), p.names());
        if !wanted.iter().any(|w| match (&w.0, &k.0) {
            (Some(a), Some(b)) => a == b,
            (None, None) => w.1 == k.1,
            _ => false,
        }) {
            wanted.push(k);
        }
    }
    for (url, key) in wanted {
        let has_artist = !key.ends_with('\u{1f}');
        let (ours, rest): (Vec<Loose>, Vec<Loose>) = loose.into_iter().partition(|p| {
            if p.table == "playback_imported_plays" {
                return has_artist && p.names() == key;
            }
            match &url {
                Some(u) => p.text("url") == Some(u),
                None => p.text("url").is_none() && p.names() == key,
            }
        });
        loose = rest;
        let own = || ours.iter().filter(|p| p.was_in_library());
        let Some(last) = own().max_by(|a, b| a.at.cmp(&b.at)) else {
            continue;
        };
        let duration = own().find_map(|p| p.row["values"]["duration"].as_f64());
        match in_library(tx, &by_names, url.as_deref(), &key, duration)? {
            InLibrary::Yes(id) => {
                link(tx, &ours, id)?;
                continue;
            }
            InLibrary::Maybe => continue,
            InLibrary::No => {}
        }
        let source = if own().any(|p| p.text("source") == Some("local")) {
            "local"
        } else {
            last.text("source").unwrap_or_default()
        };
        let removed_at = last.at.clone();
        let mut snapshot = json!({
            "leftover": true,
            "track": { "values": {
                "source": source,
                "source_url": url,
                "title": last.text("title").unwrap_or_default(),
                "artist": last.text("artist"),
                "album": last.text("album"),
                "duration": duration,
            }},
        });
        snapshot["related"] = Json::Array(take_plays(tx, ours)?);
        keep(tx, 0, &snapshot, Some(&removed_at))?;
        songs += 1;
    }
    Ok(songs)
}

/// Moves snapshots past the undo week from the database to the archive file.
/// Each is safely in the file before it leaves the database.
fn move_to_file(conn: &Connection) -> rusqlite::Result<usize> {
    let Some(path) = file_for(conn) else {
        return Ok(0);
    };
    let old: Vec<i64> = conn
        .prepare(&format!(
            "SELECT id FROM removed_tracks WHERE archive = 1 AND names IS NOT NULL
               AND removed_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-{KEEP_DAYS} days')"
        ))?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if old.is_empty() {
        return Ok(0);
    }
    let file = Connection::open(&path)?;
    file.busy_timeout(std::time::Duration::from_secs(5))?;
    // A commit returns only once it's on the disk.
    file.pragma_update(None, "synchronous", "FULL")?;
    file.execute_batch(FILE_SCHEMA)?;
    let tx = file.unchecked_transaction()?;
    for id in &old {
        copy_rows(
            conn,
            "removed_tracks",
            "id = ?1",
            &[id],
            &tx,
            "removed_songs",
        )?;
    }
    tx.commit()?;
    let main = conn.unchecked_transaction()?;
    let mut moved = 0;
    for id in &old {
        let (uid, text): (String, String) = main.query_row(
            "SELECT uid, snapshot FROM removed_tracks WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let kept: Option<String> = file
            .query_row(
                "SELECT snapshot FROM removed_songs WHERE uid = ?1",
                [&uid],
                |r| r.get(0),
            )
            .optional()?;
        if kept.as_deref() == Some(text.as_str()) {
            moved += main.execute("DELETE FROM removed_tracks WHERE id = ?1", [id])?;
        }
    }
    main.commit()?;
    Ok(moved)
}

fn copy_rows(
    from: &Connection,
    table: &str,
    which: &str,
    args: &[&dyn rusqlite::ToSql],
    to: &Connection,
    into: &str,
) -> rusqlite::Result<()> {
    let mut read = from.prepare(&format!("SELECT {COLUMNS} FROM {table} WHERE {which}"))?;
    let mut write = to.prepare(&format!(
        "INSERT OR IGNORE INTO {into} ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
    ))?;
    let mut rows = read.query(args)?;
    while let Some(r) = rows.next()? {
        let values: Vec<rusqlite::types::Value> =
            (0..9).map(|i| r.get(i)).collect::<rusqlite::Result<_>>()?;
        write.execute(rusqlite::params_from_iter(values))?;
    }
    Ok(())
}

/// Puts the archive beside the database at `db_path` into a backup of that
/// database. After a restore, [`settle`] moves it to the file again.
pub fn add_to_backup(backup: &Connection, db_path: &Path) -> rusqlite::Result<()> {
    let Some(file) = open_to_read(&db_path.with_file_name(FILE))? else {
        return Ok(());
    };
    if !has_table(backup, "removed_tracks")? {
        return Ok(());
    }
    let tx = backup.unchecked_transaction()?;
    copy_rows(&file, "removed_songs", "1", &[], &tx, "removed_tracks")?;
    // Only archived rows have an ID of this kind.
    tx.execute(
        "UPDATE removed_tracks SET archive = 1 WHERE uid IS NOT NULL",
        [],
    )?;
    tx.commit()
}

/// When each archived song was played, in Unix seconds, for an import to
/// leave those plays out.
#[derive(Debug, Default)]
pub struct ArchivedPlays(HashMap<String, Vec<i64>>);

impl ArchivedPlays {
    pub fn has(&self, title: &str, artist: &str, at: i64, within: i64) -> bool {
        self.0
            .get(&names(title, Some(artist)))
            .is_some_and(|v| v.iter().any(|t| (t - at).abs() <= within))
    }
}

/// The plays of songs that were removed and aren't back.
pub fn archived_plays(conn: &Connection) -> rusqlite::Result<ArchivedPlays> {
    let mut out = ArchivedPlays::default();
    if !has_table(conn, "removed_brought_back")? {
        return Ok(out);
    }
    let mut read = |from: &Connection, table: &str, only: &str| -> rusqlite::Result<()> {
        let mut st = from.prepare(&format!("SELECT uid, snapshot FROM {table} WHERE {only}"))?;
        let mut seconds = conn.prepare("SELECT CAST(strftime('%s', ?1) AS INTEGER)")?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            if is_back(conn, Some(&r.get::<_, String>(0)?))? {
                continue;
            }
            let Ok(s) = serde_json::from_str::<Json>(&r.get::<_, String>(1)?) else {
                continue;
            };
            for rel in s["related"].as_array().into_iter().flatten() {
                let table = rel["table"].as_str().unwrap_or_default();
                if table != "playback_plays" && table != "playback_imported_plays" {
                    continue;
                }
                for row in rel["rows"].as_array().into_iter().flatten() {
                    let v = &row["values"];
                    if v["kind"].as_str() == Some("skip") {
                        continue;
                    }
                    let at: Option<i64> =
                        seconds.query_row([v["played_at"].as_str()], |r| r.get(0))?;
                    let key = names(
                        v["title"].as_str().unwrap_or_default(),
                        v["artist"].as_str(),
                    );
                    out.0.entry(key).or_default().extend(at);
                }
            }
        }
        Ok(())
    };
    read(conn, "removed_tracks", "archive = 1")?;
    if let Some(file) = read_file(conn)? {
        read(&file, "removed_songs", "1")?;
    }
    Ok(out)
}
