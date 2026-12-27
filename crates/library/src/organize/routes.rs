//! HTTP routes, mounted under `/api/organize`.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use serde::Deserialize;
use serde_json::json;

use super::pattern::{self, Fields, Pattern};
use super::{store, Organizer, RunError, Scope};

pub fn router(o: Organizer) -> Router {
    Router::new()
        .route("/", get(status))
        .route("/example", get(example))
        .route("/preview", post(preview))
        .route("/run", post(run))
        .route("/runs/{id}/undo", post(undo))
        .route("/settings", axum::routing::put(set_settings))
        .with_state(o)
}

type Body<T> = Result<Json<T>, axum::extract::rejection::JsonRejection>;

#[allow(clippy::result_large_err)]
fn body<T>(b: Body<T>) -> Result<T, Response> {
    b.map(|Json(b)| b)
        .map_err(|e| error(StatusCode::BAD_REQUEST, e.body_text()))
}

/// `GET /api/organize`: presets, the remembered pattern, the library
/// folders and the history of runs.
async fn status(State(o): State<Organizer>) -> Response {
    let runs = store::runs(&o.lib.db().conn(), 50).unwrap_or_default();
    Json(json!({
        "presets": pattern::PRESETS,
        "pattern": o.saved_pattern(),
        "remove_empty": o.saved_remove_empty(),
        "auto_downloads": o.auto(),
        "folders": o.roots(),
        "runs": runs,
    }))
    .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsBody {
    auto_downloads: bool,
    /// The layout new downloads go into (the one on screen).
    pattern: Option<String>,
}

/// `PUT /api/organize/settings {auto_downloads, pattern}`: organize new
/// downloads on their own, or stop.
async fn set_settings(State(o): State<Organizer>, b: Body<SettingsBody>) -> Response {
    let b = match body(b) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let o2 = o.clone();
    match tokio::task::spawn_blocking(move || o2.set_auto(b.auto_downloads, b.pattern.as_deref()))
        .await
    {
        Ok(Ok(())) => Json(json!({ "auto_downloads": o.auto() })).into_response(),
        Ok(Err(m)) => error(StatusCode::BAD_REQUEST, m),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct ExampleQuery {
    pattern: String,
}

/// `GET /api/organize/example?pattern=…`: the pattern checked, with where an
/// album song and a single would go.
async fn example(Query(q): Query<ExampleQuery>) -> Response {
    match Pattern::parse(&q.pattern) {
        Ok(p) => {
            let album = Fields {
                artist: "Otuka".into(),
                album: Some("Mirror Lake".into()),
                year: Some(2023),
                track: Some(3),
                disc: None,
                title: "Glass".into(),
            };
            let single = Fields {
                album: None,
                track: None,
                title: "Paper Moon".into(),
                ..album.clone()
            };
            Json(json!({
                "album": format!("{}.mp3", p.render(&album).join("\\")),
                "single": format!("{}.mp3", p.render(&single).join("\\")),
            }))
            .into_response()
        }
        Err(e) => error(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewBody {
    scope: Scope,
    pattern: String,
}

/// `POST /api/organize/preview {scope, pattern}`: where each song would go.
/// Reads tags; changes nothing.
async fn preview(State(o): State<Organizer>, b: Body<PreviewBody>) -> Response {
    let b = match body(b) {
        Ok(b) => b,
        Err(r) => return r,
    };
    match tokio::task::spawn_blocking(move || o.preview(&b.scope, &b.pattern)).await {
        Ok(Ok(plan)) => Json(plan).into_response(),
        Ok(Err(m)) => error(StatusCode::BAD_REQUEST, m),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunBody {
    scope: Scope,
    pattern: String,
    /// The songs (from the preview) the user kept ticked.
    only: Vec<i64>,
    #[serde(default = "yes")]
    remove_empty: bool,
}

fn yes() -> bool {
    true
}

fn run_error(e: RunError) -> Response {
    match e {
        RunError::Bad(m) => error(StatusCode::BAD_REQUEST, m),
        RunError::Busy => error(
            StatusCode::CONFLICT,
            "The library is being scanned or organized. Try again in a moment.",
        ),
        RunError::NotFound => error(StatusCode::NOT_FOUND, "There's no such run."),
        RunError::Failed(m) => error(StatusCode::INTERNAL_SERVER_ERROR, m),
    }
}

/// `POST /api/organize/run {scope, pattern, only, remove_empty}`: moves the
/// files. The moves are worked out again here; `only` just picks which.
async fn run(State(o): State<Organizer>, b: Body<RunBody>) -> Response {
    let b = match body(b) {
        Ok(b) => b,
        Err(r) => return r,
    };
    match tokio::task::spawn_blocking(move || o.run(&b.scope, &b.pattern, &b.only, b.remove_empty))
        .await
    {
        Ok(Ok(r)) => Json(r).into_response(),
        Ok(Err(e)) => run_error(e),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `POST /api/organize/runs/{id}/undo`: puts the run's files back.
async fn undo(State(o): State<Organizer>, Path(id): Path<i64>) -> Response {
    match tokio::task::spawn_blocking(move || o.undo(id)).await {
        Ok(Ok(r)) => Json(r).into_response(),
        Ok(Err(e)) => run_error(e),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
