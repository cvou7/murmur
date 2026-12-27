//! HTTP routes, mounted under `/api/tag_editor`.
//!
//! - `GET /songs?ids=1,2`: each song's tags as its file has them, beside what
//!   the app shows, and whether it can be edited.
//! - `POST /save` `{"track_ids": [..], "changes": {"album": "X", "genre": null}}`:
//!   writes the changes into each song's file (a copy is kept first) and the
//!   app. Fields left out stay as they are; `null` or `""` removes the tag.
//! - `POST /batch/{batch}/undo`: puts the files and the app's details back.

use std::collections::BTreeMap;
use std::path::Path as FsPath;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use murmur_core::tagedit::{self, Changes, Field};
use murmur_core::tracks;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{edit, store, TagEditor};

/// Most songs edited together: each one's file is copied first.
pub const MAX_SONGS: usize = 50;

pub fn router(t: TagEditor) -> Router {
    Router::new()
        .route("/songs", get(songs))
        .route("/save", post(save))
        .route("/batch/{batch}/undo", post(undo))
        .with_state(t)
}

#[derive(Deserialize)]
struct SongsQuery {
    ids: String,
}

fn song(m: &TagEditor, id: i64) -> Result<Option<Value>, String> {
    let db = |e: rusqlite::Error| e.to_string();
    let (t, released, last) = {
        let conn = m.db.conn();
        let Some(t) = tracks::get(&conn, id).map_err(db)? else {
            return Ok(None);
        };
        let released = tracks::kept_released(&conn, id).map_err(db)?;
        let last = store::latest(&conn, id)
            .map_err(db)?
            .map(|e| json!({ "batch": e.batch, "edited_at": e.edited_at, "can_undo": edit::can_undo(&conn, &e) }));
        (t, released, last)
    };
    let (state, tags, problem) = match t.file_path.as_deref() {
        None => ("streaming", None, None),
        Some(_) if t.file_missing => ("missing", None, None),
        Some(p) => match tagedit::read(FsPath::new(p)) {
            Ok(v) => ("file", Some(v), None),
            Err(e) => ("unreadable", None, Some(e)),
        },
    };
    Ok(Some(json!({
        "track_id": t.id,
        "title": t.title,
        "artist": t.artist,
        "album": t.album,
        "released": released,
        "source": t.source,
        "url": t.source_url,
        "path": t.file_path,
        "state": state,
        "tags": tags,
        "problem": problem,
        "last_edit": last,
    })))
}

async fn songs(State(m): State<TagEditor>, Query(q): Query<SongsQuery>) -> Response {
    let ids: Result<Vec<i64>, _> = q.ids.split(',').map(|s| s.trim().parse()).collect();
    let Ok(ids) = ids else {
        return error(StatusCode::BAD_REQUEST, "expected song ids");
    };
    if ids.len() > MAX_SONGS {
        return error(
            StatusCode::BAD_REQUEST,
            format!("at most {MAX_SONGS} songs at a time"),
        );
    }
    let read = tokio::task::spawn_blocking(move || {
        ids.into_iter()
            .map(|id| song(&m, id))
            .collect::<Result<Vec<_>, _>>()
    })
    .await;
    match read {
        Ok(Ok(found)) => {
            let found: Vec<Value> = found.into_iter().flatten().collect();
            if found.is_empty() {
                return error(StatusCode::NOT_FOUND, "that song isn't in the library");
            }
            Json(json!({ "songs": found })).into_response()
        }
        Ok(Err(e)) => error(StatusCode::INTERNAL_SERVER_ERROR, e),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveBody {
    track_ids: Vec<i64>,
    changes: BTreeMap<Field, Option<String>>,
}

async fn save(State(m): State<TagEditor>, body: Result<Json<SaveBody>, JsonRejection>) -> Response {
    let Json(b) = match body {
        Ok(b) => b,
        Err(e) => return error(StatusCode::BAD_REQUEST, e.body_text()),
    };
    let mut ids = b.track_ids;
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() || ids.len() > MAX_SONGS {
        return error(
            StatusCode::BAD_REQUEST,
            format!("pick 1 to {MAX_SONGS} songs"),
        );
    }
    let mut changes = Changes::new();
    for (f, v) in b.changes {
        match tagedit::typed(f, v.as_deref().unwrap_or_default()) {
            Ok(v) => changes.insert(f, v),
            Err(e) => return error(StatusCode::BAD_REQUEST, e),
        };
    }
    if changes.is_empty() {
        return error(StatusCode::BAD_REQUEST, "nothing to change");
    }
    match changes.get(&Field::Title) {
        Some(None) => return error(StatusCode::BAD_REQUEST, "a song needs a title"),
        Some(_) if ids.len() > 1 => {
            return error(
                StatusCode::BAD_REQUEST,
                "titles are changed one song at a time",
            )
        }
        _ => {}
    }
    let batch = m.new_batch();
    let b2 = batch.clone();
    let done = tokio::task::spawn_blocking(move || {
        let mut saved = Vec::new();
        let mut failed = Vec::new();
        for id in ids {
            match edit::save(&m.db, id, &changes, &b2) {
                Ok(()) => saved.push(id),
                Err(e) => {
                    tracing::warn!(track_id = id, "tags not saved: {e}");
                    failed.push(json!({ "track_id": id, "error": e }));
                }
            }
        }
        (saved, failed)
    })
    .await;
    match done {
        Ok((saved, failed)) if saved.is_empty() => {
            let why = failed
                .first()
                .and_then(|f| f["error"].as_str())
                .unwrap_or("nothing was saved")
                .to_string();
            error(StatusCode::CONFLICT, why)
        }
        Ok((saved, failed)) => {
            Json(json!({ "batch": batch, "saved": saved, "failed": failed })).into_response()
        }
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn undo(State(m): State<TagEditor>, Path(batch): Path<String>) -> Response {
    let edits = match store::in_batch(&m.db.conn(), &batch) {
        Ok(e) if e.is_empty() => {
            return error(StatusCode::NOT_FOUND, "there's nothing left to undo here")
        }
        Ok(e) => e,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let done = tokio::task::spawn_blocking(move || {
        let mut undone = Vec::new();
        let mut failed = Vec::new();
        for e in edits {
            match edit::undo(&m.db, &e) {
                Ok(()) => undone.push(e.track_id),
                Err(err) => failed.push(json!({ "track_id": e.track_id, "error": err })),
            }
        }
        (undone, failed)
    })
    .await;
    match done {
        Ok((undone, failed)) if undone.is_empty() => {
            let why = failed
                .first()
                .and_then(|f| f["error"].as_str())
                .unwrap_or("nothing was undone")
                .to_string();
            error(StatusCode::CONFLICT, why)
        }
        Ok((undone, failed)) => Json(json!({ "undone": undone, "failed": failed })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
