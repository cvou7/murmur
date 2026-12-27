//! HTTP routes, mounted under `/api/later`.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use serde_json::json;

use crate::store::{self, Error, NewItem};
use crate::Later;

pub fn router(l: Later) -> Router {
    Router::new()
        .route("/", get(list).post(save))
        .route("/{id}", delete(remove))
        .route("/{id}/done", post(done))
        .route("/{id}/not-now", post(not_now))
        .with_state(l)
}

fn fail(e: Error) -> Response {
    match e {
        Error::NotFound(m) => error(StatusCode::NOT_FOUND, m),
        Error::Invalid(m) => error(StatusCode::BAD_REQUEST, m),
        Error::Db(m) => error(StatusCode::INTERNAL_SERVER_ERROR, m),
    }
}

/// Everything waiting (newest first) and the pick to show now.
async fn list(State(l): State<Later>) -> Response {
    let conn = l.db.conn();
    match store::waiting(&conn).and_then(|items| Ok((items, store::pick(&conn)?))) {
        Ok((items, pick)) => Json(json!({ "items": items, "pick": pick })).into_response(),
        Err(e) => fail(e),
    }
}

/// `POST /api/later`: saves a song (`url`), an artist or a release (`site` and `id`).
async fn save(State(l): State<Later>, body: Result<Json<NewItem>, JsonRejection>) -> Response {
    let n = match body {
        Ok(Json(n)) => n,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected a song, artist or release: {e}"),
            )
        }
    };
    match store::save(&l.db.conn(), n) {
        Ok((item, added)) => {
            let status = if added {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            (status, Json(json!({ "item": item, "added": added }))).into_response()
        }
        Err(e) => fail(e),
    }
}

fn empty(r: store::Result<()>) -> Response {
    match r {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => fail(e),
    }
}

async fn done(State(l): State<Later>, Path(id): Path<i64>) -> Response {
    empty(store::done(&l.db.conn(), id))
}

async fn not_now(State(l): State<Later>, Path(id): Path<i64>) -> Response {
    empty(store::not_now(&l.db.conn(), id))
}

async fn remove(State(l): State<Later>, Path(id): Path<i64>) -> Response {
    empty(store::remove(&l.db.conn(), id))
}
