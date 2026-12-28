//! HTTP routes, mounted under `/api/videos`.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use murmur_core::ytmusic::id_ok;
use murmur_core::{source_url, tracks};
use serde::Deserialize;
use serde_json::json;

use crate::store::Video;
use crate::{proxy, store, Videos, Wanted};

const MAX_TEXT: usize = 500;

pub fn router(v: Videos) -> Router {
    Router::new()
        .route("/find", post(find))
        .route("/again", post(again))
        .route("/pick", post(pick))
        .route("/suggest", post(suggest))
        .route("/open", post(open))
        .route("/timing", post(timing))
        .route("/waveform/{token}", get(waveform))
        .route("/stream/{token}/{part}", get(stream))
        .with_state(v)
}

/// A library song, or a stream by its link and names.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FindBody {
    track_id: Option<i64>,
    url: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    duration: Option<f64>,
}

fn text(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().chars().take(MAX_TEXT).collect::<String>())
        .filter(|s| !s.is_empty())
}

fn wanted(v: &Videos, b: FindBody) -> Result<Wanted, Box<Response>> {
    let refuse = |status, m: &str| Box::new(error(status, m));
    if let Some(id) = b.track_id {
        let t = tracks::get(&v.db.conn(), id)
            .map_err(|e| refuse(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?
            .ok_or_else(|| refuse(StatusCode::NOT_FOUND, "that song isn't in the library"))?;
        return Ok(Wanted {
            title: t.title,
            artist: t.artist,
            duration: t.duration,
            url: t.source_url,
            file: t.file_path.map(Into::into),
        });
    }
    let url = b
        .url
        .ok_or_else(|| refuse(StatusCode::BAD_REQUEST, "say which song"))?;
    let url = source_url::clean(&url)
        .map_err(|e| refuse(StatusCode::BAD_REQUEST, &e.to_string()))?
        .url;
    Ok(Wanted {
        title: text(b.title).unwrap_or_default(),
        artist: text(b.artist),
        duration: b.duration,
        url: Some(url),
        file: None,
    })
}

fn answer(found: anyhow::Result<Option<Video>>) -> Response {
    match found {
        Ok(v) => Json(json!({
            "video_id": v.as_ref().map(|v| &v.id),
            "visualizer": v.as_ref().is_some_and(|v| v.visualizer),
            "picked": v.as_ref().is_some_and(|v| v.picked),
        }))
        .into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `POST /find`: the song's official music video, if it has one.
async fn find(State(v): State<Videos>, body: Result<Json<FindBody>, JsonRejection>) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, "that request isn't right");
    };
    match wanted(&v, body) {
        Ok(w) => answer(v.find(w).await),
        Err(r) => *r,
    }
}

/// `POST /again`: the same, forgetting what was found or picked before.
async fn again(State(v): State<Videos>, body: Result<Json<FindBody>, JsonRejection>) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, "that request isn't right");
    };
    match wanted(&v, body) {
        Ok(w) => answer(v.look_again(w).await),
        Err(r) => *r,
    }
}

