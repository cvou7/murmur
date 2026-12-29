//! HTTP routes, mounted under `/api/library`.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;

use crate::Library;

/// The biggest file one drop can bring (a long WAV).
const IMPORT_LIMIT: usize = 1024 * 1024 * 1024;

pub fn router(l: Library) -> Router {
    Router::new()
        .route("/", get(status))
        .route("/scan", post(scan))
        .route("/check", get(check))
        .route(
            "/import",
            post(import).layer(axum::extract::DefaultBodyLimit::max(IMPORT_LIMIT)),
        )
        .route("/add-paths", post(add_paths))
        .route("/swap-file", post(swap_file))
        .route("/folders", axum::routing::put(set_folders))
        .route("/folders/songs", get(folder_songs))
        .with_state(l)
}

/// `GET /api/library`: the folders, whether a scan runs, and the last scan.
async fn status(State(l): State<Library>) -> Response {
    Json(l.status()).into_response()
}

/// `POST /api/library/scan`: starts a scan (only new files are read).
async fn scan(State(l): State<Library>) -> Response {
    let started = l.scan_in_background();
    (
        StatusCode::ACCEPTED,
        Json(json!({ "started": started, "status": l.status() })),
    )
        .into_response()
}

/// `GET /api/library/check`: songs whose file is missing. Listed
/// only: nothing is removed from here.
async fn check(State(l): State<Library>) -> Response {
    match crate::check::report(&l.db().conn()) {
        Ok(r) => Json(r).into_response(),
        Err(e) => murmur_core::http::error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FoldersBody {
    folders: Vec<String>,
    /// Hide the songs of folders taken off the list.
    #[serde(default)]
    hide_removed: bool,
}

#[derive(serde::Deserialize)]
struct FolderQuery {
    path: String,
}

/// `GET /api/library/folders/songs?path=…`: how many songs have a file in
/// that folder, for "Hide its N songs?".
async fn folder_songs(
    State(l): State<Library>,
    axum::extract::Query(q): axum::extract::Query<FolderQuery>,
) -> Response {
    let l2 = l.clone();
    match tokio::task::spawn_blocking(move || l2.songs_in_folder(&q.path)).await {
        Ok(Ok(ids)) => Json(json!({ "songs": ids.len() })).into_response(),
        Ok(Err(e)) => murmur_core::http::error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        Err(e) => murmur_core::http::error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `PUT /api/library/folders {"folders": ["D:/Music/Library"]}`: the
/// folders to read (only read), saved, then scanned.
async fn set_folders(
    State(l): State<Library>,
    b: Result<Json<FoldersBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let b = match b {
        Ok(Json(b)) => b,
        Err(e) => {
            return murmur_core::http::error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"folders\": [..]}}: {e}"),
            )
        }
    };
    if b.folders.len() > 50 {
        return murmur_core::http::error(StatusCode::BAD_REQUEST, "that's too many folders");
    }
    let l2 = l.clone();
    match tokio::task::spawn_blocking(move || l2.set_folders(b.folders, b.hide_removed)).await {
        Ok(Ok(s)) => Json(s).into_response(),
        Ok(Err(m)) => murmur_core::http::error(StatusCode::BAD_REQUEST, m),
        Err(e) => murmur_core::http::error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(serde::Deserialize)]
struct ImportQuery {
    name: String,
}

/// `POST /api/library/import?name=song.mp3` with the file as the body: a file
/// dropped on the app. It is copied into the library's `Dropped` folder and
/// added as a song; `{"track_id": 12}`.
async fn import(
    State(l): State<Library>,
    axum::extract::Query(q): axum::extract::Query<ImportQuery>,
    body: axum::body::Bytes,
) -> Response {
    match tokio::task::spawn_blocking(move || l.import_dropped(&q.name, &body)).await {
        Ok(Ok(id)) => Json(json!({ "track_id": id })).into_response(),
        Ok(Err(e)) => murmur_core::http::error(StatusCode::BAD_REQUEST, e),
        Err(e) => murmur_core::http::error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SwapBody {
    track_id: i64,
    path: String,
}

/// `POST /api/library/swap-file {"track_id": 12, "path": "C:/Music/a.opus"}`:
/// the song plays that file from now on and keeps everything else. No file is
/// changed or moved. `{"old_path": "C:/Music/a.flac"}`, which swaps it back.
async fn swap_file(
    State(l): State<Library>,
    b: Result<Json<SwapBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    use crate::scan::SwapError;
    use murmur_core::http::error;
    let Json(b) = match b {
        Ok(b) => b,
        Err(e) => return error(StatusCode::BAD_REQUEST, e.body_text()),
    };
    match tokio::task::spawn_blocking(move || l.swap_file(b.track_id, &b.path)).await {
        Ok(Some(Ok(old))) => Json(json!({ "old_path": old })).into_response(),
        Ok(Some(Err(SwapError::NoSong))) => {
            error(StatusCode::NOT_FOUND, "no song with a file by that ID")
        }
        Ok(Some(Err(SwapError::Unfit(why)))) => error(StatusCode::BAD_REQUEST, why),
        Ok(Some(Err(SwapError::Taken))) => {
            error(StatusCode::CONFLICT, "another song plays that file")
        }
        Ok(Some(Err(SwapError::Db(e)))) => error(StatusCode::INTERNAL_SERVER_ERROR, e),
        Ok(None) => error(
            StatusCode::SERVICE_UNAVAILABLE,
            "the library is busy; try again in a moment",
        ),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PathsBody {
    paths: Vec<String>,
}

/// `POST /api/library/add-paths {"paths": ["C:/Music/demo.wav"]}`: files
/// dropped on the app, added where they are (read only, never copied).
/// `{"track_ids": [12], "skipped": 0}`.
async fn add_paths(
    State(l): State<Library>,
    b: Result<Json<PathsBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Json(b) = match b {
        Ok(b) => b,
        Err(e) => return murmur_core::http::error(StatusCode::BAD_REQUEST, e.body_text()),
    };
    match tokio::task::spawn_blocking(move || l.add_in_place(&b.paths)).await {
        Ok((ids, skipped)) => Json(json!({ "track_ids": ids, "skipped": skipped })).into_response(),
        Err(e) => murmur_core::http::error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
