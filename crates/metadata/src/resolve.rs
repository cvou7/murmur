//! The Resolve metadata page's routes, under `/api/metadata/resolve`.
//!
//! - `GET /`: every song with a problem, the fixes found so far, problems
//!   the user said are fine, and what changed lately.
//! - `GET /count`: how many songs have a problem, and how many have
//!   something to decide.
//! - `GET /progress`: how far Find fixes is.
//! - `POST /find` `{"track_ids": [..]}`: asks the catalogs about these songs
//!   (left out: every song with a problem not asked about yet), in the
//!   background. `"first": true` puts them before the others.
//! - `POST /stop`: ends that.
//! - `POST /{track_id}/apply` `{"choice"}`: takes one fix.
//! - `POST /apply` `{"songs": [{"track_id", "choice"}]}`: takes the fixes the
//!   user saw for these songs, together (one batch to undo). Only ones a
//!   catalog confirmed and with no other version to pick from; names only
//!   read from a title need `"read": {"title", "artists"}`, the names the
//!   user went through, and are taken only if they're still the same.
//! - `POST /{track_id}/copy` `{"choice"}`: plays the song from another copy.
//! - `POST /{track_id}/search` `{"query"}`: copies of a removed song to pick
//!   from, by the user's own words or a pasted link. `query` left out: the
//!   song's title and artist.
//! - `POST /{track_id}/pick` `{"lookup_id", "candidate"}`: plays the song
//!   from one of those.
//! - `POST /{track_id}/copy/undo`: back to the link it had.
//! - `POST /{track_id}/dismiss` `{"kinds": [..]}`: fine as it is.
//! - `POST /{track_id}/show` `{"kinds": [..]}`: takes that back.

#![allow(clippy::result_large_err)]

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use murmur_core::source_url;
use murmur_core::track_sources::{self, MoveError, NewSource, OldSource};
use murmur_core::tracks;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::apply::{self, Snapshot};
use crate::candidate::{Candidate, Field};
use crate::copies::{self, SearchError};
use crate::problems::{self, Kind, Problem, Troubled};
use crate::routes::{check_cover, internal, record};
use crate::suggest::{self, Choice, Found};
use crate::{sources, store, watch, Metadata};

const MAX_SONGS: usize = 5000;
/// Changes shown under Recently changed.
const RECENT: u32 = 50;

pub fn router(m: Metadata) -> Router {
    Router::new()
        .route("/", get(list))
        .route("/count", get(count))
        .route("/progress", get(progress))
        .route("/find", post(find))
        .route("/stop", post(stop))
        .route("/apply", post(apply_many))
        .route("/{track_id}/apply", post(apply_one))
        .route("/{track_id}/copy", post(copy))
        .route("/{track_id}/copy/undo", post(undo_copy))
        .route("/{track_id}/search", post(search))
        .route("/{track_id}/pick", post(pick))
        .route("/{track_id}/dismiss", post(dismiss))
        .route("/{track_id}/show", post(show))
        .with_state(m)
}

type Body<T> = Result<Json<T>, JsonRejection>;

fn body<T>(b: Body<T>) -> Result<T, Response> {
    b.map(|Json(b)| b)
        .map_err(|e| error(StatusCode::BAD_REQUEST, e.body_text()))
}

/// Runs database work off the async threads.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, Response> + Send + 'static,
) -> Result<T, Response> {
    tokio::task::spawn_blocking(f).await.map_err(internal)?
}

fn reply<T: IntoResponse>(r: Result<T, Response>) -> Response {
    match r {
        Ok(v) => v.into_response(),
        Err(e) => e,
    }
}

#[derive(Serialize)]
struct Item {
    track_id: i64,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    released: Option<String>,
    duration: Option<f64>,
    source: String,
    source_url: Option<String>,
    cover_url: Option<String>,
    problems: Vec<Problem>,
    /// When its source was seen to be gone, and why.
    gone_since: Option<String>,
    gone_note: Option<String>,
    #[serde(flatten)]
    found: Found,
    /// The catalogs were asked.
    asked: bool,
}

/// What a song offers now: what was found, and what its title says.
fn offered(conn: &Connection, t: &Troubled) -> rusqlite::Result<(Found, bool)> {
    let saved = suggest::saved(conn, t)?;
    let asked = saved.as_ref().is_some_and(|s| s.asked);
    let mut found = saved.map(|s| s.found).unwrap_or_default();
    if found.choices.is_empty() {
        found.choices.extend(suggest::from_title(t));
    }
    Ok((found, asked))
}

