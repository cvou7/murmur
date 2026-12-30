//! Undo for removing a song from the library.
//!
//! Removing a song deletes its row, and with it everything that hangs on it
//! by a foreign key: its place in playlists, its rating, its listen-later
//! mark, its play counts, and so on. Before it goes, `take` saves the row and
//! every row of every table that points at it (found by asking SQLite, so a
//! module added later is covered too). `restore` puts them all back.
//!
//! Undo works for a week. After that the snapshot of a song the user removed
//! is kept for good outside the database (`archive`); one of a copy merged into
//! another song, or of an add taken back, goes. Files are never touched here; when the
//! user also sent the song's file to the Recycle Bin, the snapshot says so
//! ([`note_recycled`]) and the caller puts the file back ([`recycled_file`]).

use rusqlite::types::Value as Sql;
use rusqlite::{params_from_iter, Connection, OptionalExtension};
use serde_json::{json, Map, Value as Json};

use crate::db::Migration;

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "snapshots of removed songs, for undo",
    sql: "
    CREATE TABLE removed_tracks (
        id         INTEGER PRIMARY KEY,
        removed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        track_id   INTEGER NOT NULL,
        snapshot   TEXT NOT NULL
    );
",
}];

/// How long a removed song can still be brought back.
pub(crate) const KEEP_DAYS: u32 = 7;

#[derive(Debug, PartialEq, Eq)]
pub enum RestoreError {
    /// No such snapshot (already used, or older than a week).
    Gone,
    /// The song, or one like it, is in the library again.
    InLibrary,
    Db(String),
}

impl From<rusqlite::Error> for RestoreError {
    fn from(e: rusqlite::Error) -> Self {
        RestoreError::Db(e.to_string())
    }
}

fn to_json(v: Sql) -> Json {
    match v {
        Sql::Null => Json::Null,
        Sql::Integer(i) => json!(i),
        Sql::Real(f) => serde_json::Number::from_f64(f)
            .map(Json::Number)
            .unwrap_or(Json::Null),
        Sql::Text(s) => Json::String(s),
        Sql::Blob(b) => {
            json!({ "$blob": b.iter().map(|x| format!("{x:02x}")).collect::<String>() })
        }
    }
}

pub(crate) fn from_json(v: &Json) -> Sql {
    match v {
        Json::Null => Sql::Null,
        Json::Bool(b) => Sql::Integer(*b as i64),
        Json::Number(n) => n
            .as_i64()
            .map(Sql::Integer)
            .unwrap_or_else(|| Sql::Real(n.as_f64().unwrap_or(0.0))),
        Json::String(s) => Sql::Text(s.clone()),
        Json::Object(o) => match o.get("$blob").and_then(Json::as_str) {
            Some(hex) => Sql::Blob(
                (0..hex.len() / 2)
                    .filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok())
                    .collect(),
            ),
            None => Sql::Null,
        },
        Json::Array(_) => Sql::Null,
    }
}

pub(crate) fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Every row of `table` where `col = id`, as `{rowid, values}`.
pub(crate) fn rows_of(
    conn: &Connection,
    table: &str,
    col: &str,
    id: i64,
) -> rusqlite::Result<Vec<Json>> {
    rows_where(conn, table, &format!("{} = ?1", quote(col)), &[&id])
}

pub(crate) fn rows_where(
    conn: &Connection,
    table: &str,
    which: &str,
    args: &[&dyn rusqlite::ToSql],
) -> rusqlite::Result<Vec<Json>> {
    let mut st = conn.prepare(&format!(
        "SELECT rowid AS _rowid_, * FROM {} WHERE {which}",
        quote(table)
    ))?;
    let names: Vec<String> = st.column_names().iter().map(|s| s.to_string()).collect();
    let rows = st.query_map(args, |r| {
        let mut values = Map::new();
        let mut rowid = 0i64;
        for (i, n) in names.iter().enumerate() {
            let v: Sql = r.get(i)?;
            if i == 0 {
                rowid = if let Sql::Integer(x) = v { x } else { 0 };
            } else {
                values.insert(n.clone(), to_json(v));
            }
        }
        Ok(json!({ "rowid": rowid, "values": values }))
    })?;
    rows.collect()
}

