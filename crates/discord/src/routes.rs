//! HTTP routes, mounted under `/api/discord`.

use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use murmur_core::http::error;
use murmur_core::settings;
use serde::Deserialize;
use serde_json::json;

use crate::{Discord, BUILT_IN_APP_ID, KEY_CLIENT, KEY_ON};

pub fn router(d: Discord) -> Router {
    Router::new()
        .route("/", get(status))
        .route("/settings", put(set_settings))
        .with_state(d)
}

fn view(d: &Discord) -> serde_json::Value {
    let s = d.status();
    json!({
        "enabled": d.enabled(),
        "client_id": d.client_id(),
        "built_in": !BUILT_IN_APP_ID.is_empty(),
        "connected": s.connected,
        "error": s.error,
        "showing": s.showing,
        "hidden": s.hidden,
    })
}

async fn status(State(d): State<Discord>) -> Response {
    Json(view(&d)).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    enabled: Option<bool>,
    /// An empty one clears it.
    client_id: Option<String>,
}

/// `PUT /api/discord/settings {"enabled": true, "client_id": "123…"}`, either or both.
async fn set_settings(
    State(d): State<Discord>,
    b: Result<Json<Change>, JsonRejection>,
) -> Response {
    let Json(b) = match b {
        Ok(b) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"enabled\": true, \"client_id\": \"...\"}}: {e}"),
            )
        }
    };
    let id = b.client_id.as_deref().map(str::trim);
    // An application ID is a long number; anything else is a typo.
    if let Some(id) = id {
        if !id.is_empty() && !(15..=25).contains(&id.len())
            || !id.chars().all(|c| c.is_ascii_digit())
        {
            return error(
                StatusCode::BAD_REQUEST,
                "an application ID is a number of about 18 digits, from your Discord developer page",
            );
        }
    }
    {
        let conn = d.db().conn();
        let result = (|| {
            if let Some(on) = b.enabled {
                settings::set(&conn, KEY_ON, &on)?;
            }
            if let Some(id) = id {
                settings::set(&conn, KEY_CLIENT, &id)?;
            }
            Ok::<(), rusqlite::Error>(())
        })();
        if let Err(e) = result {
            return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
        }
    }
    d.changed();
    // The worker looks at the new settings in a moment; the answer says what was saved.
    Json(view(&d)).into_response()
}