fn item(conn: &Connection, t: Troubled) -> rusqlite::Result<Item> {
    let (found, asked) = offered(conn, &t)?;
    let gone = if t.open.iter().any(|p| p.kind == Kind::Gone) {
        problems::gone_since(conn, t.track.id)?
    } else {
        None
    };
    let (gone_since, gone_note) = gone.unzip();
    Ok(Item {
        track_id: t.track.id,
        title: t.track.title,
        artist: t.track.artist,
        album: t.current.album,
        released: t.current.released,
        duration: t.track.duration,
        source: t.track.source,
        source_url: t.track.source_url,
        cover_url: t.track.cover_url,
        problems: t.open,
        gone_since,
        gone_note: gone_note.flatten(),
        found,
        asked,
    })
}

/// One detail as it was and is, for Recently changed.
fn value(s: &Snapshot, f: Field) -> Option<String> {
    match f {
        Field::Title => Some(s.title.clone()),
        Field::Artist => s.artist.clone(),
        Field::Album => s.album.clone(),
        Field::Kind => s.chosen.kind.clone(),
        Field::Released => s.released.clone(),
        Field::Cover => s.chosen.cover_url.clone(),
    }
}

/// What the user changed lately with Look up or on this page, and can
/// still be undone.
fn recent(m: &Metadata) -> rusqlite::Result<Vec<Value>> {
    let mut out: Vec<(String, Value)> = Vec::new();
    let picks = store::recent(&m.db.conn(), RECENT)?;
    for p in picks {
        let (Some(before), Some(after)) = (&p.before, &p.after) else {
            continue;
        };
        if !apply::can_undo(&m.db, p.track_id, after) {
            continue;
        }
        let rows: Vec<Value> = p
            .fields
            .iter()
            .map(|f| json!({"field": f, "current": value(before, *f), "new": value(after, *f)}))
            .collect();
        out.push((
            p.picked_at.clone(),
            json!({
                "track_id": p.track_id,
                "title": after.title,
                "artist": after.artist,
                "what": "details",
                "rows": rows,
                "source_label": p.candidate.map(|c| c.source_label),
                "batch": p.batch,
                "at": p.picked_at,
            }),
        ));
    }
    let conn = m.db.conn();
    let mut st = conn.prepare(
        "SELECT m.track_id, t.title, t.artist, m.label, m.at
           FROM metadata_moves m JOIN tracks t ON t.id = m.track_id
          WHERE t.source_url = m.to_url ORDER BY m.at DESC LIMIT ?1",
    )?;
    let moves = st.query_map([RECENT], |r| {
        let at: String = r.get(4)?;
        Ok((
            at.clone(),
            json!({
                "track_id": r.get::<_, i64>(0)?,
                "title": r.get::<_, String>(1)?,
                "artist": r.get::<_, Option<String>>(2)?,
                "what": "copy",
                "rows": [],
                "source_label": r.get::<_, String>(3)?,
                "batch": null,
                "at": at,
            }),
        ))
    })?;
    for v in moves {
        out.push(v?);
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(out.into_iter().map(|(_, v)| v).collect())
}

async fn list(State(m): State<Metadata>) -> Response {
    reply(
        blocking(move || {
            let read = || -> rusqlite::Result<Value> {
                let conn = m.db.conn();
                let mut items = Vec::new();
                let mut fine = Vec::new();
                for t in problems::find(&conn)? {
                    if !t.dismissed.is_empty() {
                        fine.push(json!({
                            "track_id": t.track.id,
                            "title": t.track.title,
                            "artist": t.track.artist,
                            "problems": t.dismissed,
                        }));
                    }
                    if !t.open.is_empty() {
                        items.push(item(&conn, t)?);
                    }
                }
                drop(conn);
                Ok(json!({
                    "items": items,
                    "dismissed": fine,
                    "changed": recent(&m)?,
                    "progress": m.finder.progress(),
                }))
            };
            read().map(Json).map_err(internal)
        })
        .await,
    )
}

async fn count(State(m): State<Metadata>) -> Response {
    reply(
        blocking(move || {
            let read = || -> rusqlite::Result<Value> {
                let conn = m.db.conn();
                let (mut songs, mut ready) = (0, 0);
                for t in problems::find(&conn)? {
                    if t.open.is_empty() {
                        continue;
                    }
                    songs += 1;
                    let gone = t.open.iter().any(|p| p.kind == Kind::Gone);
                    if gone || !offered(&conn, &t)?.0.is_empty() {
                        ready += 1;
                    }
                }
                Ok(json!({ "songs": songs, "ready": ready }))
            };
            read().map(Json).map_err(internal)
        })
        .await,
    )
}

async fn progress(State(m): State<Metadata>) -> Response {
    Json(m.finder.progress()).into_response()
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct FindBody {
    track_ids: Option<Vec<i64>>,
    #[serde(default)]
    first: bool,
}

async fn find(State(m): State<Metadata>, b: Body<FindBody>) -> Response {
    let b = match body(b) {
        Ok(b) => b,
        Err(e) => return e,
    };
    if b.track_ids.as_ref().is_some_and(|i| i.len() > MAX_SONGS) {
        return error(StatusCode::BAD_REQUEST, "too many songs at once");
    }
    let m2 = m.clone();
    let first = b.first;
    let ids = blocking(move || {
        let read = || -> rusqlite::Result<Vec<i64>> {
            let conn = m2.db.conn();
            let mut ids = Vec::new();
            for t in problems::find(&conn)? {
                let named = b.track_ids.as_ref().map(|i| i.contains(&t.track.id));
                // One song asked for by itself is asked about again.
                if named == Some(false)
                    || t.open.is_empty()
                    || !(first && named == Some(true) || suggest::needs_asking(&conn, &t)?)
                {
                    continue;
                }
                ids.push(t.track.id);
            }
            Ok(ids)
        };
        read().map_err(internal)
    })
    .await;
    match ids {
        Ok(ids) => {
            suggest::start(&m, ids, first);
            Json(m.finder.progress()).into_response()
        }
        Err(e) => e,
    }
}

async fn stop(State(m): State<Metadata>) -> Response {
    m.finder.stop();
    Json(m.finder.progress()).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChoiceBody {
    choice: String,
}

/// The song with what it offers right now.
fn offer(m: &Metadata, track_id: i64) -> Result<(Troubled, Found), Response> {
    let conn = m.db.conn();
    let t = problems::of(&conn, track_id)
        .map_err(internal)?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "nothing to fix for this song"))?;
    let (found, _) = offered(&conn, &t).map_err(internal)?;
    Ok((t, found))
}

fn expired() -> Response {
    error(
        StatusCode::GONE,
        "the song changed since this was found; look for fixes again",
    )
}

/// Takes one fix: exactly the rows it showed.
async fn take(
    m: &Metadata,
    track_id: i64,
    c: Choice,
    batch: Option<String>,
) -> Result<Option<String>, Response> {
    let mut fields: Vec<Field> = c.rows.iter().map(|r| r.field).collect();
    let note = check_cover(m, &c.candidate, &mut fields).await;
    if fields.is_empty() {
        return Err(error(
            StatusCode::CONFLICT,
            note.unwrap_or_else(|| "nothing to take".into()),
        ));
    }
    let m = m.clone();
    blocking(move || {
        if !suggest::still_holds(&m, track_id, &c) {
            return Err(expired());
        }
        record(&m, track_id, &c.candidate, &fields, batch)
            .map_err(|e| internal(format!("{e:#}")))?;
        if c.id == "own" {
            watch::accept(&m, track_id).map_err(internal)?;
        }
        Ok(())
    })
    .await?;
    Ok(note)
}

async fn apply_one(
    State(m): State<Metadata>,
    Path(track_id): Path<i64>,
    b: Body<ChoiceBody>,
) -> Response {
    let run = async {
        let b = body(b)?;
        let m2 = m.clone();
        let c = blocking(move || {
            let (_, found) = offer(&m2, track_id)?;
            found.choice(&b.choice).cloned().ok_or_else(expired)
        })
        .await?;
        let note = take(&m, track_id, c, None).await?;
        Ok(Json(json!({ "note": note })))
    };
    reply(run.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct One {
    track_id: i64,
    choice: String,
    read: Option<ReadNames>,
}

/// Names no catalog confirmed, as the user read them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadNames {
    title: String,
    artists: Vec<String>,
}

/// Whether a song's only fix is the one the user said yes to.
fn is_the_one(c: &Choice, asked: &One) -> bool {
    let read = asked
        .read
        .as_ref()
        .is_some_and(|r| r.title == c.candidate.title && r.artists == c.candidate.artists);
    c.id == asked.choice && (c.confirmed || read)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManyBody {
    songs: Vec<One>,
}

async fn apply_many(State(m): State<Metadata>, b: Body<ManyBody>) -> Response {
    let run = async {
        let b = body(b)?;
        if b.songs.is_empty() || b.songs.len() > MAX_SONGS {
            return Err(error(StatusCode::BAD_REQUEST, "no songs, or too many"));
        }
        let m2 = m.clone();
        let todo = blocking(move || {
            let conn = m2.db.conn();
            let mut shown: std::collections::HashMap<i64, One> =
                b.songs.into_iter().map(|s| (s.track_id, s)).collect();
            let mut todo: Vec<(i64, Choice)> = Vec::new();
            for t in problems::find(&conn).map_err(internal)? {
                let Some(asked) = shown.remove(&t.track.id) else {
                    continue;
                };
                let (found, _) = offered(&conn, &t).map_err(internal)?;
                if let [only] = found.choices.as_slice() {
                    if is_the_one(only, &asked) {
                        todo.push((t.track.id, only.clone()));
                    }
                }
            }
            Ok(todo)
        })
        .await?;
        let batch = m.new_batch();
        let mut applied = Vec::new();
        for (id, c) in todo {
            match take(&m, id, c, Some(batch.clone())).await {
                Ok(_) => applied.push(id),
                Err(_) => tracing::warn!(track_id = id, "a found fix was not applied"),
            }
        }
        Ok(Json(json!({ "applied": applied, "batch": batch })))
    };
    reply(run.await)
}

/// A copy's link as the library keeps it.
fn new_source(c: &Candidate) -> Option<NewSource> {
    let clean = source_url::clean(c.link.as_deref()?).ok()?;
    Some(NewSource {
        source: clean.site.source().to_string(),
        source_id: clean.source_id,
        source_url: clean.url,
        cover_url: c.cover_url.clone().filter(|u| u.starts_with("https://")),
    })
}

fn moving(e: MoveError) -> Response {
    match e {
        MoveError::NotFound => error(StatusCode::NOT_FOUND, e.to_string()),
        MoveError::Taken(id) => (
            StatusCode::CONFLICT,
            Json(json!({ "error": e.to_string(), "track_id": id })),
        )
            .into_response(),
        MoveError::Db(e) => internal(e),
    }
}

/// Plays the song from `c` from now on, remembering where it was for Undo.
fn switch(m: &Metadata, track_id: i64, c: &Candidate) -> Result<Value, Response> {
    let to = new_source(c).ok_or_else(expired)?;
    let conn = m.db.conn();
    // Moved twice: Undo still goes back to where it was at first.
    let first: Option<String> = conn
        .query_row(
            "SELECT m.before FROM metadata_moves m JOIN tracks t ON t.id = m.track_id
              WHERE m.track_id = ?1 AND m.to_url = t.source_url",
            [track_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(internal)?;
    let old = track_sources::move_to(&conn, track_id, &to).map_err(moving)?;
    let before = first.unwrap_or_else(|| serde_json::to_string(&old).expect("json"));
    conn.execute(
        "INSERT OR REPLACE INTO metadata_moves (track_id, before, to_url, label)
         VALUES (?1, ?2, ?3, ?4)",
        params![track_id, before, to.source_url, c.source_label],
    )
    .map_err(internal)?;
    let track = tracks::get(&conn, track_id).map_err(internal)?;
    Ok(json!({ "track": track }))
}

async fn copy(
    State(m): State<Metadata>,
    Path(track_id): Path<i64>,
    b: Body<ChoiceBody>,
) -> Response {
    let run = async {
        let b = body(b)?;
        blocking(move || {
            let (_, found) = offer(&m, track_id)?;
            let c = found
                .copies
                .iter()
                .find(|c| c.id == b.choice)
                .ok_or_else(expired)?;
            switch(&m, track_id, &c.candidate).map(Json)
        })
        .await
    };
    reply(run.await)
}

/// A song that needs another copy: removed at its source, with no file.
/// Also one marked as fine, which is still removed.
fn removed(m: &Metadata, track_id: i64) -> Result<tracks::Track, Response> {
    tracks::get(&m.db.conn(), track_id)
        .map_err(internal)?
        .filter(|t| t.source_gone)
        .ok_or_else(|| error(StatusCode::CONFLICT, "this song isn't removed any more"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchBody {
    query: Option<String>,
}

async fn search(
    State(m): State<Metadata>,
    Path(track_id): Path<i64>,
    b: Body<SearchBody>,
) -> Response {
    let run = async {
        let b = body(b)?;
        let t = removed(&m, track_id)?;
        let query = b.query.unwrap_or_else(|| {
            let title = sources::search_title(&t.title);
            match &t.artist {
                Some(a) => format!("{a} {title}"),
                None => title,
            }
            .chars()
            .take(copies::MAX_QUERY)
            .collect()
        });
        let mut got = copies::search(&m, &query).await.map_err(|e| {
            let status = match e {
                SearchError::Offline => StatusCode::BAD_GATEWAY,
                _ => StatusCode::BAD_REQUEST,
            };
            error(status, e.to_string())
        })?;
        // Never the link that's gone.
        got.found.retain(|c| {
            new_source(c).is_some_and(|n| {
                Some(&n.source_url) != t.source_url.as_ref()
                    && (n.source_id.is_none() || n.source_id != t.source_id)
            })
        });
        copies::rank(&mut got.found, &t.title, t.duration);
        let lookup_id = m.remember_lookup(track_id, got.found.clone());
        Ok(Json(json!({
            "lookup_id": lookup_id,
            "query": query,
            "results": got.found,
            "missed": got.missed,
        })))
    };
    reply(run.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PickBody {
    lookup_id: u64,
    candidate: String,
}

async fn pick(State(m): State<Metadata>, Path(track_id): Path<i64>, b: Body<PickBody>) -> Response {
    let run = async {
        let b = body(b)?;
        blocking(move || {
            removed(&m, track_id)?;
            let c = m
                .looked(b.lookup_id)
                .filter(|l| l.track_id == track_id)
                .and_then(|l| l.candidates.into_iter().find(|c| c.id == b.candidate))
                .ok_or_else(|| error(StatusCode::GONE, "that search is too old; search again"))?;
            switch(&m, track_id, &c).map(Json)
        })
        .await
    };
    reply(run.await)
}

async fn undo_copy(State(m): State<Metadata>, Path(track_id): Path<i64>) -> Response {
    reply(
        blocking(move || {
            let conn = m.db.conn();
            let before: Option<String> = conn
                .query_row(
                    "SELECT m.before FROM metadata_moves m JOIN tracks t ON t.id = m.track_id
                      WHERE m.track_id = ?1 AND m.to_url = t.source_url",
                    [track_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(internal)?;
            let old: OldSource = before
                .and_then(|b| serde_json::from_str(&b).ok())
                .ok_or_else(|| error(StatusCode::CONFLICT, "nothing to undo for this song"))?;
            track_sources::move_back(&conn, track_id, &old).map_err(moving)?;
            conn.execute("DELETE FROM metadata_moves WHERE track_id = ?1", [track_id])
                .map_err(internal)?;
            let track = tracks::get(&conn, track_id).map_err(internal)?;
            Ok(Json(json!({ "track": track })))
        })
        .await,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KindsBody {
    kinds: Vec<Kind>,
}

async fn dismiss(
    State(m): State<Metadata>,
    Path(track_id): Path<i64>,
    b: Body<KindsBody>,
) -> Response {
    let run = async {
        let b = body(b)?;
        blocking(move || {
            if problems::dismiss(&m.db.conn(), track_id, &b.kinds).map_err(internal)? {
                Ok(StatusCode::NO_CONTENT)
            } else {
                Err(error(StatusCode::NOT_FOUND, "nothing to fix for this song"))
            }
        })
        .await
    };
    reply(run.await)
}

async fn show(
    State(m): State<Metadata>,
    Path(track_id): Path<i64>,
    b: Body<KindsBody>,
) -> Response {
    let run = async {
        let b = body(b)?;
        blocking(move || {
            problems::show_again(&m.db.conn(), track_id, &b.kinds).map_err(internal)?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
    };
    reply(run.await)
}