/// The (table, column, on-delete action) of every foreign key that points at `tracks`.
pub(crate) fn pointing_at_tracks(
    conn: &Connection,
) -> rusqlite::Result<Vec<(String, String, String)>> {
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name <> 'removed_tracks'")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for t in tables {
        let mut st = conn.prepare(&format!("PRAGMA foreign_key_list({})", quote(&t)))?;
        let fks = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(6)?,
            ))
        })?;
        for fk in fks {
            let (to, from, action) = fk?;
            if to.eq_ignore_ascii_case("tracks") {
                out.push((t.clone(), from, action.to_uppercase()));
            }
        }
    }
    Ok(out)
}

/// The song and everything attached to it, or `None` when there's no such song.
pub(crate) fn snapshot(conn: &Connection, id: i64) -> rusqlite::Result<Option<Json>> {
    let Some(track) = rows_of(conn, "tracks", "id", id)?.into_iter().next() else {
        return Ok(None);
    };
    let mut related = Vec::new();
    for (table, col, action) in pointing_at_tracks(conn)? {
        let rows = rows_of(conn, &table, &col, id)?;
        if !rows.is_empty() {
            related.push(json!({ "table": table, "col": col, "action": action, "rows": rows }));
        }
    }
    let left_out = track["values"]["file_path"].as_str().map(str::to_string);
    Ok(Some(
        json!({ "track": track, "related": related, "path": left_out }),
    ))
}

/// Saves the song and everything attached to it for a week, for Undo; call
/// right before deleting it. Returns the undo token. For a song that stays in
/// the library some other way (merged into another one); what the user
/// removes goes through `archive::take_out`.
pub fn take(conn: &Connection, id: i64) -> rusqlite::Result<Option<i64>> {
    let Some(snapshot) = snapshot(conn, id)? else {
        return Ok(None);
    };
    conn.execute(
        &format!("DELETE FROM removed_tracks WHERE archive = 0 AND removed_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-{KEEP_DAYS} days')"),
        [],
    )?;
    conn.execute(
        "INSERT INTO removed_tracks (track_id, snapshot) VALUES (?1, ?2)",
        rusqlite::params![id, snapshot.to_string()],
    )?;
    Ok(Some(conn.last_insert_rowid()))
}

/// Notes that the song's file went to the Recycle Bin with it, so Undo puts
/// it back too.
pub fn note_recycled(conn: &Connection, token: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE removed_tracks SET snapshot = json_set(snapshot, '$.recycled', json('true')) WHERE id = ?1",
        [token],
    )?;
    Ok(())
}

/// Takes [`note_recycled`] back: the file couldn't go after all.
pub(crate) fn not_recycled(conn: &Connection, token: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE removed_tracks SET snapshot = json_remove(snapshot, '$.recycled') WHERE id = ?1",
        [token],
    )?;
    Ok(())
}

/// The file the song played when this snapshot was taken.
pub(crate) fn file_of(conn: &Connection, token: i64) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT json_extract(snapshot, '$.path') FROM removed_tracks WHERE id = ?1",
        [token],
        |r| r.get(0),
    )
    .optional()
    .map(Option::flatten)
}

/// The file that went to the Recycle Bin with this removal, if one did.
pub fn recycled_file(conn: &Connection, token: i64) -> Option<String> {
    let text: String = conn
        .query_row(
            "SELECT snapshot FROM removed_tracks WHERE id = ?1",
            [token],
            |r| r.get(0),
        )
        .ok()?;
    let snap: Json = serde_json::from_str(&text).ok()?;
    if snap["recycled"].as_bool() != Some(true) {
        return None;
    }
    snap["path"].as_str().map(str::to_string)
}

