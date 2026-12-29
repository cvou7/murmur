//! The one-time welcome a new install shows: where its music is, where
//! downloads go and whether added songs download. Installs that already had a
//! database are never offered it. The tour of the app that follows is kept the
//! same way, apart, so it can be finished or skipped on its own.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use murmur_core::http::error;
use murmur_core::{settings, Database};
use serde::Deserialize;
use serde_json::json;

use crate::App;

const KEY: &str = "core.welcome";
const TOUR: &str = "core.tour";
/// The newest version whose changes this install has been shown.
const SEEN: &str = "core.whats_new";

/// Remembers that this new install hasn't been welcomed yet, so closing the
/// app halfway through shows it again.
pub fn offer(db: &Database) {
    for key in [KEY, TOUR] {
        if let Err(e) = settings::set(&db.conn(), key, &true) {
            tracing::warn!("couldn't keep the welcome for the first start: {e}");
        }
    }
}

/// `GET /api/welcome` → `{"pending": true, "tour": true}`: each until it has
/// been closed once.
pub async fn status(State(app): State<App>) -> Response {
    let conn = app.ctx.db.conn();
    let owed = |key| settings::get::<bool>(&conn, key).map(|v| v == Some(true));
    match owed(KEY).and_then(|pending| Ok((pending, owed(TOUR)?))) {
        Ok((pending, tour)) => Json(json!({ "pending": pending, "tour": tour })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `DELETE /api/welcome`: it's been seen.
pub async fn done(State(app): State<App>) -> Response {
    close(&app, KEY, "pending")
}

/// `DELETE /api/welcome/tour`: the tour was finished or skipped.
pub async fn tour_done(State(app): State<App>) -> Response {
    close(&app, TOUR, "tour")
}

fn close(app: &App, key: &str, field: &str) -> Response {
    match settings::set(&app.ctx.db.conn(), key, &false) {
        Ok(()) => Json(json!({ field: false })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `GET /api/whats-new` → `{"seen": "1.1.0", "fresh": false}`: the version whose
/// changes were last shown (null before the first time), and whether this is a
/// new install, which has nothing to be told about.
pub async fn whats_new(State(app): State<App>) -> Response {
    let conn = app.ctx.db.conn();
    let read = settings::get::<String>(&conn, SEEN)
        .and_then(|seen| Ok((seen, settings::get::<bool>(&conn, KEY)? == Some(true))));
    match read {
        Ok((seen, fresh)) => Json(json!({ "seen": seen, "fresh": fresh })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
pub struct Seen {
    version: String,
}

/// `PUT /api/whats-new`: the changes up to this version have been seen.
pub async fn whats_new_seen(State(app): State<App>, Json(body): Json<Seen>) -> Response {
    let v = body.version;
    let plain = v.len() <= 32
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-+".contains(c));
    if v.is_empty() || !plain {
        return error(StatusCode::BAD_REQUEST, "that isn't a version number");
    }
    match settings::set(&app.ctx.db.conn(), SEEN, &v) {
        Ok(()) => Json(json!({ "seen": v })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
