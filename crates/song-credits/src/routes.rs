//! HTTP routes, mounted under `/api/song_credits`.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use murmur_core::http::error;
use serde::Deserialize;
use serde_json::json;

use crate::{Error, SongCredits, SongRef};

pub fn router(c: SongCredits) -> Router {
    Router::new()
        .route("/song", get(song))
        .route("/settings", get(get_settings).put(put_settings))
        .with_state(c)
}

#[derive(Deserialize)]
struct SongQuery {
    track_id: Option<i64>,
    url: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    duration: Option<f64>,
    refresh: Option<u8>,
}

/// `GET /song?track_id=…` or `?url=…&title=…&artist=…&duration=…`.
async fn song(State(c): State<SongCredits>, Query(q): Query<SongQuery>) -> Response {
    let r = SongRef {
        track_id: q.track_id,
        url: q.url,
        title: q.title,
        artist: q.artist,
        duration: q.duration,
    };
    match c.credits(&r, q.refresh == Some(1)).await {
        Ok(a) => Json(a).into_response(),
        Err(Error::Off) => error(StatusCode::CONFLICT, "song credits are turned off"),
        Err(Error::NotFound(m)) => error(StatusCode::NOT_FOUND, m),
        Err(Error::Invalid(m)) => error(StatusCode::BAD_REQUEST, m),
        Err(Error::Db(m)) => error(StatusCode::INTERNAL_SERVER_ERROR, m),
    }
}

fn settings_of(c: &SongCredits) -> Response {
    match c.enabled() {
        Ok(enabled) => Json(json!({ "enabled": enabled })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn get_settings(State(c): State<SongCredits>) -> Response {
    settings_of(&c)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    enabled: bool,
}

async fn put_settings(
    State(c): State<SongCredits>,
    body: Result<Json<Settings>, JsonRejection>,
) -> Response {
    let on = match body {
        Ok(Json(s)) => s.enabled,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"enabled\"}}: {e}"),
            )
        }
    };
    if let Err(e) = c.set_enabled(on) {
        return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    settings_of(&c)
}
