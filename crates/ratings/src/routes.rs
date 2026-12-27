//! HTTP routes, mounted under `/api/ratings`.
//!
//! - `GET /`: every rated or "don't count" song.
//! - `POST /` `{"track_ids": [..], "rating": 7.4 | null, "counts": bool}`:
//!   rates songs (or clears their rating) and sets "don't count", all or
//!   nothing. Leave out what shouldn't change.
//! - `POST /each` `{"ratings": [{"track_id", "rating"}]}`: a rating of its
//!   own for each song, all or nothing (battle mode's suggestions).
//! - `POST /release` `{"songs": [{"track_id", "duration"}]}`: a release's
//!   score from its full track list.
//! - `GET /artist?name=`: an artist's score from their library songs.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use serde::{Deserialize, Deserializer};
use serde_json::json;

use crate::store::{self, Change, Error, ReleaseSong};
use crate::Ratings;

/// Most songs one request may change or score.
const MAX_SONGS: usize = 5000;

pub fn router(r: Ratings) -> Router {
    Router::new()
        .route("/", get(list).post(set))
        .route("/each", post(set_each))
        .route("/release", post(release))
        .route("/artist", get(artist))
        .with_state(r)
}

fn fail(e: Error) -> Response {
    match e {
        Error::NotFound(m) => error(StatusCode::NOT_FOUND, m),
        Error::Invalid(m) => error(StatusCode::BAD_REQUEST, m),
        Error::Db(m) => error(StatusCode::INTERNAL_SERVER_ERROR, m),
    }
}

async fn list(State(r): State<Ratings>) -> Response {
    match store::all(&r.db.conn()) {
        Ok(v) => Json(json!({ "ratings": v })).into_response(),
        Err(e) => fail(e),
    }
}

