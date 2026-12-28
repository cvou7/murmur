//! HTTP routes, mounted under `/api/autoplaylists`.
//!
//! - `GET /`: every auto playlist with how many songs match now.
//! - `POST /` `{name, match_all, rules, sort, descending, limit}`: makes one.
//! - `GET /{id}`: one, with its matching songs, in order.
//! - `PUT /{id}`: replaces name and rules. `DELETE /{id}`: removes it (the
//!   songs are untouched, they were never in it).
//! - `GET`, `PUT` and `DELETE /{id}/picture`: the cover the user chose.
//! - `POST /preview` `{match_all, rules, sort, descending, limit}`: how many
//!   songs would match and the first few, for the editor.

use axum::body::Bytes;
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use murmur_core::pictures::MAX_PICTURE;
use murmur_core::tracks::Track;
use serde::Deserialize;
use serde_json::json;

use crate::rules::{self, Error, Spec};
use crate::store;
use crate::AutoPlaylists;

/// Songs whose covers make a list's cover, as for playlists.
const COVER_TILES: usize = 4;

/// Songs a preview lists.
const PREVIEW: usize = 30;

pub fn router(a: AutoPlaylists) -> Router {
    Router::new()
        .route("/", get(list).post(create))
        .route("/preview", post(preview))
        .route("/{id}", get(one).put(update).delete(remove))
        .route(
            "/{id}/picture",
            get(get_picture)
                .put(put_picture)
                .delete(remove_picture)
                // A little over the picture limit, so the answer says why.
                .layer(DefaultBodyLimit::max(MAX_PICTURE + 64 * 1024)),
        )
        .with_state(a)
}

fn fail(e: Error) -> Response {
    match e {
        Error::Invalid(m) => error(StatusCode::BAD_REQUEST, m),
        Error::NotFound(m) => error(StatusCode::NOT_FOUND, m),
        Error::Unavailable(m) => error(StatusCode::CONFLICT, m),
        Error::Db(m) => error(StatusCode::INTERNAL_SERVER_ERROR, m),
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    name: String,
    #[serde(flatten)]
    spec: Spec,
}

// Boxed: a response is large to carry in every `Result`.
fn body<T>(b: Result<Json<T>, JsonRejection>) -> Result<T, Box<Response>> {
    b.map(|Json(v)| v).map_err(|e| {
        Box::new(error(
            StatusCode::BAD_REQUEST,
            format!("not an auto playlist: {e}"),
        ))
    })
}

fn songs(tracks: &[Track]) -> (f64, u32) {
    (
        tracks.iter().filter_map(|t| t.duration).sum(),
        tracks.len() as u32,
    )
}

fn covers(tracks: &[Track]) -> serde_json::Value {
    tracks
        .iter()
        .take(COVER_TILES)
        .map(|t| json!({ "track_id": t.id }))
        .collect()
}

async fn get_picture(State(a): State<AutoPlaylists>, Path(id): Path<i64>) -> Response {
    match store::picture(&a.db.conn(), id) {
        Ok(Some((mime, data))) => (
            [
                (header::CONTENT_TYPE, mime),
                // The address carries a version, so a new picture is a new address.
                (header::CACHE_CONTROL, "max-age=31536000, immutable".into()),
            ],
            data,
        )
            .into_response(),
        Ok(None) => error(
            StatusCode::NOT_FOUND,
            format!("auto playlist {id} has no picture"),
        ),
        Err(e) => fail(e),
    }
}

async fn put_picture(
    State(a): State<AutoPlaylists>,
    Path(id): Path<i64>,
    bytes: Bytes,
) -> Response {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(1);
    match store::set_picture(&a.db.conn(), id, &bytes, stamp) {
        Ok(s) => Json(s).into_response(),
        Err(e) => fail(e),
    }
}

async fn remove_picture(State(a): State<AutoPlaylists>, Path(id): Path<i64>) -> Response {
    match store::clear_picture(&a.db.conn(), id) {
        Ok(s) => Json(s).into_response(),
        Err(e) => fail(e),
    }
}

async fn list(State(a): State<AutoPlaylists>) -> Response {
    let conn = a.db.conn();
    let all = match store::list(&conn) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let t = now();
    let out: Vec<_> = all
        .into_iter()
        .map(|s| {
            // One that can't be worked out (a module it needs is off) still
            // shows, with the reason, so it can be fixed or deleted.
            let found = rules::evaluate_in(&conn, &s.spec, t, &a.order);
            let (count, problem) = match &found {
                Ok(v) => (Some(v.len()), None),
                Err(
                    Error::Unavailable(m) | Error::Invalid(m) | Error::NotFound(m) | Error::Db(m),
                ) => (None, Some(m.clone())),
            };
            let mut v = serde_json::to_value(&s).unwrap_or_default();
            v["track_count"] = json!(count);
            v["problem"] = json!(problem);
            v["covers"] = covers(found.as_deref().unwrap_or_default());
            v
        })
        .collect();
    Json(json!({ "auto_playlists": out })).into_response()
}

async fn create(State(a): State<AutoPlaylists>, b: Result<Json<Body>, JsonRejection>) -> Response {
    let b = match body(b) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    match store::create(&a.db.conn(), &b.name, &b.spec) {
        Ok(s) => (StatusCode::CREATED, Json(s)).into_response(),
        Err(e) => fail(e),
    }
}

async fn one(State(a): State<AutoPlaylists>, Path(id): Path<i64>) -> Response {
    let conn = a.db.conn();
    let s = match store::get(&conn, id) {
        Ok(s) => s,
        Err(e) => return fail(e),
    };
    let (tracks, problem) = match rules::evaluate_in(&conn, &s.spec, now(), &a.order) {
        Ok(t) => (t, None),
        Err(Error::Unavailable(m) | Error::Invalid(m) | Error::NotFound(m) | Error::Db(m)) => {
            (vec![], Some(m))
        }
    };
    let (duration, count) = songs(&tracks);
    let mut v = serde_json::to_value(&s).unwrap_or_default();
    v["covers"] = covers(&tracks);
    v["tracks"] = json!(tracks);
    v["track_count"] = json!(count);
    v["duration"] = json!(duration);
    v["problem"] = json!(problem);
    Json(v).into_response()
}

async fn update(
    State(a): State<AutoPlaylists>,
    Path(id): Path<i64>,
    b: Result<Json<Body>, JsonRejection>,
) -> Response {
    let b = match body(b) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    match store::update(&a.db.conn(), id, &b.name, &b.spec) {
        Ok(s) => Json(s).into_response(),
        Err(e) => fail(e),
    }
}

async fn remove(State(a): State<AutoPlaylists>, Path(id): Path<i64>) -> Response {
    match store::delete(&a.db.conn(), id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => fail(e),
    }
}

async fn preview(State(a): State<AutoPlaylists>, b: Result<Json<Spec>, JsonRejection>) -> Response {
    let spec = match body(b) {
        Ok(s) => s,
        Err(r) => return *r,
    };
    if let Err(e) = rules::check(&spec) {
        return fail(e);
    }
    match rules::evaluate_in(&a.db.conn(), &spec, now(), &a.order) {
        Ok(t) => {
            let (duration, count) = songs(&t);
            let first: Vec<&Track> = t.iter().take(PREVIEW).collect();
            Json(json!({ "count": count, "duration": duration, "tracks": first })).into_response()
        }
        Err(e) => fail(e),
    }
}

#[cfg(test)]
mod tests;