/// `POST /suggest`: uploads the user may want to pick from.
async fn suggest(State(v): State<Videos>, body: Result<Json<FindBody>, JsonRejection>) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, "that request isn't right");
    };
    let wanted = match wanted(&v, body) {
        Ok(w) => w,
        Err(r) => return *r,
    };
    match v.suggestions(wanted).await {
        Ok(found) => {
            let videos: Vec<_> = found
                .iter()
                .map(|f| {
                    json!({
                        "video_id": f.video_id,
                        "title": f.title,
                        "channel": f.channel,
                        "duration": f.duration,
                    })
                })
                .collect();
            Json(json!({ "videos": videos })).into_response()
        }
        Err(e) => {
            tracing::warn!("videos: {e:#}");
            error(StatusCode::BAD_GATEWAY, "couldn't reach YouTube")
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PickBody {
    song: FindBody,
    link: String,
}

/// `POST /pick`: the user's own choice of video, by its YouTube link.
async fn pick(State(v): State<Videos>, body: Result<Json<PickBody>, JsonRejection>) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, "that request isn't right");
    };
    let id = source_url::clean(body.link.trim())
        .ok()
        .filter(|c| c.site.source() == "youtube")
        .and_then(|c| c.source_id)
        .filter(|i| id_ok(i));
    let Some(id) = id else {
        return error(StatusCode::BAD_REQUEST, "paste a link to a YouTube video");
    };
    let wanted = match wanted(&v, body.song) {
        Ok(w) => w,
        Err(r) => return *r,
    };
    match v.pick(wanted, &id).await {
        Ok(Some(video)) => answer(Ok(Some(video))),
        Ok(None) => error(StatusCode::BAD_REQUEST, "YouTube won't show that video"),
        Err(e) => {
            tracing::warn!("videos: {e:#}");
            error(StatusCode::BAD_GATEWAY, "couldn't reach YouTube")
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenBody {
    video_id: String,
    /// The song it's opened for, to read its address at the same time.
    song: Option<FindBody>,
}

/// `POST /open`: where the found video's picture and sound can be read.
async fn open(State(v): State<Videos>, body: Result<Json<OpenBody>, JsonRejection>) -> Response {
    let Ok(Json(OpenBody { video_id, song })) = body else {
        return error(StatusCode::BAD_REQUEST, "that request isn't right");
    };
    if !id_ok(&video_id) || !matches!(store::known(&v.db.conn(), &video_id), Ok(true)) {
        return error(
            StatusCode::NOT_FOUND,
            "that video wasn't found for any song",
        );
    }
    if let Some(Ok(w)) = song.map(|s| wanted(&v, s)) {
        v.read_ahead(&video_id, &w);
    }
    match v.open(&video_id).await {
        Ok((token, apart)) => {
            let at = |part: &str| format!("/api/videos/stream/{token}/{part}");
            let audio = apart.then(|| at("audio"));
            Json(json!({ "token": token, "video": at("video"), "audio": audio })).into_response()
        }
        Err(e) => {
            tracing::warn!("videos: {e:#}");
            error(StatusCode::BAD_GATEWAY, "couldn't get the video")
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimingBody {
    token: String,
    song: FindBody,
}

/// `POST /timing`: where the open video's sound has the song.
async fn timing(
    State(v): State<Videos>,
    body: Result<Json<TimingBody>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, "that request isn't right");
    };
    let wanted = match wanted(&v, body.song) {
        Ok(w) => w,
        Err(r) => return *r,
    };
    match v.timing(&body.token, wanted).await {
        Ok(Some(segments)) => Json(json!({ "segments": segments })).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "that video is closed"),
        Err(e) => {
            tracing::warn!("videos: {e:#}");
            error(StatusCode::BAD_GATEWAY, "couldn't line the video up")
        }
    }
}

/// `GET /waveform/{token}`: the open video's own sound, measured: its waveform,
/// and what React to music follows.
async fn waveform(State(v): State<Videos>, Path(token): Path<String>) -> Response {
    match v.waveform(&token).await {
        Ok(Some(m)) => Json(json!({
            "duration": m.duration,
            "loudness": m.loudness,
            "peaks": m.peaks,
            "bass": m.bass,
            "treble": m.treble,
            "mid": m.mid,
        }))
        .into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "that video is closed"),
        Err(e) => {
            tracing::warn!("videos: {e:#}");
            error(StatusCode::BAD_GATEWAY, "couldn't read the video's sound")
        }
    }
}

/// `GET /stream/{token}/video|audio`, with ranges, for the web view.
async fn stream(
    State(v): State<Videos>,
    Path((token, part)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    match v.stream(&token, &part) {
        Some(s) => proxy::serve(v.http.clone(), s, &headers, v.on_refused(&token)).await,
        None => error(StatusCode::NOT_FOUND, "that video is closed"),
    }
}
