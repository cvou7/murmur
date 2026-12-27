//! HTTP routes, mounted under `/api/stats`.
//!
//! - `GET /?from=&to=`: the report for plays from `from` up to (not
//!   including) `to`, both Unix seconds and both optional. No `from` means
//!   all time.
//! - `GET /days?ranges=from:to,from:to`: what was played and added in each
//!   range (the same day of earlier years, worked out by the UI).

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use murmur_core::http::error;
use serde::Deserialize;

use crate::Stats;

pub fn router(s: Stats) -> Router {
    Router::new()
        .route("/", get(stats))
        .route("/days", get(days))
        .with_state(s)
}

#[derive(Deserialize)]
struct Period {
    from: Option<i64>,
    to: Option<i64>,
}

async fn stats(State(s): State<Stats>, Query(p): Query<Period>) -> Response {
    if let (Some(from), Some(to)) = (p.from, p.to) {
        if from >= to {
            return error(StatusCode::BAD_REQUEST, "`from` has to be before `to`");
        }
    }
    match crate::report(&s.db.conn(), p.from, p.to) {
        Ok(r) => Json(r).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// Most days one request asks about.
const MAX_DAYS: usize = 100;

#[derive(Deserialize)]
struct Ranges {
    ranges: String,
}

fn parse(ranges: &str) -> Option<Vec<(i64, i64)>> {
    ranges
        .split(',')
        .map(|r| {
            let (from, to) = r.split_once(':')?;
            let (from, to) = (from.parse().ok()?, to.parse().ok()?);
            (from < to).then_some((from, to))
        })
        .collect()
}

async fn days(State(s): State<Stats>, Query(q): Query<Ranges>) -> Response {
    let Some(ranges) = parse(&q.ranges).filter(|r| r.len() <= MAX_DAYS) else {
        return error(StatusCode::BAD_REQUEST, "expected ranges=from:to,from:to");
    };
    match crate::days(&s.db.conn(), &ranges) {
        Ok(d) => Json(serde_json::json!({ "days": d })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
