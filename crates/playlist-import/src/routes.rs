//! HTTP routes, mounted under `/api/playlist_import`.

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use serde::Deserialize;

use crate::judge::{self, Found, Wanted};
use crate::store::{self, Record};
use crate::{link, PlaylistImport};

pub fn router(m: PlaylistImport) -> Router {
    Router::new()
        .route("/read", post(read))
        .route("/jobs/{id}", get(job).delete(cancel))
        .route("/judge", post(judge_results))
        .route("/song", post(song))
        .route(
            "/imports",
            // A long playlist's record is bigger than the default limit.
            get(recent)
                .post(save)
                .layer(DefaultBodyLimit::max(32 * 1024 * 1024)),
        )
        .route("/imports/for/{playlist}", get(for_playlist))
        .route("/imports/{id}/settle", post(settle))
        .route("/imports/{id}/undo", post(undo))
        .with_state(m)
}

fn bad(e: JsonRejection) -> Response {
    error(StatusCode::BAD_REQUEST, e.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadBody {
    url: String,
}

/// `POST /api/playlist_import/read {"url": "..."}`: starts reading the
/// playlist. Saves nothing.
async fn read(
    State(m): State<PlaylistImport>,
    b: Result<Json<ReadBody>, JsonRejection>,
) -> Response {
    let b = match b {
        Ok(Json(b)) => b,
        Err(e) => return bad(e),
    };
    let link = match link::parse(&b.url) {
        Ok(l) => l,
        Err(e) => return error(StatusCode::BAD_REQUEST, e.to_string()),
    };
    let view = m.jobs.start(m.db.clone(), m.fetch.clone(), link);
    (StatusCode::ACCEPTED, Json(view)).into_response()
}

async fn job(State(m): State<PlaylistImport>, Path(id): Path<u64>) -> Response {
    match m.jobs.get(id) {
        Some(v) => Json(v).into_response(),
        None => error(StatusCode::NOT_FOUND, format!("no import job {id}")),
    }
}

async fn cancel(State(m): State<PlaylistImport>, Path(id): Path<u64>) -> Response {
    if m.jobs.cancel(id) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        error(StatusCode::NOT_FOUND, format!("no import job {id}"))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JudgeBody {
    song: Wanted,
    results: Vec<Found>,
}

/// `POST /api/playlist_import/judge {song, results}`: which of a site's
/// search results is the song, by the exact rule, and which are close.
async fn judge_results(b: Result<Json<JudgeBody>, JsonRejection>) -> Response {
    match b {
        Ok(Json(b)) if b.results.len() <= 100 => {
            Json(judge::judge(&b.song, &b.results)).into_response()
        }
        Ok(_) => error(StatusCode::BAD_REQUEST, "too many results"),
        Err(e) => bad(e),
    }
}

async fn recent(State(m): State<PlaylistImport>) -> Response {
    match store::recent(&m.db.conn(), 5) {
        Ok(l) => Json(l).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `POST /api/playlist_import/imports {record}`: records what the UI saved.
async fn save(State(m): State<PlaylistImport>, b: Result<Json<Record>, JsonRejection>) -> Response {
    let rec = match b {
        Ok(Json(r)) => r,
        Err(e) => return bad(e),
    };
    match store::save(&m.db.conn(), &rec) {
        Ok(i) => (StatusCode::CREATED, Json(i)).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn for_playlist(State(m): State<PlaylistImport>, Path(playlist): Path<i64>) -> Response {
    match store::for_playlist(&m.db.conn(), playlist) {
        Ok(i) => Json(i).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettleBody {
    index: usize,
    title: String,
    #[serde(default)]
    track_id: Option<i64>,
    #[serde(default)]
    added: bool,
}

/// `POST /api/playlist_import/imports/{id}/settle`: a left-out song was
/// found later, or is to be forgotten.
async fn settle(
    State(m): State<PlaylistImport>,
    Path(id): Path<i64>,
    b: Result<Json<SettleBody>, JsonRejection>,
) -> Response {
    let b = match b {
        Ok(Json(b)) => b,
        Err(e) => return bad(e),
    };
    match store::settle(&m.db.conn(), id, b.index, &b.title, b.track_id, b.added) {
        Ok(Some(i)) => Json(i).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, format!("no import {id}")),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn undo(State(m): State<PlaylistImport>, Path(id): Path<i64>) -> Response {
    match store::undo(&m.db.conn(), id) {
        Ok(Some(i)) => Json(i).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, format!("no import {id}")),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SongBody {
    url: String,
}

/// `POST /api/playlist_import/song {"url": "..."}`: a YouTube or SoundCloud
/// song link the user pasted for a row, with its names and length, shaped
/// like a search result. The user's choice, so no rule is applied.
async fn song(
    State(m): State<PlaylistImport>,
    b: Result<Json<SongBody>, JsonRejection>,
) -> Response {
    let b = match b {
        Ok(Json(b)) => b,
        Err(e) => return bad(e),
    };
    let clean = match murmur_core::source_url::clean(&b.url) {
        Ok(c) => c,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("That link can't be used: {e}."),
            )
        }
    };
    let out = match m.fetch.yt_dlp(crate::ytdlp::song_args(&clean.url)).await {
        Ok(o) => o,
        Err(e) => {
            return error(
                StatusCode::BAD_GATEWAY,
                format!("The site didn't answer: {e}"),
            )
        }
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&out.stdout) else {
        return error(
            StatusCode::BAD_GATEWAY,
            "The site didn't say what this song is.",
        );
    };
    let Some(t) = crate::ytdlp::parse_link_song(&v, &clean) else {
        return error(
            StatusCode::BAD_GATEWAY,
            "The site didn't say what this song is.",
        );
    };
    let library = {
        let conn = m.db.conn();
        murmur_core::tracks::find_song(
            &conn,
            clean.site.source(),
            t.source_id.as_deref(),
            Some(&clean.url),
        )
        .ok()
        .flatten()
        .map(|x| serde_json::json!({"track_id": x.id, "downloaded": x.file_path.is_some() && !x.file_missing}))
    };
    Json(serde_json::json!({
        "url": clean.url,
        "source_id": t.source_id.unwrap_or_default(),
        "title": t.title,
        "artist": t.artist,
        "album": null,
        "duration": t.duration,
        "cover_url": t.cover,
        "library": library,
        "artist_page": null,
        "plays": null,
        "track_number": null,
    }))
    .into_response()
}
