//! HTTP routes, mounted under `/api/downloads`.

use std::convert::Infallible;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{Stream, StreamExt};
use murmur_core::http::error;
use serde::Deserialize;
use serde_json::json;
use tokio_stream::wrappers::BroadcastStream;

use crate::{Downloads, Settings, SubmitError, Submitted};

pub fn router(d: Downloads) -> Router {
    Router::new()
        .route("/", post(submit))
        .route("/jobs", get(list_jobs))
        .route("/jobs/{id}", get(get_job))
        .route("/jobs/{id}/names", post(names))
        .route("/events", get(events))
        .route("/settings", get(get_settings).put(put_settings))
        .with_state(d)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmitBody {
    url: String,
}

async fn submit(
    State(d): State<Downloads>,
    body: Result<Json<SubmitBody>, JsonRejection>,
) -> Response {
    let Json(body) = match body {
        Ok(b) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected a JSON body like {{\"url\": \"...\"}}: {e}"),
            )
        }
    };
    match d.submit(&body.url).await {
        Ok(Submitted::Queued(job)) => (
            StatusCode::ACCEPTED,
            Json(json!({ "result": "queued", "job": job })),
        )
            .into_response(),
        Ok(Submitted::AlreadyQueued(job)) => {
            Json(json!({ "result": "already_queued", "job": job })).into_response()
        }
        Ok(Submitted::AlreadyDownloaded(track)) => {
            Json(json!({ "result": "already_downloaded", "track": track })).into_response()
        }
        Err(e @ SubmitError::Url(_)) => error(StatusCode::BAD_REQUEST, e.to_string()),
        Err(e @ SubmitError::ToolsMissing(_)) => {
            error(StatusCode::SERVICE_UNAVAILABLE, e.to_string())
        }
        Err(e @ SubmitError::Db(_)) => {
            tracing::error!("{e}");
            error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
        }
    }
}

async fn get_settings(State(d): State<Downloads>) -> Response {
    match d.settings() {
        Ok(s) => Json(s).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn put_settings(
    State(d): State<Downloads>,
    body: Result<Json<Settings>, JsonRejection>,
) -> Response {
    let Json(s) = match body {
        Ok(b) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!(
                    "expected a JSON body like {{\"on_add\": \"ask\"}} (ask, always or never): {e}"
                ),
            )
        }
    };
    match d.set_settings(s) {
        Ok(s) => Json(s).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct ListQuery {
    limit: Option<u32>,
}

async fn list_jobs(State(d): State<Downloads>, Query(q): Query<ListQuery>) -> Response {
    match d.jobs(q.limit.unwrap_or(100).min(1000)) {
        Ok(jobs) => Json(json!({ "jobs": jobs })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn get_job(State(d): State<Downloads>, Path(id): Path<i64>) -> Response {
    match d.job(id) {
        Ok(Some(job)) => Json(job).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, format!("no job {id}")),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamesBody {
    action: crate::cleanup::Action,
}

/// `POST /api/downloads/jobs/{id}/names` with `{"action": "undo" | "apply" | "dismiss"}`.
async fn names(
    State(d): State<Downloads>,
    Path(id): Path<i64>,
    body: Result<Json<NamesBody>, JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            "expected a JSON body like {\"action\": \"undo\"} (undo, apply or dismiss)",
        );
    };
    // Writing tags is file work.
    let r = tokio::task::spawn_blocking(move || d.act_on_names(id, b.action)).await;
    match r {
        Ok(Ok((job, track))) => Json(json!({ "job": job, "track": track })).into_response(),
        Ok(Err(e @ crate::cleanup::ActionError::NotFound(_))) => {
            error(StatusCode::NOT_FOUND, e.to_string())
        }
        Ok(Err(e @ crate::cleanup::ActionError::Conflict(_))) => {
            error(StatusCode::CONFLICT, e.to_string())
        }
        Ok(Err(e)) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// Server-sent events: one `job` event with the full job each time a job changes.
async fn events(State(d): State<Downloads>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let stream = BroadcastStream::new(d.subscribe()).filter_map(|msg| async move {
        // A slow client that falls behind just skips to newer updates.
        let job = msg.ok()?;
        Some(Ok(Event::default().event("job").json_data(&job).ok()?))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}
