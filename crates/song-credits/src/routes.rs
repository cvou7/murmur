//! HTTP routes, mounted under `/api/song_credits`.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use murmur_core::names::{compact, tidy};
use murmur_core::tracks::{self, Track};
use serde::Deserialize;
use serde_json::json;

use crate::{producers, sites, Error, SongCredits, SongRef};

pub fn router(c: SongCredits) -> Router {
    Router::new()
        .route("/song", get(song))
        .route("/producers", get(all_producers))
        .route("/produced", post(produced))
        .route("/by-hand", post(add_by_hand).delete(remove_by_hand))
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
        Err(e) => fail(e),
    }
}

fn db_fail(e: rusqlite::Error) -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

fn fail(e: Error) -> Response {
    match e {
        Error::Off => error(StatusCode::CONFLICT, "song credits are turned off"),
        Error::NotFound(m) => error(StatusCode::NOT_FOUND, m),
        Error::Invalid(m) => error(StatusCode::BAD_REQUEST, m),
        Error::Db(m) => error(StatusCode::INTERNAL_SERVER_ERROR, m),
    }
}

fn settings_of(c: &SongCredits) -> Response {
    let read = || -> rusqlite::Result<serde_json::Value> {
        let look_all = c.look_all()?;
        let (total, left) = c.left_to_look_up()?;
        Ok(json!({
            "enabled": c.enabled()?,
            "look_all": look_all,
            "total": total,
            "left": left,
        }))
    };
    match read() {
        Ok(v) => Json(v).into_response(),
        Err(e) => db_fail(e),
    }
}

async fn get_settings(State(c): State<SongCredits>) -> Response {
    settings_of(&c)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    enabled: Option<bool>,
    /// Look every library song up in the background.
    look_all: Option<bool>,
}

async fn put_settings(
    State(c): State<SongCredits>,
    body: Result<Json<Settings>, JsonRejection>,
) -> Response {
    let s = match body {
        Ok(Json(s)) => s,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"enabled\", \"look_all\"}}: {e}"),
            )
        }
    };
    let set = || -> rusqlite::Result<()> {
        if let Some(on) = s.enabled {
            c.set_enabled(on)?;
        }
        if let Some(on) = s.look_all {
            c.set_look_all(on)?;
        }
        Ok(())
    };
    if let Err(e) = set() {
        return db_fail(e);
    }
    settings_of(&c)
}

/// `GET /producers`: every producer of a library song, with their songs' IDs.
/// `reading` while the library's own details are still being gone through.
async fn all_producers(State(c): State<SongCredits>) -> Response {
    let read = || -> rusqlite::Result<serde_json::Value> {
        let reading = c.read_library()?;
        let conn = c.db.conn();
        let rows = producers::rows(&conn)?;
        let list = producers::people(&rows, &producers::artist_ids(&conn));
        Ok(json!({ "producers": list, "reading": reading }))
    };
    match c.enabled() {
        Ok(true) => {}
        Ok(false) => return fail(Error::Off),
        Err(e) => return db_fail(e),
    }
    match read() {
        Ok(v) => Json(v).into_response(),
        Err(e) => db_fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProducedBody {
    #[serde(default)]
    names: Vec<String>,
    #[serde(default)]
    mbids: Vec<String>,
}

/// `POST /produced {"names", "mbids"}`: the songs one page's person produced,
/// A–Z, and apart from them those that may be someone else's.
async fn produced(
    State(c): State<SongCredits>,
    body: Result<Json<ProducedBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) if b.names.len() <= 50 && b.mbids.len() <= 50 => b,
        Ok(_) => return error(StatusCode::BAD_REQUEST, "at most 50 names"),
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"names\", \"mbids\"}}: {e}"),
            )
        }
    };
    match c.enabled() {
        Ok(true) => {}
        Ok(false) => return fail(Error::Off),
        Err(e) => return db_fail(e),
    }
    let mbids: Vec<String> = b.mbids.iter().map(|m| m.to_ascii_lowercase()).collect();
    let conn = c.db.conn();
    let songs = |ids: Vec<i64>| -> rusqlite::Result<Vec<Track>> {
        let mut out = Vec::new();
        for id in ids {
            out.extend(tracks::get(&conn, id)?);
        }
        out.sort_by_key(|t: &Track| (t.title.to_lowercase(), t.id));
        Ok(out)
    };
    let read = || -> rusqlite::Result<serde_json::Value> {
        let p = producers::produced(&producers::rows(&conn)?, &b.names, &mbids);
        Ok(json!({
            "tracks": songs(p.tracks)?,
            "unsure": songs(p.unsure)?,
            "others": p.others,
        }))
    };
    match read() {
        Ok(v) => Json(v).into_response(),
        Err(e) => db_fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HandBody {
    track_ids: Vec<i64>,
    name: String,
    /// Who they are on MusicBrainz, when the user picked them there.
    mbid: Option<String>,
}

/// `POST /by-hand {"track_ids", "name", "mbid"}`: the user says who produced
/// these songs. Nothing is written to files.
async fn add_by_hand(
    State(c): State<SongCredits>,
    body: Result<Json<HandBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"track_ids\", \"name\"}}: {e}"),
            )
        }
    };
    let name = tidy(&b.name);
    if compact(&name).is_empty() || name.chars().count() > 100 {
        return error(StatusCode::BAD_REQUEST, "that isn't a producer's name");
    }
    if b.track_ids.is_empty() || b.track_ids.len() > 5000 {
        return error(StatusCode::BAD_REQUEST, "give 1 to 5000 songs");
    }
    let mbid = b.mbid.map(|m| m.to_ascii_lowercase());
    if mbid.as_deref().is_some_and(|m| !sites::is_mbid(m)) {
        return error(StatusCode::BAD_REQUEST, "that isn't a MusicBrainz ID");
    }
    match c.add_producer(&b.track_ids, &name, mbid.as_deref()) {
        Ok(added) => (StatusCode::CREATED, Json(json!({ "added": added }))).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct RemoveQuery {
    /// Comma-separated.
    ids: String,
}

/// `DELETE /by-hand?ids=1,2`: takes back producers the user added.
async fn remove_by_hand(State(c): State<SongCredits>, Query(q): Query<RemoveQuery>) -> Response {
    let ids: Result<Vec<i64>, _> = q.ids.split(',').map(|i| i.trim().parse()).collect();
    let Ok(ids) = ids else {
        return error(StatusCode::BAD_REQUEST, "ids are numbers");
    };
    match c.remove_producer(&ids) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => fail(e),
    }
}