pub(crate) fn insert(
    conn: &Connection,
    table: &str,
    values: &Map<String, Json>,
) -> rusqlite::Result<usize> {
    let cols: Vec<&String> = values.keys().collect();
    let sql = format!(
        "INSERT OR IGNORE INTO {} ({}) VALUES ({})",
        quote(table),
        cols.iter().map(|c| quote(c)).collect::<Vec<_>>().join(", "),
        (1..=cols.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    match conn.execute(
        &sql,
        params_from_iter(cols.iter().map(|c| from_json(&values[*c]))),
    ) {
        // What the row belonged to is gone (its playlist was deleted since):
        // the rest of the song still comes back.
        Err(rusqlite::Error::SqliteFailure(e, _))
            if e.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY =>
        {
            Ok(0)
        }
        r => r,
    }
}

/// Puts the song back with its playlist places, rating, plays and the rest. Returns the song's id.
pub fn restore(conn: &Connection, token: i64) -> Result<i64, RestoreError> {
    let tx = conn.unchecked_transaction()?;
    let id = put_back(&tx, token)?;
    tx.commit()?;
    Ok(id)
}

/// [`restore`] inside the caller's own transaction.
pub(crate) fn put_back(tx: &Connection, token: i64) -> Result<i64, RestoreError> {
    let (track_id, text, uid): (i64, String, Option<String>) = tx
        .query_row(
            "SELECT track_id, snapshot, uid FROM removed_tracks WHERE id = ?1",
            [token],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => RestoreError::Gone,
            e => e.into(),
        })?;
    if crate::archive::is_back(tx, uid.as_deref())? {
        // Added again since, and it got everything back then.
        return Err(RestoreError::InLibrary);
    }
    let snap: Json = serde_json::from_str(&text).map_err(|e| RestoreError::Db(e.to_string()))?;
    if snap["leftover"].as_bool() == Some(true) {
        // Only what an old removal left behind, not a whole song.
        return Err(RestoreError::Gone);
    }
    let values = snap["track"]["values"]
        .as_object()
        .ok_or_else(|| RestoreError::Db("a broken snapshot".into()))?;
    // Not OR IGNORE: if the song (or its source id) is in the library again, say so.
    let cols: Vec<&String> = values.keys().collect();
    let sql = format!(
        "INSERT INTO tracks ({}) VALUES ({})",
        cols.iter().map(|c| quote(c)).collect::<Vec<_>>().join(", "),
        (1..=cols.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    match tx.execute(
        &sql,
        params_from_iter(cols.iter().map(|c| from_json(&values[*c]))),
    ) {
        Ok(_) => {}
        Err(rusqlite::Error::SqliteFailure(e, _))
            if e.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            return Err(RestoreError::InLibrary)
        }
        Err(e) => return Err(e.into()),
    }
    for rel in snap["related"].as_array().into_iter().flatten() {
        let table = rel["table"].as_str().unwrap_or_default();
        let col = rel["col"].as_str().unwrap_or_default();
        let action = rel["action"].as_str().unwrap_or_default();
        for row in rel["rows"].as_array().into_iter().flatten() {
            if let Some(time) = crate::archive::time_column(table) {
                // A play that left with the song, or stayed and lost its link.
                if let Some(v) = row["values"].as_object() {
                    crate::archive::put_play(tx, table, time, v, v[col].as_i64())?;
                }
            } else if action == "CASCADE" {
                if let Some(v) = row["values"].as_object() {
                    insert(tx, table, v)?;
                }
            } else if let Some(rowid) = row["rowid"].as_i64() {
                // SET NULL and the like: the row stayed, its link to the song was cut.
                tx.execute(
                    &format!(
                        "UPDATE {} SET {} = ?1 WHERE rowid = ?2 AND {} IS NULL",
                        quote(table),
                        quote(col),
                        quote(col)
                    ),
                    rusqlite::params![track_id, rowid],
                )?;
            }
        }
    }
    crate::archive::private_again(tx, &snap, track_id)?;
    if let Some(path) = snap["path"].as_str() {
        crate::files::take_back(tx, path)?;
    }
    tx.execute("DELETE FROM removed_tracks WHERE id = ?1", [token])?;
    Ok(track_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::tracks::{insert_or_get, NewTrack};

    fn song(conn: &Connection, id: &str, file: Option<&str>) -> i64 {
        insert_or_get(
            conn,
            &NewTrack {
                source: "youtube".into(),
                source_id: Some(id.into()),
                title: id.into(),
                file_path: file.map(str::to_string),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id
    }

    fn setup() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.conn()
            .execute_batch(
                "CREATE TABLE t_entries (id INTEGER PRIMARY KEY, pos INTEGER, track_id INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE);
                 CREATE TABLE t_rating (track_id INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE, score REAL NOT NULL, note BLOB);
                 CREATE TABLE t_plays (id INTEGER PRIMARY KEY, track_id INTEGER REFERENCES tracks (id) ON DELETE SET NULL, at TEXT);",
            )
            .unwrap();
        db
    }

    #[test]
    fn a_removed_song_comes_back_with_everything_attached() {
        let db = setup();
        let c = db.conn();
        let id = song(&c, "a", None);
        let other = song(&c, "b", None);
        c.execute_batch(&format!(
            "INSERT INTO t_entries (id, pos, track_id) VALUES (10, 1, {id}), (11, 2, {other}), (12, 3, {id});
             INSERT INTO t_rating (track_id, score, note) VALUES ({id}, 7.5, x'00ff10');
             INSERT INTO t_plays (id, track_id, at) VALUES (1, {id}, 'then'), (2, {other}, 'now');"
        ))
        .unwrap();
        let token = take(&c, id).unwrap().unwrap();
        c.execute("DELETE FROM tracks WHERE id = ?1", [id]).unwrap();
        // Gone: its playlist places and rating, and the play lost its link.
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM t_entries", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM t_rating", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(restore(&c, token), Ok(id));
        let places: Vec<(i64, i64)> = c
            .prepare("SELECT id, pos FROM t_entries WHERE track_id = ?1 ORDER BY pos")
            .unwrap()
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(places, vec![(10, 1), (12, 3)]);
        let (score, note): (f64, Vec<u8>) = c
            .query_row(
                "SELECT score, note FROM t_rating WHERE track_id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((score, note), (7.5, vec![0x00, 0xff, 0x10]));
        assert_eq!(
            c.query_row("SELECT track_id FROM t_plays WHERE id = 1", [], |r| r
                .get::<_, Option<i64>>(0))
                .unwrap(),
            Some(id)
        );
        // The other song's rows were never touched, and a snapshot works once.
        assert_eq!(
            c.query_row("SELECT track_id FROM t_plays WHERE id = 2", [], |r| r
                .get::<_, Option<i64>>(0))
                .unwrap(),
            Some(other)
        );
        assert_eq!(restore(&c, token), Err(RestoreError::Gone));
    }

    #[test]
    fn it_says_so_when_the_song_is_in_the_library_again() {
        let db = setup();
        let c = db.conn();
        let id = song(&c, "a", None);
        let token = take(&c, id).unwrap().unwrap();
        c.execute("DELETE FROM tracks WHERE id = ?1", [id]).unwrap();
        // Added again from the same source before the undo.
        song(&c, "a", None);
        assert_eq!(restore(&c, token), Err(RestoreError::InLibrary));
    }

    #[test]
    fn a_left_out_file_is_taken_back_with_the_song() {
        let db = setup();
        let c = db.conn();
        let id = song(&c, "a", Some("C:/Music/x.flac"));
        let token = take(&c, id).unwrap().unwrap();
        crate::files::leave_out(&c, "C:/Music/x.flac", crate::files::LeftOut::Removed).unwrap();
        c.execute("DELETE FROM tracks WHERE id = ?1", [id]).unwrap();
        assert_eq!(crate::files::left_out(&c).unwrap().len(), 1);
        restore(&c, token).unwrap();
        assert!(crate::files::left_out(&c).unwrap().is_empty());
    }

    #[test]
    fn nothing_to_take_for_a_missing_song() {
        let db = setup();
        assert_eq!(take(&db.conn(), 999).unwrap(), None);
    }
}
