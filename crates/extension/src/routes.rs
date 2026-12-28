//! HTTP routes, mounted under `/api/extension`.
//!
//! The app uses `/`, `/code` and `/browsers`; the extension `/connect`,
//! `/hello` and `/songs`. The core's guard keeps the extension to its own.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use murmur_core::http::{error, is_extension_origin};
use murmur_core::{source_url, tracks};
use serde::Deserialize;
use serde_json::json;
use std::sync::atomic::Ordering;

use crate::{store, Extension};

/// Most links one `/songs` request may ask about.
const MAX_SONGS: usize = 100;

pub fn router(e: Extension) -> Router {
    Router::new()
        .route("/", get(status))
        .route("/code", post(new_code).delete(cancel_code))
        .route("/browsers/{id}", delete(disconnect))
        .route("/connect", post(connect))
        .route("/hello", get(hello))
        .route("/songs", post(songs))
        .with_state(e)
}

fn broken(e: impl std::fmt::Display) -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

/// `GET /api/extension`: the connected browsers, whether a code is waiting
/// (never the code itself) and a count that goes up when a browser adds
/// something.
async fn status(State(e): State<Extension>) -> Response {
    let list = store::list(&e.db().conn());
    match list {
        Ok(browsers) => Json(json!({
            "browsers": browsers,
            "waiting": e.waiting(),
            "changes": e.inner.changes.load(Ordering::Relaxed),
        }))
        .into_response(),
        Err(x) => broken(x),
    }
}

/// `POST /api/extension/code`: a new code for connecting a browser. Only
/// this answer holds it.
async fn new_code(State(e): State<Extension>) -> Response {
    match e.new_code() {
        Ok(code) => Json(json!({ "code": code })).into_response(),
        Err(x) => broken(x),
    }
}

async fn cancel_code(State(e): State<Extension>) -> Response {
    e.cancel_code();
    StatusCode::NO_CONTENT.into_response()
}

/// `DELETE /api/extension/browsers/{id}`: its key stops working at once.
async fn disconnect(State(e): State<Extension>, Path(id): Path<i64>) -> Response {
    let removed = store::remove(&e.db().conn(), id);
    match removed {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => error(StatusCode::NOT_FOUND, "that browser isn't connected"),
        Err(x) => broken(x),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Connect {
    code: String,
    /// The browser's name, for the list in Settings.
    browser: String,
}

/// `POST /api/extension/connect {"code", "browser"}`: the key, for the right code.
async fn connect(
    State(e): State<Extension>,
    headers: HeaderMap,
    b: Result<Json<Connect>, JsonRejection>,
) -> Response {
    let Ok(Json(b)) = b else {
        return error(StatusCode::BAD_REQUEST, "expected {\"code\", \"browser\"}");
    };
    let Some(origin) = headers
        .get(header::ORIGIN)
        .and_then(|o| o.to_str().ok())
        .map(|o| o.trim_end_matches('/').to_ascii_lowercase())
        .filter(|o| is_extension_origin(o))
    else {
        return error(
            StatusCode::FORBIDDEN,
            "only a browser extension can connect",
        );
    };
    if !e.use_code(b.code.trim()) {
        return error(
            StatusCode::FORBIDDEN,
            "That code isn't right, or it has run out. Get a new one in Murmur's Settings.",
        );
    }
    let name: String = b.browser.trim().chars().take(60).collect();
    let name = if name.is_empty() { "Browser" } else { &name };
    match e.connect(name, &origin) {
        Ok(key) => {
            tracing::info!(browser = name, "browser extension connected");
            Json(json!({ "key": key })).into_response()
        }
        Err(x) => broken(x),
    }
}

/// `GET /api/extension/hello`: Murmur is running and the key works. Says
/// which of the modules the extension's buttons need are on.
async fn hello(State(e): State<Extension>) -> Response {
    Json(json!({ "modules": e.inner.modules })).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Songs {
    urls: Vec<String>,
}

/// `POST /api/extension/songs {"urls": [...]}`: for each song link, in order,
/// `"downloaded"`, `"streaming"` (in the library with no file) or null (not in
/// the library, or not a song).
async fn songs(State(e): State<Extension>, b: Result<Json<Songs>, JsonRejection>) -> Response {
    let Ok(Json(b)) = b else {
        return error(StatusCode::BAD_REQUEST, "expected {\"urls\": [links]}");
    };
    if b.urls.len() > MAX_SONGS {
        return error(
            StatusCode::BAD_REQUEST,
            format!("at most {MAX_SONGS} songs at a time"),
        );
    }
    let conn = e.db().conn();
    let found: Vec<Option<&str>> = b
        .urls
        .iter()
        .map(|u| {
            let c = source_url::clean(u).ok()?;
            let t = tracks::find_song(&conn, c.site.source(), c.source_id.as_deref(), Some(&c.url))
                .ok()??;
            Some(if t.file_path.is_some() && !t.file_missing {
                "downloaded"
            } else {
                "streaming"
            })
        })
        .collect();
    Json(json!({ "songs": found })).into_response()
}
