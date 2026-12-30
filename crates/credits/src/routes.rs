//! HTTP routes, mounted under `/api/credits`.
//!
//! - `GET /`: songs with credits found or to review (`pending`), and songs
//!   whose artists Murmur changed, newest first (`changed`).
//! - `POST /{track_id}/apply` `{"choice": 1}`: sets the song's artists to one
//!   of its choices (in the app, and in the file of a Murmur download).
//! - `POST /apply` `{"track_ids": [..]}`: applies the found credits (choice 1;
//!   choice 0 is always the artists as they are) of these
//!   songs, the ones the user has seen in the list. Songs to review are
//!   skipped: they need a pick.
//! - `POST /{track_id}/dismiss`: keeps the artists as they are.
//! - `POST /{track_id}/undo`: puts back the artists from before Murmur
//!   changed them.

#![allow(clippy::result_large_err)]

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use murmur_core::song_edits;
use serde::Deserialize;
use serde_json::json;

use crate::{check, store, Credits};

const MAX_SONGS: usize = 5000;

pub fn router(c: Credits) -> Router {
    Router::new()
        .route("/", get(list))
        .route("/apply", post(apply_found))
        .route("/{track_id}/apply", post(apply))
        .route("/{track_id}/dismiss", post(dismiss))
        .route("/{track_id}/undo", post(undo))
        .with_state(c)
}

fn internal(e: impl std::fmt::Display) -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

