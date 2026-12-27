//! HTTP routes, mounted under `/api/musicbee`.

use std::path::{Path, PathBuf};

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use serde::Deserialize;
use serde_json::json;

use crate::store::{self, Record};
use crate::{preview, MusicBee};

pub fn router(m: MusicBee) -> Router {
    Router::new()
        .route("/", get(status))
        .route("/preview", post(make_preview))
        .route("/imports", post(save))
        .route("/imports/{id}/undo", post(undo))
        .with_state(m)
}

fn shown(p: Option<PathBuf>) -> Option<String> {
    p.map(|p| p.display().to_string())
}

/// `GET /api/musicbee`: where MusicBee's files were found, and the last import.
async fn status(State(m): State<MusicBee>) -> Response {
    let last = match store::last(&m.db.conn()) {
        Ok(l) => l,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let dir = m.cfg.playlists.clone().filter(|p| p.is_dir());
    Json(json!({
        "xml": shown(m.cfg.find_xml()),
        "playlists_dir": shown(dir),
        "last": last,
    }))
    .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewBody {
    xml: Option<String>,
    playlists_dir: Option<String>,
}

/// Only full paths to an existing `.xml` file, or an existing folder. They're
/// only read.
fn check_xml(p: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(p);
    let is_xml = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("xml"));
    if p.len() > 1024 || !path.is_absolute() || !is_xml || !path.is_file() {
        return Err(format!("{p} isn't an .xml file"));
    }
    Ok(path)
}

fn check_dir(p: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(p);
    if p.len() > 1024 || !path.is_absolute() || !path.is_dir() {
        return Err(format!("{p} isn't a folder"));
    }
    Ok(path)
}

/// `POST /api/musicbee/preview {"xml": "...", "playlists_dir": "..."}`:
/// what an import would bring in. Saves nothing.
async fn make_preview(
    State(m): State<MusicBee>,
    b: Result<Json<PreviewBody>, JsonRejection>,
) -> Response {
    let b = match b {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"xml\", \"playlists_dir\"}}: {e}"),
            )
        }
    };
    let xml = match b
        .xml
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(check_xml)
        .transpose()
    {
        Ok(x) => x,
        Err(e) => return error(StatusCode::BAD_REQUEST, e),
    };
    let dir = match b
        .playlists_dir
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(check_dir)
        .transpose()
    {
        Ok(d) => d,
        Err(e) => return error(StatusCode::BAD_REQUEST, e),
    };
    if xml.is_none() && dir.is_none() {
        return error(
            StatusCode::BAD_REQUEST,
            "pick MusicBee's library file or its playlists folder",
        );
    }
    let db = m.db.clone();
    let r = tokio::task::spawn_blocking(move || {
        preview::build(&db.conn(), xml.as_deref(), dir.as_deref().map(Path::new))
    })
    .await;
    match r {
        Ok(Ok(p)) => Json(p).into_response(),
        Ok(Err(e)) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `POST /api/musicbee/imports {record}`: after the UI saved the ratings,
/// playlists and counts, records them and changes the dates added.
async fn save(State(m): State<MusicBee>, b: Result<Json<Record>, JsonRejection>) -> Response {
    let rec = match b {
        Ok(Json(r)) => r,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected an import record: {e}"),
            )
        }
    };
    match store::save(&mut m.db.conn(), rec) {
        Ok(i) => (StatusCode::CREATED, Json(i)).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `POST /api/musicbee/imports/{id}/undo`: puts the dates back and marks it
/// undone. Returns the record so the UI can undo the rest.
async fn undo(State(m): State<MusicBee>, UrlPath(id): UrlPath<i64>) -> Response {
    match store::undo(&mut m.db.conn(), id) {
        Ok(Some(i)) => Json(i).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, format!("no import {id}")),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
