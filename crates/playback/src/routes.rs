//! HTTP routes, mounted under `/api/playback`.

use std::convert::Infallible;
use std::time::Duration;

use axum::body::Body;
use axum::extract::rejection::JsonRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{header, Request, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{Stream, StreamExt};
use murmur_core::http::error;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::json;
use tokio_stream::wrappers::BroadcastStream;
use tower::ServiceExt;

use crate::engine::{Change, ItemSpec, PlayError};
use crate::forget::Which;
use crate::queue::{Repeat, Uid};
use crate::waveform::{Lookup, Measure};
use crate::Playback;

pub fn router(p: Playback) -> Router {
    let routes = routes(p);
    let commands = routes.clone();
    routes.route(
        "/commands",
        get(move |ws: WebSocketUpgrade| async move {
            ws.max_message_size(MAX_COMMAND)
                .on_upgrade(move |socket| take_commands(socket, commands))
        }),
    )
}

/// As much as a request's body may be (axum's own limit).
const MAX_COMMAND: usize = 2 * 1024 * 1024;

#[derive(Deserialize)]
struct Command {
    /// Sent back with the answer.
    id: u64,
    /// One of the routes below, such as `/play`.
    path: String,
    #[serde(default)]
    body: serde_json::Value,
}

/// `GET /commands`: a WebSocket for the player's buttons. A browser keeps at
/// most six requests to one address open and lines up the rest, so while a
/// page waits for slow sites, a click on a song would wait with it. Each
/// message `{"id": 1, "path": "/play", "body": {...}}` is a `POST` to that
/// route here, taken in the order they come, and is answered with
/// `{"id": 1, "status": 204, "body": null}`.
async fn take_commands(mut socket: WebSocket, routes: Router) {
    while let Some(Ok(message)) = socket.recv().await {
        let Message::Text(text) = message else {
            continue;
        };
        let Ok(c) = serde_json::from_str::<Command>(&text) else {
            // Without an id there's nobody to answer.
            return;
        };
        let (status, body) = run_command(&routes, c.path, c.body).await;
        let answer = json!({ "id": c.id, "status": status.as_u16(), "body": body }).to_string();
        if socket.send(Message::Text(answer.into())).await.is_err() {
            return;
        }
    }
}

async fn run_command(
    routes: &Router,
    path: String,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let request = Request::post(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        });
    let Ok(mut request) = request else {
        return (StatusCode::BAD_REQUEST, json!({ "error": "not a path" }));
    };
    if body.is_null() {
        request.headers_mut().remove(header::CONTENT_TYPE);
    }
    let Ok(response) = routes.clone().oneshot(request).await;
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), MAX_COMMAND)
        .await
        .unwrap_or_default();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

fn routes(p: Playback) -> Router {
    Router::new()
        .route("/state", get(state))
        .route("/events", get(events))
        .route("/play", post(play))
        .route("/solo", post(solo))
        .route("/solo/release", post(release_solo))
        .route("/prepare", post(prepare))
        .route("/pause", post(pause))
        .route("/toggle", post(toggle))
        .route("/next", post(next))
        .route("/previous", post(previous))
        .route("/seek", post(seek))
        .route("/volume", post(volume))
        .route("/mute", post(mute))
        .route("/shuffle", post(shuffle))
        .route("/repeat", post(repeat))
        .route("/stop-after", post(stop_after))
        .route("/highlights-only", post(highlights_only))
        .route("/autoplay", get(autoplay).post(set_autoplay))
        .route("/sleep", post(sleep))
        .route("/devices", get(devices))
        .route("/device", post(device))
        .route("/queue/next", post(queue_next))
        .route("/queue/add", post(queue_add))
        .route("/queue/remove", post(queue_remove))
        .route("/queue/move", post(queue_move))
        .route("/queue/clear", post(queue_clear))
        .route("/queue/jump", post(queue_jump))
        .route("/waveform/stream", get(stream_waveform))
        .route("/waveform/stream/retry", post(retry_stream_waveform))
        .route("/waveform/{track_id}", get(waveform))
        .route("/plays", get(plays))
        .route("/plays/history", get(play_history))
        .route("/plays/history/delete", post(delete_history))
        .route("/plays/history/restore", post(restore_history))
        .route("/plays/counts", get(play_counts))
        .route("/plays/elsewhere", post(played_elsewhere))
        .route("/plays/imported", post(import_counts))
        .route("/plays/imported/remove", post(remove_imported))
        .route("/plays/imported/plays", post(import_plays))
        .route("/plays/imported/plays/remove", post(remove_imported_plays))
        .with_state(p)
}