async fn list(State(c): State<Credits>) -> Response {
    let conn = c.db.conn();
    let result = store::pending(&conn).and_then(|p| Ok((p, store::changed(&conn, 50)?)));
    match result {
        Ok((pending, changed)) => {
            Json(json!({ "pending": pending, "changed": changed })).into_response()
        }
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyBody {
    choice: usize,
}

/// Sets a song's artists to a choice and remembers it.
fn set_choice(c: &Credits, track_id: i64, choice: usize) -> Result<(), Response> {
    let Some(mut check) = store::get(&c.db.conn(), track_id).map_err(internal)? else {
        return Err(error(
            StatusCode::NOT_FOUND,
            "this song hasn't been checked",
        ));
    };
    if !matches!(check.state.as_str(), "found" | "review") {
        return Err(error(
            StatusCode::CONFLICT,
            "nothing to apply for this song",
        ));
    }
    let Some(pick) = check.choices.get(choice).cloned() else {
        return Err(error(StatusCode::BAD_REQUEST, "no such choice"));
    };
    let line: Option<String> =
        c.db.conn()
            .query_row("SELECT artist FROM tracks WHERE id = ?1", [track_id], |r| {
                r.get(0)
            })
            .map_err(internal)?;
    if check.before.is_none() {
        check.before = line.clone();
    }
    let before_file = check::set_artists(&c.db, track_id, &pick.artists).map_err(internal)?;
    if check.before_file.is_none() {
        check.before_file = before_file;
    }
    check::note_pick(&c.db, track_id, line.as_deref(), &pick.artists).map_err(internal)?;
    check.state = "accepted".into();
    check.chosen = Some(pick.artists);
    store::save(&c.db.conn(), &check).map_err(internal)
}

async fn apply(
    State(c): State<Credits>,
    Path(track_id): Path<i64>,
    body: Result<Json<ApplyBody>, JsonRejection>,
) -> Response {
    let Json(b) = match body {
        Ok(b) => b,
        Err(e) => return error(StatusCode::BAD_REQUEST, e.body_text()),
    };
    let r = tokio::task::spawn_blocking(move || set_choice(&c, track_id, b.choice)).await;
    match r {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(resp)) => resp,
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyFoundBody {
    track_ids: Vec<i64>,
}

async fn apply_found(
    State(c): State<Credits>,
    body: Result<Json<ApplyFoundBody>, JsonRejection>,
) -> Response {
    let Json(b) = match body {
        Ok(b) => b,
        Err(e) => return error(StatusCode::BAD_REQUEST, e.body_text()),
    };
    if b.track_ids.len() > MAX_SONGS {
        return error(StatusCode::BAD_REQUEST, "too many songs at once");
    }
    let r = tokio::task::spawn_blocking(move || {
        let mut applied = 0;
        for id in b.track_ids {
            let found = matches!(store::get(&c.db.conn(), id), Ok(Some(ch)) if ch.state == "found");
            if found && set_choice(&c, id, 1).is_ok() {
                applied += 1;
            }
        }
        applied
    })
    .await;
    match r {
        Ok(n) => Json(json!({ "applied": n })).into_response(),
        Err(e) => internal(e),
    }
}

async fn dismiss(State(c): State<Credits>, Path(track_id): Path<i64>) -> Response {
    let conn = c.db.conn();
    match store::get(&conn, track_id) {
        Ok(Some(mut check)) if matches!(check.state.as_str(), "found" | "review") => {
            check.state = "dismissed".into();
            match store::save(&conn, &check) {
                Ok(()) => StatusCode::NO_CONTENT.into_response(),
                Err(e) => internal(e),
            }
        }
        Ok(Some(_)) => error(StatusCode::CONFLICT, "nothing to dismiss for this song"),
        Ok(None) => error(StatusCode::NOT_FOUND, "this song hasn't been checked"),
        Err(e) => internal(e),
    }
}

async fn undo(State(c): State<Credits>, Path(track_id): Path<i64>) -> Response {
    let r = tokio::task::spawn_blocking(move || -> Result<(), Response> {
        let Some(mut check) = store::get(&c.db.conn(), track_id).map_err(internal)? else {
            return Err(error(
                StatusCode::NOT_FOUND,
                "this song hasn't been checked",
            ));
        };
        if check.chosen.is_none() {
            return Err(error(
                StatusCode::CONFLICT,
                "Murmur hasn't changed this song's artists",
            ));
        }
        check::restore(
            &c.db,
            track_id,
            check.before.as_deref(),
            check.before_file.as_deref(),
        )
        .map_err(internal)?;
        // Artists Murmur filled in by itself were never noted as the user's.
        let note = if check.auto {
            song_edits::edited
        } else {
            song_edits::undone
        };
        let picked = check
            .chosen
            .as_ref()
            .map(|a| a.join(murmur_core::names::ARTIST_JOIN));
        if picked != check.before {
            note(&c.db.conn(), track_id).map_err(internal)?;
        }
        check.state = "dismissed".into();
        check.auto = false;
        check.chosen = None;
        check.before = None;
        check.before_file = None;
        store::save(&c.db.conn(), &check).map_err(internal)
    })
    .await;
    match r {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(resp)) => resp,
        Err(e) => internal(e),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::Request;
    use murmur_core::tracks::{self, NewTrack};
    use murmur_core::{Database, Module};
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;
    use crate::parse::Choice;

    fn setup() -> (Credits, i64) {
        let db = Arc::new(Database::open_in_memory().unwrap());
        db.migrate("core", tracks::MIGRATIONS).unwrap();
        let c = Credits::start_with(db.clone()).unwrap();
        let (t, _) = tracks::insert_or_get(
            &db.conn(),
            &NewTrack {
                source: "soundcloud".into(),
                source_id: Some("1".into()),
                title: "Song (w/ B & C)".into(),
                artist: Some("A".into()),
                ..Default::default()
            },
        )
        .unwrap();
        store::save(
            &db.conn(),
            &store::Check {
                track_id: t.id,
                state: "review".into(),
                choices: vec![
                    Choice {
                        artists: vec!["A".into()],
                        from: vec!["now".into()],
                    },
                    Choice {
                        artists: vec!["A".into(), "B".into(), "C".into()],
                        from: vec!["the title, as separate artists".into()],
                    },
                    Choice {
                        artists: vec!["A".into(), "B & C".into()],
                        from: vec!["the title, as one artist".into()],
                    },
                ],
                ..Default::default()
            },
        )
        .unwrap();
        (c, t.id)
    }

    async fn call(
        c: &Credits,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let req = Request::builder().method(method).uri(uri);
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        };
        let res = c.router().oneshot(req.unwrap()).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    fn artist(c: &Credits, id: i64) -> Option<String> {
        tracks::get(&c.db.conn(), id).unwrap().unwrap().artist
    }

    #[tokio::test]
    async fn pick_a_choice_then_undo() {
        let (c, id) = setup();
        let (s, v) = call(&c, "GET", "/", None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["pending"][0]["state"], "review");
        assert_eq!(v["pending"][0]["choices"].as_array().unwrap().len(), 3);

        let (s, _) = call(
            &c,
            "POST",
            &format!("/{id}/apply"),
            Some(serde_json::json!({ "choice": 1 })),
        )
        .await;
        assert_eq!(s, StatusCode::NO_CONTENT);
        assert_eq!(artist(&c, id).as_deref(), Some("A, B, C"));
        let (_, v) = call(&c, "GET", "/", None).await;
        assert!(v["pending"].as_array().unwrap().is_empty());
        assert_eq!(v["changed"][0]["before"], "A");

        let (s, _) = call(&c, "POST", &format!("/{id}/undo"), None).await;
        assert_eq!(s, StatusCode::NO_CONTENT);
        assert_eq!(artist(&c, id).as_deref(), Some("A"));
        let (_, v) = call(&c, "GET", "/", None).await;
        assert!(v["changed"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn dismiss_keeps_the_artists_and_apply_all_skips_reviews() {
        let (c, id) = setup();
        let (s, v) = call(
            &c,
            "POST",
            "/apply",
            Some(serde_json::json!({ "track_ids": [id] })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["applied"], 0);
        assert_eq!(artist(&c, id).as_deref(), Some("A"));
        let (s, _) = call(&c, "POST", &format!("/{id}/dismiss"), None).await;
        assert_eq!(s, StatusCode::NO_CONTENT);
        assert_eq!(artist(&c, id).as_deref(), Some("A"));
        let (s, _) = call(
            &c,
            "POST",
            &format!("/{id}/apply"),
            Some(serde_json::json!({ "choice": 1 })),
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT);
        let (s, _) = call(
            &c,
            "POST",
            "/999/apply",
            Some(serde_json::json!({ "choice": 1 })),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn found_credits_apply_together() {
        let (c, id) = setup();
        let mut ch = store::get(&c.db.conn(), id).unwrap().unwrap();
        ch.state = "found".into();
        ch.choices = vec![
            Choice {
                artists: vec!["A".into()],
                from: vec!["now".into()],
            },
            Choice {
                artists: vec!["A".into(), "B".into()],
                from: vec!["MusicBrainz".into()],
            },
        ];
        store::save(&c.db.conn(), &ch).unwrap();
        let (_, v) = call(
            &c,
            "POST",
            "/apply",
            Some(serde_json::json!({ "track_ids": [id] })),
        )
        .await;
        assert_eq!(v["applied"], 1);
        assert_eq!(artist(&c, id).as_deref(), Some("A, B"));
    }

    #[test]
    fn only_songs_from_the_sites_are_due() {
        let (c, id) = setup();
        let conn = c.db.conn();
        conn.execute("DELETE FROM credit_checks", []).unwrap();
        tracks::insert_or_get(
            &conn,
            &NewTrack {
                source: "local".into(),
                title: "Mine".into(),
                file_path: Some("D:/x.mp3".into()),
                ..Default::default()
            },
        )
        .unwrap();
        // A scanned file with a link in its tags, but no download metadata.
        tracks::insert_or_get(
            &conn,
            &NewTrack {
                source: "youtube".into(),
                source_id: Some("v".into()),
                title: "Scanned".into(),
                file_path: Some("D:/y.mp3".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(store::due(&conn, 10).unwrap(), vec![id]);
    }
}
