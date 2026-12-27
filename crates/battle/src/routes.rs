//! HTTP routes, mounted under `/api/battle`.
//!
//! - `GET /`: every battle, newest first (no items).
//! - `GET /open?source=`: the unfinished battle started from `source`, or
//!   `{"battle": null}`.
//! - `POST /` `{"kind": "songs"|"albums", "title", "source", "items": [{..}]}`:
//!   starts a battle.
//! - `GET /{id}`: the battle, its ranking and the pair to show now.
//! - `POST /{id}/pick` `{"a", "b", "winner": a | b | null}`: a pick (null skips).
//! - `POST /{id}/undo`: takes back the last pick.
//! - `POST /{id}/finish`: done with it.
//! - `DELETE /{id}`.
//! - `POST /{id}/suggest` `{"anchors": [{"index", "rating"}]}`: suggested
//!   ratings for every item, given the ones already rated. Nothing is saved.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::store::{self, Error, Kind};
use crate::Battle;

pub fn router(b: Battle) -> Router {
    Router::new()
        .route("/", get(list).post(create))
        .route("/open", get(open))
        .route("/{id}", get(one).delete(remove))
        .route("/{id}/pick", post(pick))
        .route("/{id}/undo", post(undo))
        .route("/{id}/finish", post(finish))
        .route("/{id}/suggest", post(suggest))
        .with_state(b)
}

fn fail(e: Error) -> Response {
    match e {
        Error::NotFound(m) => error(StatusCode::NOT_FOUND, m),
        Error::Invalid(m) => error(StatusCode::BAD_REQUEST, m),
        Error::Db(m) => error(StatusCode::INTERNAL_SERVER_ERROR, m),
    }
}

fn view(r: store::Result<store::View>) -> Response {
    match r {
        Ok(v) => Json(json!({ "battle": v })).into_response(),
        Err(e) => fail(e),
    }
}

fn bad(expected: &str, e: JsonRejection) -> Response {
    error(StatusCode::BAD_REQUEST, format!("expected {expected}: {e}"))
}

