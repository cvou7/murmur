//! HTTP routes, mounted under `/api/highlights`.
//!
//! - `GET /settings`, `PUT /settings` `{"skip"?, "keep_playing"?}`.
//! - `GET /song?track_id=` or `?url=`: `{"track_id", "parts": [[s, e], ..]}`;
//!   `track_id` is null for a song that isn't in the library.
//! - `PUT /song` `{"track_id", "parts"}`: replaces a song's parts (none
//!   forgets them) and answers as they were saved.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use murmur_core::http::error;
use serde::Deserialize;
use serde_json::json;

use crate::store;
use crate::Parts;

pub fn router(p: Parts) -> Router {
    Router::new()
        .route("/settings", get(settings).put(set_settings))
        .route("/song", get(song).put(set_song))
        .with_state(p)
}

fn db_error(e: rusqlite::Error) -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

async fn settings(State(p): State<Parts>) -> Response {
    match store::settings(&p.db.conn()) {
        Ok(s) => Json(s).into_response(),
        Err(e) => db_error(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsChange {
    skip: Option<bool>,
    keep_playing: Option<bool>,
}

async fn set_settings(
    State(p): State<Parts>,
    body: Result<Json<SettingsChange>, JsonRejection>,
) -> Response {
    let Ok(Json(change)) = body else {
        return error(StatusCode::BAD_REQUEST, "expected {\"skip\": true}");
    };
    let saved = {
        let conn = p.db.conn();
        store::settings(&conn).and_then(|mut s| {
            s.skip = change.skip.unwrap_or(s.skip);
            s.keep_playing = change.keep_playing.unwrap_or(s.keep_playing);
            store::set_settings(&conn, &s).map(|_| s)
        })
    };
    match saved {
        Ok(s) => {
            p.slot.changed();
            Json(s).into_response()
        }
        Err(e) => db_error(e),
    }
}

#[derive(Deserialize)]
struct SongQuery {
    track_id: Option<i64>,
    url: Option<String>,
}

fn answer(p: &Parts, id: Option<i64>) -> Response {
    let parts = match id.map(|id| store::get(&p.db.conn(), id)) {
        Some(Ok(parts)) => parts,
        Some(Err(e)) => return db_error(e),
        None => Vec::new(),
    };
    Json(json!({ "track_id": id, "parts": parts })).into_response()
}

async fn song(State(p): State<Parts>, Query(q): Query<SongQuery>) -> Response {
    let id = p.song(q.track_id, q.url.as_deref());
    answer(&p, id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetSong {
    track_id: i64,
    parts: Vec<(f64, f64)>,
}

async fn set_song(State(p): State<Parts>, body: Result<Json<SetSong>, JsonRejection>) -> Response {
    let Ok(Json(b)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            "expected {\"track_id\": 1, \"parts\": [[10, 40]]}",
        );
    };
    let Some(parts) = store::tidy(&b.parts).filter(|t| t.len() <= store::MOST) else {
        return error(StatusCode::BAD_REQUEST, "those aren't parts of a song");
    };
    let Some(id) = p.song(Some(b.track_id), None) else {
        return error(StatusCode::NOT_FOUND, "that song isn't in the library");
    };
    let saved = store::set(&p.db.conn(), id, &parts);
    if let Err(e) = saved {
        return db_error(e);
    }
    p.slot.changed();
    answer(&p, Some(id))
}
