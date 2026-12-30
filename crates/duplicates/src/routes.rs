//! HTTP routes, mounted under `/api/duplicates`.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use murmur_core::merge::{self, MergeError, NewLink, UndoError};
use serde::Deserialize;
use serde_json::json;

use crate::{store, Duplicates};

/// Most songs one request changes.
const MAX: usize = 5000;

pub fn router(d: Duplicates) -> Router {
    Router::new()
        .route("/", get(list))
        .route("/status", get(status))
        .route("/merge", post(merge_groups))
        .route("/merge/undo/{token}", post(undo_merge))
        .route("/dismiss", post(dismiss))
        .route("/sound", post(sound))
        .route("/videos", get(videos))
        .route("/videos/check", post(check_videos))
        .route("/videos/swap", post(swap))
        .route("/videos/undo/{token}", post(undo_swap))
        .route("/videos/keep", post(keep_video))
        .with_state(d)
}

type Body<T> = Result<Json<T>, JsonRejection>;

fn body<T>(b: Body<T>) -> Result<T, Box<Response>> {
    b.map(|Json(b)| b).map_err(|e| {
        Box::new(error(
            StatusCode::BAD_REQUEST,
            format!("that request isn't right: {e}"),
        ))
    })
}

fn failed(e: impl std::fmt::Display) -> Response {
    tracing::warn!("duplicates: {e}");
    error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

fn merge_error(e: MergeError) -> Response {
    match e {
        MergeError::NotFound(_) => error(
            StatusCode::NOT_FOUND,
            "one of these songs isn't in the library any more; nothing was changed",
        ),
        MergeError::Invalid(m) => error(StatusCode::CONFLICT, m),
        MergeError::Db(e) => failed(e),
    }
}

fn undo_error(e: UndoError) -> Response {
    match e {
        UndoError::Gone => error(StatusCode::NOT_FOUND, "that can't be undone any more"),
        UndoError::InLibrary => error(
            StatusCode::CONFLICT,
            "that song was added to the library again since, so the merge can't be undone",
        ),
        UndoError::MergedAgain => error(
            StatusCode::CONFLICT,
            "the song was merged again since; undo that first",
        ),
        UndoError::Db(e) => failed(e),
    }
}

/// `GET /`: the groups of copies.
async fn list(State(d): State<Duplicates>) -> Response {
    match tokio::task::spawn_blocking(move || d.groups()).await {
        Ok(Ok(groups)) => Json(json!({ "groups": groups })).into_response(),
        Ok(Err(e)) => failed(e),
        Err(e) => failed(e),
    }
}

/// `GET /status`: how listening and the video check are going.
async fn status(State(d): State<Duplicates>) -> Response {
    let r = tokio::task::spawn_blocking(move || {
        Ok::<_, rusqlite::Error>((d.sound_status()?, d.video_status()?))
    })
    .await;
    match r {
        Ok(Ok((sound, videos))) => {
            Json(json!({ "sound": sound, "videos": videos })).into_response()
        }
        Ok(Err(e)) => failed(e),
        Err(e) => failed(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MergeGroup {
    keep: i64,
    merge: Vec<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MergeBody {
    groups: Vec<MergeGroup>,
    /// Send the other copies' files to the Recycle Bin too.
    #[serde(default)]
    recycle: bool,
}

/// `POST /merge {"groups": [{"keep", "merge": [...]}]}`: merges each group's
/// songs into the one to keep, all or none, as one undoable step. With
/// `"recycle": true` the others' files then go to the Recycle Bin; `stayed`
/// lists the ones that couldn't, which doesn't undo the merge.
async fn merge_groups(State(d): State<Duplicates>, b: Body<MergeBody>) -> Response {
    let b = match body(b) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let pairs: Vec<(i64, i64)> = b
        .groups
        .iter()
        .flat_map(|g| g.merge.iter().map(|&m| (g.keep, m)))
        .collect();
    if pairs.is_empty() || pairs.len() > MAX {
        return error(StatusCode::BAD_REQUEST, "pick the songs to merge");
    }
    let (merged, into, recycle) = (pairs.len(), b.groups.len(), b.recycle);
    let done = tokio::task::spawn_blocking(move || {
        if recycle {
            return merge::merge_and_recycle(&d.db, &pairs, d.bin.as_ref());
        }
        merge::merge(&d.db.conn(), &pairs).map(|undo| merge::Recycled {
            undo,
            ..Default::default()
        })
    });
    match done.await {
        Ok(Ok(r)) => {
            tracing::info!(recycled = r.recycled, "merged {merged} songs into {into}");
            for (path, why) in &r.stayed {
                tracing::warn!("{path} stayed after its song was merged: {why}");
            }
            let stayed: Vec<_> = r
                .stayed
                .iter()
                .map(|(path, why)| json!({ "path": path, "why": why }))
                .collect();
            Json(json!({
                "undo": r.undo,
                "merged": merged,
                "recycled": r.recycled,
                "stayed": stayed,
            }))
            .into_response()
        }
        Ok(Err(e)) => merge_error(e),
        Err(e) => failed(e),
    }
}

/// `POST /merge/undo/{token}`: the copies are songs of their own again, and
/// files that went to the Recycle Bin with the merge come back.
async fn undo_merge(State(d): State<Duplicates>, Path(token): Path<i64>) -> Response {
    let done =
        tokio::task::spawn_blocking(move || merge::undo_with_files(&d.db, token, d.bin.as_ref()));
    match done.await {
        Ok(Ok(u)) => {
            Json(json!({ "restored": u.restored, "files_missing": u.files_missing.len() }))
                .into_response()
        }
        Ok(Err(e)) => undo_error(e),
        Err(e) => failed(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dismiss {
    /// The songs that aren't the same as each other…
    #[serde(default)]
    ids: Vec<i64>,
    /// …or, with this, that aren't the same as this one song.
    #[serde(default)]
    from: Option<i64>,
    /// False takes it back.
    dismissed: bool,
}

/// `POST /dismiss`: "These aren't the same song", or its undo.
async fn dismiss(State(d): State<Duplicates>, b: Body<Dismiss>) -> Response {
    let b = match body(b) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let mut pairs = Vec::new();
    match b.from {
        Some(x) => pairs.extend(b.ids.iter().filter(|&&i| i != x).map(|&i| (x, i))),
        None if b.ids.len() <= 200 => {
            for (n, &x) in b.ids.iter().enumerate() {
                pairs.extend(b.ids[n + 1..].iter().filter(|&&y| y != x).map(|&y| (x, y)));
            }
        }
        None => {}
    }
    if pairs.is_empty() || b.ids.len() > MAX {
        return error(StatusCode::BAD_REQUEST, "pick two songs or more");
    }
    let r = store::dismiss(&d.db.conn(), &pairs, b.dismissed);
    match r {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => failed(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    run: bool,
}

/// `POST /sound {"run"}`: starts or stops listening to the files.
async fn sound(State(d): State<Duplicates>, b: Body<Run>) -> Response {
    match body(b) {
        Ok(Run { run: true }) => match d.listen().await {
            Ok(()) => Json(json!({ "ok": true })).into_response(),
            Err(e) => error(StatusCode::CONFLICT, e),
        },
        Ok(_) => {
            d.stop_listening();
            Json(json!({ "ok": true })).into_response()
        }
        Err(r) => *r,
    }
}

/// `GET /videos`: saved music videos whose song was found.
async fn videos(State(d): State<Duplicates>) -> Response {
    match d.videos() {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(e) => failed(e),
    }
}

/// `POST /videos/check {"run"}`: starts or stops asking YouTube Music.
async fn check_videos(State(d): State<Duplicates>, b: Body<Run>) -> Response {
    match body(b) {
        Ok(Run { run: true }) => match d.check_videos() {
            Ok(()) => Json(json!({ "ok": true })).into_response(),
            Err(e) => failed(e),
        },
        Ok(_) => {
            d.stop_checking();
            Json(json!({ "ok": true })).into_response()
        }
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Songs {
    ids: Vec<i64>,
}

/// `POST /videos/swap {"ids"}`: gives these songs the link that was found
/// for them. The links come from what the check saved, never the request.
async fn swap(State(d): State<Duplicates>, b: Body<Songs>) -> Response {
    let b = match body(b) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let items = match d.videos() {
        Ok(i) => i,
        Err(e) => return failed(e),
    };
    let links: Vec<NewLink> = items
        .into_iter()
        .filter(|i| b.ids.contains(&i.track.id))
        .map(|i| NewLink {
            track_id: i.track.id,
            url: i.song.url,
            duration: i.song.duration,
            cover_url: i.song.cover_url,
        })
        .collect();
    if links.is_empty() || links.len() != b.ids.len() {
        return error(
            StatusCode::CONFLICT,
            "these songs changed since the list was made; nothing was swapped",
        );
    }
    let r = merge::swap_links(&d.db.conn(), &links);
    match r {
        Ok(undo) => Json(json!({ "undo": undo, "swapped": links.len() })).into_response(),
        Err(e) => merge_error(e),
    }
}

async fn undo_swap(State(d): State<Duplicates>, Path(token): Path<i64>) -> Response {
    let r = merge::undo_swap(&d.db.conn(), token);
    match r {
        Ok(ids) => Json(json!({ "restored": ids })).into_response(),
        Err(e) => undo_error(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Keep {
    id: i64,
    keep: bool,
}

/// `POST /videos/keep {"id", "keep"}`: "Keep the video", or its undo.
async fn keep_video(State(d): State<Duplicates>, b: Body<Keep>) -> Response {
    let b = match body(b) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let r = store::keep_video(&d.db.conn(), b.id, b.keep);
    match r {
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => error(
            StatusCode::NOT_FOUND,
            "that song isn't in the list any more",
        ),
        Err(e) => failed(e),
    }
}