async fn list(State(b): State<Battle>) -> Response {
    match store::list(&b.db.conn()) {
        Ok(v) => Json(json!({ "battles": v })).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct Source {
    source: String,
}

async fn open(State(b): State<Battle>, Query(q): Query<Source>) -> Response {
    match store::open_for(&b.db.conn(), &q.source) {
        Ok(v) => Json(json!({ "battle": v })).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateBody {
    kind: Kind,
    title: String,
    source: String,
    items: Vec<Value>,
}

async fn create(
    State(b): State<Battle>,
    body: Result<Json<CreateBody>, JsonRejection>,
) -> Response {
    let c = match body {
        Ok(Json(c)) => c,
        Err(e) => {
            return bad(
                "{\"kind\": \"songs\", \"title\", \"source\", \"items\": [..]}",
                e,
            )
        }
    };
    match store::create(&mut b.db.conn(), c.kind, &c.title, &c.source, &c.items) {
        Ok(v) => (StatusCode::CREATED, Json(json!({ "battle": v }))).into_response(),
        Err(e) => fail(e),
    }
}

async fn one(State(b): State<Battle>, Path(id): Path<i64>) -> Response {
    view(store::get(&b.db.conn(), id))
}

async fn remove(State(b): State<Battle>, Path(id): Path<i64>) -> Response {
    match store::delete(&b.db.conn(), id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PickBody {
    a: usize,
    b: usize,
    winner: Option<usize>,
}

async fn pick(
    State(b): State<Battle>,
    Path(id): Path<i64>,
    body: Result<Json<PickBody>, JsonRejection>,
) -> Response {
    let p = match body {
        Ok(Json(p)) => p,
        Err(e) => return bad("{\"a\", \"b\", \"winner\"}", e),
    };
    view(store::pick(&mut b.db.conn(), id, p.a, p.b, p.winner))
}

async fn undo(State(b): State<Battle>, Path(id): Path<i64>) -> Response {
    view(store::undo(&mut b.db.conn(), id))
}

async fn finish(State(b): State<Battle>, Path(id): Path<i64>) -> Response {
    view(store::finish(&b.db.conn(), id))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Anchor {
    index: usize,
    rating: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SuggestBody {
    #[serde(default)]
    anchors: Vec<Anchor>,
}

async fn suggest(
    State(b): State<Battle>,
    Path(id): Path<i64>,
    body: Result<Json<SuggestBody>, JsonRejection>,
) -> Response {
    let s = match body {
        Ok(Json(s)) => s,
        Err(e) => return bad("{\"anchors\": [{\"index\", \"rating\"}]}", e),
    };
    let anchors: Vec<(usize, f64)> = s.anchors.iter().map(|a| (a.index, a.rating)).collect();
    match store::suggest(&b.db.conn(), id, &anchors) {
        Ok(v) => Json(json!({ "ratings": v })).into_response(),
        Err(e) => fail(e),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::Request;
    use murmur_core::{Database, Module};
    use tower::ServiceExt;

    use super::*;

    async fn call(b: &Battle, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        let body = match body {
            Some(v) => {
                req = req.header("content-type", "application/json");
                Body::from(v.to_string())
            }
            None => Body::empty(),
        };
        let res = b.router().oneshot(req.body(body).unwrap()).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    fn setup() -> Battle {
        Battle::start_with(Arc::new(Database::open_in_memory().unwrap())).unwrap()
    }

    #[tokio::test]
    async fn a_whole_battle() {
        let b = setup();
        let items: Vec<Value> = (0..3).map(|i| json!({"title": format!("s{i}")})).collect();
        let (s, v) = call(
            &b,
            "POST",
            "/",
            Some(json!({"kind": "songs", "title": "LP", "source": "release:x", "items": items})),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let id = v["battle"]["id"].as_i64().unwrap();
        assert_eq!(v["battle"]["target"], 3);

        let (_, v) = call(&b, "GET", "/open?source=release:x", None).await;
        assert_eq!(v["battle"]["id"], id);
        assert_eq!(v["battle"]["picks"], 0);

        // Pick the lower index every time until every pair is met.
        let (_, got) = call(&b, "GET", &format!("/{id}"), None).await;
        let mut cur = got["battle"].clone();
        while let Some(p) = cur["pair"].as_array().cloned() {
            let (a, c) = (p[0].as_u64().unwrap(), p[1].as_u64().unwrap());
            let (s, v) = call(
                &b,
                "POST",
                &format!("/{id}/pick"),
                Some(json!({"a": a, "b": c, "winner": a.min(c)})),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            cur = v["battle"].clone();
        }
        assert_eq!(cur["picks"], 3);
        assert_eq!(cur["ranking"][0]["index"], 0);
        assert_eq!(cur["ranking"][2]["index"], 2);

        let (_, v) = call(
            &b,
            "POST",
            &format!("/{id}/suggest"),
            Some(json!({"anchors": [{"index": 0, "rating": 8.0}]})),
        )
        .await;
        assert_eq!(v["ratings"][0], 8.0);
        assert!(v["ratings"][2].as_f64().unwrap() < 8.0);

        let (_, v) = call(&b, "POST", &format!("/{id}/undo"), None).await;
        assert_eq!(v["battle"]["picks"], 2);
        let (_, v) = call(&b, "POST", &format!("/{id}/finish"), None).await;
        assert_eq!(v["battle"]["finished"], true);
        let (_, v) = call(&b, "GET", "/open?source=release:x", None).await;
        assert_eq!(v["battle"], Value::Null);
        let (s, _) = call(&b, "DELETE", &format!("/{id}"), None).await;
        assert_eq!(s, StatusCode::NO_CONTENT);
        let (s, _) = call(&b, "GET", &format!("/{id}"), None).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn bad_requests_say_why() {
        let b = setup();
        let (s, _) = call(
            &b,
            "POST",
            "/",
            Some(json!({"kind": "songs", "title": "x", "source": "s", "items": [{}]})),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        let (s, _) = call(
            &b,
            "POST",
            "/",
            Some(json!({"kind": "playlists", "title": "x", "source": "s", "items": [{}, {}]})),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        let (s, _) = call(
            &b,
            "POST",
            "/9/pick",
            Some(json!({"a": 0, "b": 1, "winner": 0})),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }
}