/// Tells a `null` rating (clear it) from a missing one (leave it).
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<f64>>, D::Error> {
    Option::<f64>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetBody {
    track_ids: Vec<i64>,
    #[serde(default, deserialize_with = "present")]
    rating: Option<Option<f64>>,
    counts: Option<bool>,
}

async fn set(State(r): State<Ratings>, body: Result<Json<SetBody>, JsonRejection>) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"track_ids\": [..], \"rating\": 7.4}}: {e}"),
            )
        }
    };
    if b.track_ids.len() > MAX_SONGS {
        return error(StatusCode::BAD_REQUEST, "too many songs at once");
    }
    let rating = match b.rating {
        None => None,
        Some(None) => Some(None),
        Some(Some(v)) => match store::tenths(v) {
            // There is no 0.0: rating a song 0 clears it.
            Ok(0) => Some(None),
            Ok(t) => Some(Some(t)),
            Err(e) => return fail(e),
        },
    };
    let change = Change {
        rating,
        counts: b.counts,
    };
    match store::set(&mut r.db.conn(), &b.track_ids, &change) {
        Ok(v) => Json(json!({ "ratings": v })).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EachRating {
    track_id: i64,
    rating: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EachBody {
    ratings: Vec<EachRating>,
}

async fn set_each(
    State(r): State<Ratings>,
    body: Result<Json<EachBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"ratings\": [{{\"track_id\", \"rating\"}}]}}: {e}"),
            )
        }
    };
    if b.ratings.len() > MAX_SONGS {
        return error(StatusCode::BAD_REQUEST, "too many songs at once");
    }
    let mut each = Vec::with_capacity(b.ratings.len());
    for e in &b.ratings {
        match store::tenths(e.rating) {
            // The lowest rating is 0.1; there is no 0.0.
            Ok(t) => each.push((e.track_id, t.max(1))),
            Err(err) => return fail(err),
        }
    }
    match store::set_each(&mut r.db.conn(), &each) {
        Ok(v) => Json(json!({ "ratings": v })).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct ReleaseBody {
    songs: Vec<ReleaseSong>,
}

async fn release(
    State(r): State<Ratings>,
    body: Result<Json<ReleaseBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"songs\": [{{\"track_id\", \"duration\"}}]}}: {e}"),
            )
        }
    };
    if b.songs.len() > MAX_SONGS {
        return error(StatusCode::BAD_REQUEST, "too many songs at once");
    }
    match store::release_score(&r.db.conn(), &b.songs) {
        Ok(s) => Json(s).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct ArtistQuery {
    name: String,
}

async fn artist(State(r): State<Ratings>, Query(q): Query<ArtistQuery>) -> Response {
    if q.name.len() > 500 {
        return error(StatusCode::BAD_REQUEST, "that name is too long");
    }
    match store::artist_score(&r.db.conn(), &q.name) {
        Ok(s) => Json(s).into_response(),
        Err(e) => fail(e),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::Request;
    use murmur_core::{Database, Module};
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;

    async fn call(
        r: &Ratings,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        let body = match body {
            Some(b) => {
                req = req.header("content-type", "application/json");
                Body::from(b.to_string())
            }
            None => Body::empty(),
        };
        let res = r.router().oneshot(req.body(body).unwrap()).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    fn setup() -> Ratings {
        let db = Arc::new(Database::open_in_memory().unwrap());
        for (title, album) in [("a", "LP"), ("b", "LP")] {
            db.conn()
                .execute(
                    "INSERT INTO tracks (source, title, artist, album, duration) VALUES ('local', ?1, 'Otuka', ?2, 200)",
                    [title, album],
                )
                .unwrap();
        }
        Ratings::start_with(db).unwrap()
    }

    #[tokio::test]
    async fn rate_clear_and_score() {
        let r = setup();
        let (s, v) = call(
            &r,
            "POST",
            "/",
            Some(json!({"track_ids": [1], "rating": 7.4})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(v["ratings"][0]["rating"], 7.4);

        let (s, v) = call(&r, "POST", "/release", Some(json!({"songs": [
            {"track_id": 1, "duration": 200}, {"track_id": 2, "duration": 200}, {"track_id": null, "duration": 100}
        ]}))).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v, json!({"score": 7.4, "rated": 1, "total": 3}));

        // "Don't count" leaves the rating alone.
        call(
            &r,
            "POST",
            "/",
            Some(json!({"track_ids": [2], "rating": 5, "counts": false})),
        )
        .await;
        let (_, v) = call(&r, "GET", "/artist?name=otuka", None).await;
        assert_eq!(v["score"], 7.4);
        assert_eq!(
            v["albums"][0],
            json!({"album": "LP", "score": 7.4, "rated": 1, "total": 1})
        );

        // null clears; leaving rating out keeps it.
        call(
            &r,
            "POST",
            "/",
            Some(json!({"track_ids": [2], "counts": true})),
        )
        .await;
        let (_, v) = call(&r, "GET", "/", None).await;
        assert_eq!(
            v["ratings"][1],
            json!({"track_id": 2, "rating": 5.0, "counts": true})
        );
        call(
            &r,
            "POST",
            "/",
            Some(json!({"track_ids": [1, 2], "rating": null})),
        )
        .await;
        let (_, v) = call(&r, "GET", "/", None).await;
        assert_eq!(v["ratings"], json!([]));
    }

    #[tokio::test]
    async fn each_song_its_own_rating_all_or_nothing() {
        let r = setup();
        let (s, v) = call(
            &r,
            "POST",
            "/each",
            Some(
                json!({"ratings": [{"track_id": 1, "rating": 8.2}, {"track_id": 2, "rating": 6}]}),
            ),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["ratings"][0]["rating"], 8.2);
        assert_eq!(v["ratings"][1]["rating"], 6.0);
        // One unknown song changes nothing.
        let (s, _) = call(
            &r,
            "POST",
            "/each",
            Some(json!({"ratings": [{"track_id": 1, "rating": 1}, {"track_id": 99, "rating": 6}]})),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (_, v) = call(&r, "GET", "/", None).await;
        assert_eq!(v["ratings"][0]["rating"], 8.2);
        let (s, _) = call(
            &r,
            "POST",
            "/each",
            Some(json!({"ratings": [{"track_id": 1, "rating": 10.5}]})),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn bad_requests_say_why() {
        let r = setup();
        let (s, _) = call(
            &r,
            "POST",
            "/",
            Some(json!({"track_ids": [1], "rating": 11})),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        let (s, _) = call(&r, "POST", "/", Some(json!({"track_ids": [1]}))).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        let (s, _) = call(
            &r,
            "POST",
            "/",
            Some(json!({"track_ids": [42], "rating": 5})),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, _) = call(
            &r,
            "POST",
            "/",
            Some(json!({"track_ids": [1], "rating": "7"})),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
    }
}
