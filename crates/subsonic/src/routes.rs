//! The Settings screen's routes, mounted under `/api/subsonic` on Murmur's
//! own server (this computer only), never on the one phones reach.

use std::sync::atomic::Ordering;

use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use murmur_core::http::error;
use murmur_core::settings;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{auth, lock, Reach, Subsonic};
use crate::{KEY_ON, KEY_PASSWORD, KEY_PORT, KEY_REACH, KEY_STREAMING, KEY_USER, MIN_PASSWORD};

pub fn router(s: Subsonic) -> Router {
    Router::new()
        .route("/", get(status))
        .route("/settings", put(change))
        .route("/password", post(new_password))
        .with_state(s)
}

async fn view(s: &Subsonic) -> Value {
    let c = s.settings();
    let port = s.listening().await;
    let links = |all: Vec<std::net::Ipv4Addr>| {
        all.iter()
            .map(|ip| format!("http://{ip}:{}", c.port))
            .collect::<Vec<_>>()
    };
    json!({
        "enabled": c.on,
        "username": c.username,
        "password": c.password,
        "port": c.port,
        "reach": c.reach,
        "streaming": c.streaming,
        "listening": port.is_some(),
        "problem": s.problem(),
        "addresses": links(auth::addresses()),
        // For away from home. Shown with what makes them work.
        "vpn_addresses": links(auth::vpn_addresses()),
        // Files still to be read for their genre and track number.
        "reading": s.inner.unread.load(Ordering::SeqCst),
        "last_app": lock(&s.inner.seen).clone(),
    })
}

/// `GET /api/subsonic`: the settings and whether phones can connect.
async fn status(State(s): State<Subsonic>) -> Response {
    Json(view(&s).await).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    enabled: Option<bool>,
    username: Option<String>,
    password: Option<String>,
    port: Option<u16>,
    reach: Option<Reach>,
    streaming: Option<bool>,
}

/// `PUT /api/subsonic/settings`, any of `enabled`, `username`, `password`,
/// `port`, `reach` (`home` or `anywhere`) and `streaming`. Turning it on
/// without a password makes one: it never runs without.
async fn change(State(s): State<Subsonic>, b: Result<Json<Change>, JsonRejection>) -> Response {
    let Json(b) = match b {
        Ok(b) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("those settings aren't right: {e}"),
            )
        }
    };
    let username = b.username.as_deref().map(str::trim);
    if username.is_some_and(|u| u.is_empty() || u.chars().count() > 50) {
        return error(StatusCode::BAD_REQUEST, "The username can't be empty.");
    }
    if let Some(p) = &b.password {
        if p.trim() != p || p.chars().count() < MIN_PASSWORD || p.len() > 200 {
            return error(
                StatusCode::BAD_REQUEST,
                format!("The password needs at least {MIN_PASSWORD} characters, with no space at either end."),
            );
        }
    }
    if let Some(p) = b.port {
        if p < 1024 || p == s.inner.ctx.config.port {
            return error(
                StatusCode::BAD_REQUEST,
                "Pick a port from 1024 to 65535 that Murmur isn't already using.",
            );
        }
    }
    let password = match (&b.password, b.enabled) {
        (Some(p), _) => Some(p.clone()),
        (None, Some(true)) if s.settings().password.is_empty() => match auth::new_password() {
            Ok(p) => Some(p),
            Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        },
        _ => None,
    };
    let saved = {
        let conn = s.inner.ctx.db.conn();
        (|| {
            if let Some(p) = &password {
                settings::set(&conn, KEY_PASSWORD, p)?;
            }
            if let Some(u) = username {
                settings::set(&conn, KEY_USER, &u)?;
            }
            if let Some(p) = b.port {
                settings::set(&conn, KEY_PORT, &p)?;
            }
            if let Some(r) = b.reach {
                settings::set(&conn, KEY_REACH, &r)?;
            }
            if let Some(x) = b.streaming {
                settings::set(&conn, KEY_STREAMING, &x)?;
            }
            // Last, so it's never on before the rest is saved.
            if let Some(on) = b.enabled {
                settings::set(&conn, KEY_ON, &on)?;
            }
            Ok::<(), rusqlite::Error>(())
        })()
    };
    if let Err(e) = saved {
        return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    s.apply().await;
    Json(view(&s).await).into_response()
}

/// `POST /api/subsonic/password`: makes a new password. Apps signed in with
/// the old one have to sign in again.
async fn new_password(State(s): State<Subsonic>) -> Response {
    let saved = auth::new_password().and_then(|p| {
        settings::set(&s.inner.ctx.db.conn(), KEY_PASSWORD, &p)?;
        Ok(())
    });
    if let Err(e) = saved {
        return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    s.apply().await;
    Json(view(&s).await).into_response()
}
