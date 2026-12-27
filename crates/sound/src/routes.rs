//! HTTP routes, mounted under `/api/sound`.

use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use murmur_core::http::error;
use serde::Deserialize;
use serde_json::json;

use crate::{Change, Settings, Sound};

pub fn router(s: Sound) -> Router {
    Router::new()
        .route("/", get(read))
        .route("/settings", put(change))
        .route("/practice", post(practice))
        .with_state(s)
}

/// The choices, with `normalizing`: whether loudness is evened out now.
fn view(sound: &Sound, s: Settings) -> Response {
    let normalizing = sound.normalizing(&s);
    let mut v = json!(s);
    v["normalizing"] = json!(normalizing);
    Json(v).into_response()
}

async fn read(State(s): State<Sound>) -> Response {
    let now = s.settings();
    view(&s, now)
}

fn bad(expected: &str, e: JsonRejection) -> Response {
    error(
        StatusCode::BAD_REQUEST,
        format!("expected a JSON body like {expected}: {e}"),
    )
}

async fn change(State(s): State<Sound>, b: Result<Json<Change>, JsonRejection>) -> Response {
    match b {
        Ok(Json(c)) => match s.update(c) {
            Ok(now) => view(&s, now),
            Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        },
        Err(e) => bad(r#"{"speed": 1.25}"#, e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Practice {
    speed: Option<f64>,
}

async fn practice(State(s): State<Sound>, b: Result<Json<Practice>, JsonRejection>) -> Response {
    match b {
        Ok(Json(p)) => {
            s.practice(p.speed);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => bad(r#"{"speed": 0.75}"#, e),
    }
}