/// A JSON body, or a 400 that says what was expected.
fn body<T: DeserializeOwned>(
    b: Result<Json<T>, JsonRejection>,
    expected: &str,
) -> Result<T, Box<Response>> {
    b.map(|Json(v)| v).map_err(|e| {
        Box::new(error(
            StatusCode::BAD_REQUEST,
            format!("expected a JSON body like {expected}: {e}"),
        ))
    })
}

fn done(r: Result<(), PlayError>) -> Response {
    match r {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => play_error(e),
    }
}

fn play_error(e: PlayError) -> Response {
    let status = match &e {
        PlayError::MpvMissing(_) => StatusCode::SERVICE_UNAVAILABLE,
        PlayError::NotFound(_) => StatusCode::NOT_FOUND,
        PlayError::Invalid(_) => StatusCode::BAD_REQUEST,
        PlayError::Mpv(_) | PlayError::Db(_) => {
            tracing::error!("{e}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    error(status, e.to_string())
}

async fn state(State(p): State<Playback>) -> Response {
    Json(p.engine.state().await).into_response()
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct PlayBody {
    items: Option<Vec<ItemSpec>>,
    start: Option<usize>,
    /// Seconds into the song to start from.
    #[serde(default)]
    at: Option<f64>,
    /// A preview (battle mode): plays as usual but isn't logged.
    #[serde(default)]
    preview: bool,
    /// Where it's played from, as the UI describes it (a small JSON object
    /// Murmur keeps and hands back for "Locate playing song").
    #[serde(default)]
    from: Option<serde_json::Value>,
    /// The user chose this very song: if it won't start, don't move on.
    #[serde(default)]
    picked: bool,
    /// The list is still being read: the number its rest will come under.
    #[serde(default)]
    more: Option<u64>,
    /// Play only the list's highlights ("Play only highlights" on a playlist).
    #[serde(default)]
    highlights: bool,
}

/// With `items`: replace the queue and play from `start` (at `at` seconds;
/// `preview` keeps it out of the play log). Without: resume.
async fn play(State(p): State<Playback>, b: Option<Json<PlayBody>>) -> Response {
    let b = b.map(|Json(b)| b).unwrap_or_default();
    match b.items {
        Some(items) => done(
            p.engine
                .play_list_at(
                    items,
                    b.start.unwrap_or(0),
                    b.at.unwrap_or(0.0),
                    b.preview,
                    b.from,
                    b.picked,
                    b.more,
                    b.highlights,
                )
                .await,
        ),
        None => done(p.engine.play().await),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SoloBody {
    item: ItemSpec,
}

/// Plays one song in place of the current one, with nothing after it.
async fn solo(State(p): State<Playback>, b: Result<Json<SoloBody>, JsonRejection>) -> Response {
    match body(b, r#"{"item": {"track_id": 1}}"#) {
        Ok(s) => match p.engine.play_solo(s.item).await {
            Ok(uid) => Json(serde_json::json!({ "uid": uid })).into_response(),
            Err(e) => play_error(e),
        },
        Err(r) => *r,
    }
}

async fn release_solo(State(p): State<Playback>) -> Response {
    done(p.engine.release_solo().await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PrepareBody {
    items: Vec<ItemSpec>,
}

async fn prepare(
    State(p): State<Playback>,
    b: Result<Json<PrepareBody>, JsonRejection>,
) -> Response {
    match body(b, r#"{"items": [{"track_id": 1}]}"#) {
        Ok(s) => {
            p.engine.prepare(s.items);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(r) => *r,
    }
}

async fn pause(State(p): State<Playback>) -> Response {
    done(p.engine.pause().await)
}

async fn toggle(State(p): State<Playback>) -> Response {
    done(p.engine.toggle().await)
}

async fn next(State(p): State<Playback>) -> Response {
    done(p.engine.next().await)
}

async fn previous(State(p): State<Playback>) -> Response {
    done(p.engine.previous().await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SeekBody {
    position: f64,
    /// The queue item it's meant for, if not simply the one playing.
    uid: Option<u64>,
}

async fn seek(State(p): State<Playback>, b: Result<Json<SeekBody>, JsonRejection>) -> Response {
    match body(b, r#"{"position": 42.0}"#) {
        Ok(b) => done(p.engine.seek_in(b.position, b.uid).await),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VolumeBody {
    volume: f64,
}

async fn volume(State(p): State<Playback>, b: Result<Json<VolumeBody>, JsonRejection>) -> Response {
    match body(b, r#"{"volume": 80}"#) {
        Ok(b) => done(p.engine.set_volume(b.volume).await),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MuteBody {
    muted: bool,
}

async fn mute(State(p): State<Playback>, b: Result<Json<MuteBody>, JsonRejection>) -> Response {
    match body(b, r#"{"muted": true}"#) {
        Ok(b) => done(p.engine.set_muted(b.muted).await),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShuffleBody {
    on: bool,
    similar: Option<bool>,
}

async fn shuffle(
    State(p): State<Playback>,
    b: Result<Json<ShuffleBody>, JsonRejection>,
) -> Response {
    match body(b, r#"{"on": true}"#) {
        Ok(b) => done(p.engine.set_shuffle(b.on, b.similar).await),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepeatBody {
    mode: Repeat,
}

async fn repeat(State(p): State<Playback>, b: Result<Json<RepeatBody>, JsonRejection>) -> Response {
    match body(b, r#"{"mode": "off" | "all" | "one"}"#) {
        Ok(b) => done(p.engine.set_repeat(b.mode).await),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OnBody {
    on: bool,
}

/// `POST /stop-after {"on": true}`: stop when the current song ends.
async fn stop_after(State(p): State<Playback>, b: Result<Json<OnBody>, JsonRejection>) -> Response {
    match body(b, r#"{"on": true}"#) {
        Ok(b) => done(p.engine.set_stop_after(b.on).await),
        Err(r) => *r,
    }
}

/// `POST /highlights-only {"on": true}`: the queue plays only highlights.
async fn highlights_only(
    State(p): State<Playback>,
    b: Result<Json<Switch>, JsonRejection>,
) -> Response {
    match body(b, r#"{"on": true}"#) {
        Ok(Switch { on }) => done(p.engine.set_highlights_only(on).await),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    on: bool,
}

/// `GET /autoplay`: whether similar songs play on when a list runs out.
async fn autoplay(State(p): State<Playback>) -> Response {
    Json(json!({ "on": p.engine.autoplay().await })).into_response()
}

/// `POST /autoplay {"on": false}`: off also takes out what it had waiting.
async fn set_autoplay(
    State(p): State<Playback>,
    b: Result<Json<OnBody>, JsonRejection>,
) -> Response {
    match body(b, r#"{"on": true}"#) {
        Ok(b) => done(p.engine.set_autoplay(b.on).await),
        Err(r) => *r,
    }
}

/// The longest sleep timer, in minutes.
const MAX_SLEEP_MINUTES: u64 = 24 * 60;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SleepBody {
    minutes: Option<u64>,
}

/// `POST /sleep {"minutes": 30}`: pause after that long; `null` turns it off.
async fn sleep(State(p): State<Playback>, b: Result<Json<SleepBody>, JsonRejection>) -> Response {
    let example = r#"{"minutes": 30}"#;
    match body(b, example) {
        Ok(b) => match b.minutes {
            Some(m) if !(1..=MAX_SLEEP_MINUTES).contains(&m) => done(Err(PlayError::Invalid(
                "the sleep timer runs from 1 minute to 24 hours".into(),
            ))),
            m => {
                p.engine
                    .set_sleep(m.map(|m| Duration::from_secs(m * 60)))
                    .await;
                done(Ok(()))
            }
        },
        Err(r) => *r,
    }
}

/// `GET /devices`: the output devices there are and the one chosen.
async fn devices(State(p): State<Playback>) -> Response {
    match p.engine.devices().await {
        Ok(d) => Json(d).into_response(),
        Err(e) => play_error(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeviceBody {
    /// A name from `GET /devices`, or null for the system's default.
    name: Option<String>,
}

/// `POST /device {"name": "wasapi/{...}" | null}`: plays through it from now on.
async fn device(State(p): State<Playback>, b: Result<Json<DeviceBody>, JsonRejection>) -> Response {
    match body(b, r#"{"name": "wasapi/{...}" | null}"#) {
        Ok(b) => done(p.engine.set_device(b.name).await),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemsBody {
    items: Vec<ItemSpec>,
    /// For "add": the place in the queue to put them (undo), instead of the end.
    #[serde(default)]
    at: Option<usize>,
    /// For "add": the rest of the list play number `of` started. Dropped if
    /// something else has played since.
    #[serde(default)]
    of: Option<u64>,
}

const ITEMS: &str = r#"{"items": [{"track_id": 1}, {"url": "https://soundcloud.com/..."}]}"#;

async fn queue_next(
    State(p): State<Playback>,
    b: Result<Json<ItemsBody>, JsonRejection>,
) -> Response {
    match body(b, ITEMS) {
        Ok(b) => done(p.engine.queue_next(b.items).await),
        Err(r) => *r,
    }
}

async fn queue_add(
    State(p): State<Playback>,
    b: Result<Json<ItemsBody>, JsonRejection>,
) -> Response {
    match body(b, ITEMS) {
        Ok(b) => match (b.at, b.of) {
            (Some(at), _) => done(p.engine.queue_insert(b.items, at).await),
            (None, Some(of)) => done(p.engine.queue_rest(b.items, of).await),
            (None, None) => done(p.engine.queue_add(b.items).await),
        },
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UidBody {
    uid: Uid,
}

async fn queue_remove(
    State(p): State<Playback>,
    b: Result<Json<UidBody>, JsonRejection>,
) -> Response {
    match body(b, r#"{"uid": 3}"#) {
        Ok(b) => done(p.engine.remove(b.uid).await),
        Err(r) => *r,
    }
}

async fn queue_jump(
    State(p): State<Playback>,
    b: Result<Json<UidBody>, JsonRejection>,
) -> Response {
    match body(b, r#"{"uid": 3}"#) {
        Ok(b) => done(p.engine.jump(b.uid).await),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveBody {
    uid: Uid,
    to: usize,
    /// Which part of up next it was dropped in.
    #[serde(default)]
    autoplay: Option<bool>,
}

async fn queue_move(
    State(p): State<Playback>,
    b: Result<Json<MoveBody>, JsonRejection>,
) -> Response {
    match body(b, r#"{"uid": 3, "to": 0}"#) {
        Ok(b) => done(p.engine.move_item(b.uid, b.to, b.autoplay).await),
        Err(r) => *r,
    }
}

async fn queue_clear(State(p): State<Playback>) -> Response {
    done(p.engine.clear().await)
}

#[derive(Deserialize)]
struct MeasureQuery {
    #[serde(default)]
    measure: Measure,
}

/// `200` with the peaks, or `202` while they're computed (a `waveform` event
/// follows), or `404`/`503` when there can't be one. `?measure=tops` or `heard`
/// gives peaks measured that way; a song that has none yet is measured again,
/// answering with the usual ones until the `waveform` event.
async fn waveform(
    State(p): State<Playback>,
    Path(track_id): Path<i64>,
    Query(q): Query<MeasureQuery>,
) -> Response {
    match p.engine.waveforms().get_as(track_id, q.measure) {
        Lookup::Ready(w) => Json(w).into_response(),
        Lookup::Computing => {
            (StatusCode::ACCEPTED, Json(json!({ "status": "computing" }))).into_response()
        }
        Lookup::Unavailable(msg) if msg.contains("ffmpeg") => {
            error(StatusCode::SERVICE_UNAVAILABLE, msg)
        }
        Lookup::Unavailable(msg) | Lookup::Failed(msg) => error(StatusCode::NOT_FOUND, msg),
    }
}

#[derive(serde::Deserialize)]
struct StreamQuery {
    url: String,
    #[serde(default)]
    measure: Measure,
}

/// A stream's waveform: `200` once measured, `202` while the engine measures
/// the playing stream (a `waveform` event with its `url` follows), `409`
/// when every try failed (`POST .../retry` asks again), `404` otherwise.
/// Never starts any work itself, except measuring the playing stream again for
/// a `measure` it lacks, as for a track.
async fn stream_waveform(State(p): State<Playback>, Query(q): Query<StreamQuery>) -> Response {
    let playing = q.measure != Measure::Level && p.engine.is_current_stream(&q.url).await;
    match p
        .engine
        .waveforms()
        .get_stream_as(&q.url, q.measure, playing)
    {
        Lookup::Ready(w) => Json(w).into_response(),
        Lookup::Computing => {
            (StatusCode::ACCEPTED, Json(json!({ "status": "computing" }))).into_response()
        }
        // A protected song: nothing to retry.
        Lookup::Failed(msg) if crate::waveform::is_protected(&msg) => error(
            StatusCode::GONE,
            "the site protects this song (DRM), so it can't be played or measured",
        ),
        Lookup::Failed(msg) => error(StatusCode::CONFLICT, msg),
        Lookup::Unavailable(msg) => error(StatusCode::NOT_FOUND, msg),
    }
}

/// `POST /waveform/stream/retry?url=...`: measures the playing stream again
/// after its tries failed. Only the stream that's playing, as when it starts.
async fn retry_stream_waveform(
    State(p): State<Playback>,
    Query(q): Query<StreamQuery>,
) -> Response {
    if p.engine.retry_stream_waveform(&q.url).await {
        (StatusCode::ACCEPTED, Json(json!({ "status": "computing" }))).into_response()
    } else {
        error(StatusCode::CONFLICT, "that stream isn't playing")
    }
}

#[derive(Deserialize)]
struct PlaysQuery {
    limit: Option<u32>,
}

/// `GET /plays?limit=`: the newest entries of the play log (plays and skips).
async fn plays(State(p): State<Playback>, Query(q): Query<PlaysQuery>) -> Response {
    let limit = q.limit.unwrap_or(100).min(1000);
    match crate::plays::recent(&p.db.conn(), limit) {
        Ok(entries) => Json(json!({ "plays": entries })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct HistoryQuery {
    /// Words the title, artist or album must contain.
    q: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
}

/// `GET /plays/history?q=&limit=&offset=`: what was played, newest first, from
/// Murmur's own log and imported plays, `{"plays": [...], "more": true}`.
async fn play_history(State(p): State<Playback>, Query(q): Query<HistoryQuery>) -> Response {
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    match crate::plays::history(
        &p.db.conn(),
        q.q.as_deref().unwrap_or(""),
        limit + 1,
        q.offset.unwrap_or(0),
    ) {
        Ok(mut plays) => {
            let more = plays.len() > limit as usize;
            plays.truncate(limit as usize);
            Json(json!({ "plays": plays, "more": more })).into_response()
        }
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteHistory {
    which: Which,
}

/// `POST /plays/history/delete {"which": {"keys": ["own-12"]}}`,
/// or `{"between": {"from": 0, "to": 9}}` or `"all"` as `which`. Answers
/// `{"removed": 1, "undo": 3}`.
async fn delete_history(
    State(p): State<Playback>,
    b: Result<Json<DeleteHistory>, JsonRejection>,
) -> Response {
    let b = match body(b, "{\"which\"}") {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let gone = match crate::forget::forget(&mut p.db.conn(), &b.which) {
        Ok(gone) => gone,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let mut kept = p.forgotten.lock().unwrap();
    kept.0 += 1;
    let (undo, removed) = (kept.0, gone.entries);
    kept.1.push_back((undo, gone));
    if kept.1.len() > crate::forget::KEEP {
        kept.1.pop_front();
    }
    Json(json!({ "removed": removed, "undo": undo })).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreHistory {
    undo: u64,
}

/// `POST /plays/history/restore {"undo": 3}`: puts a deletion back.
async fn restore_history(
    State(p): State<Playback>,
    b: Result<Json<RestoreHistory>, JsonRejection>,
) -> Response {
    let b = match body(b, "{\"undo\"}") {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let mut kept = p.forgotten.lock().unwrap();
    let Some(at) = kept.1.iter().position(|(n, _)| *n == b.undo) else {
        return error(StatusCode::NOT_FOUND, "That can't be undone any more.");
    };
    if let Err(e) = crate::forget::restore(&mut p.db.conn(), &kept.1[at].1) {
        return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    kept.1.remove(at);
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ElsewhereBody {
    track_id: i64,
    /// Unix seconds when it started.
    started: i64,
}

/// `POST /plays/elsewhere {"track_id": 12, "started": 1766592000}`: a library
/// song was played on another device (a phone app). It counts and is
/// scrobbled like any play. `{"logged": false}` when it was sent before, or
/// is too short to count.
async fn played_elsewhere(
    State(p): State<Playback>,
    body: Result<Json<ElsewhereBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"track_id\", \"started\"}}: {e}"),
            )
        }
    };
    match p.engine.played_elsewhere(b.track_id, b.started) {
        Ok(logged) => Json(json!({ "logged": logged })).into_response(),
        Err(e) => play_error(e),
    }
}

/// `GET /plays/counts`: plays per library song, `{"counts": {"12": 3}}`.
/// Songs never played are left out.
async fn play_counts(State(p): State<Playback>) -> Response {
    match crate::plays::counts_by_track(&p.db.conn()) {
        Ok(c) => Json(json!({ "counts": c })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportBody {
    /// Which player the totals came from, for example `musicbee`.
    source: String,
    items: Vec<crate::plays::ImportedCount>,
}

/// `POST /plays/imported {"source": "musicbee", "items": [{"track_id": 1,
/// "plays": 12, "skips": 1, "last_played": "2026-12-01T20:15:00Z"}]}`: play
/// totals from another player, added to the counts. Importing again replaces them.
async fn import_counts(
    State(p): State<Playback>,
    body: Result<Json<ImportBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"source\", \"items\"}}: {e}"),
            )
        }
    };
    if b.source.is_empty() || b.source.len() > 40 {
        return error(StatusCode::BAD_REQUEST, "source must be a short name");
    }
    match crate::plays::import_counts(&mut p.db.conn(), &b.source, &b.items) {
        Ok(n) => Json(json!({ "saved": n })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoveImportedBody {
    source: String,
}

/// `POST /plays/imported/remove {"source": "musicbee"}`: takes those totals out again.
async fn remove_imported(
    State(p): State<Playback>,
    body: Result<Json<RemoveImportedBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"source\"}}: {e}"),
            )
        }
    };
    match crate::plays::remove_imported(&p.db.conn(), &b.source) {
        Ok(n) => Json(json!({ "removed": n })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportPlaysBody {
    /// Which service the plays came from, for example `lastfm`.
    source: String,
    items: Vec<crate::plays::ImportedPlay>,
    /// Only work out what would be added.
    #[serde(default)]
    dry_run: bool,
}

/// Most plays one request carries.
const MAX_IMPORT_PLAYS: usize = 2000;

/// `POST /plays/imported/plays {"source": "lastfm", "items": [{"played_at",
/// "track_id"?, "artist", "title", "album"?}], "dry_run"?}`: dated plays from
/// another service. Plays already in the play log or imported before aren't
/// added again; plays with no `track_id` are kept by name.
async fn import_plays(
    State(p): State<Playback>,
    body: Result<Json<ImportPlaysBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"source\", \"items\"}}: {e}"),
            )
        }
    };
    if b.source.is_empty() || b.source.len() > 40 {
        return error(StatusCode::BAD_REQUEST, "source must be a short name");
    }
    if b.items.len() > MAX_IMPORT_PLAYS {
        return error(
            StatusCode::BAD_REQUEST,
            format!("at most {MAX_IMPORT_PLAYS} plays at a time"),
        );
    }
    let bad = |s: &str| s.trim().is_empty() || s.len() > 500;
    if b.items.iter().any(|i| {
        bad(&i.artist)
            || bad(&i.title)
            || i.played_at.len() != 20
            || !i.played_at.ends_with('Z')
            || i.played_at.as_bytes()[10] != b'T'
    }) {
        return error(
            StatusCode::BAD_REQUEST,
            "every play needs an artist, a title and a UTC time like 2026-12-01T20:15:00Z",
        );
    }
    match crate::plays::import_plays(&mut p.db.conn(), &b.source, &b.items, b.dry_run) {
        Ok(r) => Json(r).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `POST /plays/imported/plays/remove {"source": "lastfm"}`: takes those plays out again.
async fn remove_imported_plays(
    State(p): State<Playback>,
    body: Result<Json<RemoveImportedBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"source\"}}: {e}"),
            )
        }
    };
    match crate::plays::remove_imported_plays(&p.db.conn(), &b.source) {
        Ok(n) => Json(json!({ "removed": n })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// Server-sent events: `player` (everything but the queue's items), `queue`
/// (the items, when they change), `position` (a few times a second while
/// playing), `waveform` (a track's waveform is ready) and `played` (a song
/// counted as a play).
async fn events(State(p): State<Playback>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let stream = BroadcastStream::new(p.engine.subscribe()).filter_map(|msg| async move {
        // A client that falls behind skips to newer updates.
        let change = msg.ok()?;
        let ev = match change {
            Change::Player(v) => Event::default().event("player").json_data(&v),
            Change::Queue(v) => Event::default().event("queue").json_data(&v),
            Change::Position(v) => Event::default().event("position").json_data(&v),
            Change::Waveform(id) => Event::default()
                .event("waveform")
                .json_data(json!({ "track_id": id })),
            Change::StreamWaveform(url) => Event::default()
                .event("waveform")
                .json_data(json!({ "url": url })),
            Change::Played(v) => Event::default().event("played").json_data(&v),
            Change::Skipped(v) => Event::default().event("skipped").json_data(&v),
        };
        Some(Ok(ev.ok()?))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

pub(crate) async fn command(
    p: &Playback,
    path: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    run_command(&routes(p.clone()), path.to_string(), body).await
}
