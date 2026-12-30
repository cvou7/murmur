//! HTTP routes, mounted under `/api/lyrics`.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use serde::Deserialize;
use serde_json::json;

use crate::autotime::Hearing;
use crate::lookup::Pick;
use crate::own::OwnLine;
use crate::share::Names;
use crate::{
    store, translate, Answer, Candidate, LookupError, Lyrics, LyricsSettings, OnlineSong, SongRef,
    BACKGROUND_RETRY_DAYS, MAX_ONLINE,
};

pub fn router(l: Lyrics) -> Router {
    Router::new()
        .route("/song", get(song))
        .route("/song/candidates", post(candidates))
        .route("/song/possible", post(possible))
        .route("/song/source", post(source))
        .route("/song/lookup", post(look_up))
        .route("/song/pick", post(pick))
        .route("/song/pick/undo", post(undo_pick))
        .route("/song/own", get(own).put(put_own).delete(remove_own))
        .route("/find", get(finding).post(find).delete(stop_finding))
        .route("/find/undo", post(undo_find))
        .route("/find/use-files", post(use_files))
        .route("/song/share", get(can_share).post(share))
        .route("/song/translation", get(translation))
        .route("/translation/progress/{id}", get(translating))
        .route(
            "/song/autotime",
            get(autotime).post(start_autotime).delete(stop_autotime),
        )
        .route(
            "/autotime/files",
            get(files_info).post(download_files).delete(remove_files),
        )
        .route("/autotime/needs", post(files_needed))
        .route("/autotime", get(current_run))
        .route("/translation/models", get(models))
        .route(
            "/translation/models/{id}",
            post(download_model).delete(remove_model),
        )
        .route("/search", get(search))
        .route("/search/online", post(search_online))
        .route("/settings", get(get_settings).put(put_settings))
        .with_state(l)
}

fn fail(e: LookupError) -> Response {
    match e {
        LookupError::NotFound(m) => error(StatusCode::NOT_FOUND, m),
        LookupError::Invalid(m) => error(StatusCode::BAD_REQUEST, m),
        LookupError::Db(m) => error(StatusCode::BAD_GATEWAY, m),
    }
}

#[derive(Deserialize)]
struct SongQuery {
    track_id: Option<i64>,
    url: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    duration: Option<f64>,
    #[serde(default)]
    refresh: Option<String>,
    #[serde(default)]
    again: Option<String>,
}

impl SongQuery {
    fn song(self) -> SongRef {
        SongRef {
            track_id: self.track_id,
            url: self.url,
            title: self.title,
            artist: self.artist,
            duration: self.duration,
        }
    }
}

/// `GET /api/lyrics/song?track_id=…` or `?url=…&title=…&artist=…&duration=…`.
async fn song(State(l): State<Lyrics>, Query(q): Query<SongQuery>) -> Response {
    let yes = |v: &Option<String>| matches!(v.as_deref(), Some("1" | "true"));
    let (refresh, again) = (yes(&q.refresh), yes(&q.again));
    let r = q.song();
    let answer = match again && !refresh {
        true => l.check_again(&r).await,
        false => l.lyrics(&r, refresh).await,
    };
    match answer {
        Ok(a) => Json(a).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct CandidatesBody {
    #[serde(flatten)]
    song: SongBody,
    results: Vec<Candidate>,
}

#[derive(Deserialize)]
struct SongBody {
    track_id: Option<i64>,
    url: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    duration: Option<f64>,
}

/// `POST /api/lyrics/song/candidates`: YouTube Music search results for a
/// song with no video of its own.
async fn candidates(
    State(l): State<Lyrics>,
    body: Result<Json<CandidatesBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected a song and results: {e}"),
            )
        }
    };
    let r = SongRef {
        track_id: b.song.track_id,
        url: b.song.url,
        title: b.song.title,
        artist: b.song.artist,
        duration: b.song.duration,
    };
    let results: Vec<Candidate> = b.results.into_iter().take(20).collect();
    match l.from_candidates(&r, &results).await {
        Ok(a) => Json(a).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct PossibleBody {
    #[serde(flatten)]
    song: SongBody,
    /// The offered NetEase song the user says is this one; none = none is.
    id: Option<i64>,
}

/// `POST /api/lyrics/song/possible`: the user's answer to the close matches
/// offered for a song.
async fn possible(
    State(l): State<Lyrics>,
    body: Result<Json<PossibleBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected a song and an id: {e}"),
            )
        }
    };
    let r = SongRef {
        track_id: b.song.track_id,
        url: b.song.url,
        title: b.song.title,
        artist: b.song.artist,
        duration: b.song.duration,
    };
    match l.choose(&r, b.id).await {
        Ok(a) => Json(a).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct SourceBody {
    #[serde(flatten)]
    song: SongBody,
    /// The site whose version to show.
    source: String,
}

/// `POST /api/lyrics/song/source`: show another site's version.
async fn source(
    State(l): State<Lyrics>,
    body: Result<Json<SourceBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected a song and a source: {e}"),
            )
        }
    };
    let r = SongRef {
        track_id: b.song.track_id,
        url: b.song.url,
        title: b.song.title,
        artist: b.song.artist,
        duration: b.song.duration,
    };
    match l.choose_source(&r, &b.source) {
        Ok(a) => Json(a).into_response(),
        Err(e) => fail(e),
    }
}

impl SongBody {
    fn song(self) -> SongRef {
        SongRef {
            track_id: self.track_id,
            url: self.url,
            title: self.title,
            artist: self.artist,
            duration: self.duration,
        }
    }
}

#[derive(Deserialize)]
struct LookUpBody {
    #[serde(flatten)]
    song: SongBody,
    /// The names to search for, as the user typed them.
    #[serde(rename = "as")]
    names: Option<SearchNames>,
}

#[derive(Deserialize)]
struct SearchNames {
    title: String,
    artist: String,
}

/// `POST /api/lyrics/song/lookup` `{…song, "as": {title, artist}}`: every
/// version the sites have, to pick from. Changes nothing.
async fn look_up(
    State(l): State<Lyrics>,
    body: Result<Json<LookUpBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => return error(StatusCode::BAD_REQUEST, format!("expected a song: {e}")),
    };
    let (title, artist) = b.names.map(|n| (n.title, n.artist)).unzip();
    match l.look_up_all(&b.song.song(), title, artist).await {
        Ok(r) => Json(r).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct PickBody {
    #[serde(flatten)]
    song: SongBody,
    pick: Pick,
}

/// `POST /api/lyrics/song/pick` `{…song, "pick": {source, id}}`.
async fn pick(State(l): State<Lyrics>, body: Result<Json<PickBody>, JsonRejection>) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => return error(StatusCode::BAD_REQUEST, format!("expected a pick: {e}")),
    };
    match l.pick(&b.song.song(), &b.pick).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct UndoPickBody {
    #[serde(flatten)]
    song: SongBody,
    undo: u64,
}

async fn undo_pick(
    State(l): State<Lyrics>,
    body: Result<Json<UndoPickBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => return error(StatusCode::BAD_REQUEST, format!("expected a pick: {e}")),
    };
    match l.undo_pick(&b.song.song(), b.undo) {
        Ok(a) => Json(a).into_response(),
        Err(e) => fail(e),
    }
}

/// `GET /api/lyrics/song/own?…`: the user's own lyrics for a song, with
/// the times they have so far; null when there are none.
async fn own(State(l): State<Lyrics>, Query(q): Query<SongQuery>) -> Response {
    match l.own_lyrics(&q.song()) {
        Ok(o) => Json(json!({ "own": o })).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct OwnBody {
    #[serde(flatten)]
    song: SongBody,
    lines: Vec<OwnLine>,
    /// The times were just found automatically.
    #[serde(default)]
    auto: bool,
}

/// `PUT /api/lyrics/song/own` `{…song, "lines": [{"text", "time"}]}`: saves
/// them and shows them. Answers with what shows now, and the lines from
/// before (null: none), for Undo.
async fn put_own(State(l): State<Lyrics>, body: Result<Json<OwnBody>, JsonRejection>) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected a song and lines: {e}"),
            )
        }
    };
    let r = SongRef {
        track_id: b.song.track_id,
        url: b.song.url,
        title: b.song.title,
        artist: b.song.artist,
        duration: b.song.duration,
    };
    own_answer(l.set_own(&r, Some(b.lines), b.auto))
}

/// `DELETE /api/lyrics/song/own?…`: the sites' lyrics show again.
async fn remove_own(State(l): State<Lyrics>, Query(q): Query<SongQuery>) -> Response {
    own_answer(l.set_own(&q.song(), None, false))
}

fn own_answer(r: Result<(Answer, Option<Vec<OwnLine>>), LookupError>) -> Response {
    match r {
        Ok((answer, before)) => Json(json!({ "answer": answer, "before": before })).into_response(),
        Err(e) => fail(e),
    }
}

fn run(r: Result<crate::bulk::Status, LookupError>) -> Response {
    match r {
        Ok(s) => Json(s).into_response(),
        Err(e) => fail(e),
    }
}

/// `GET /api/lyrics/find`: how the latest "Find new lyrics" is going.
async fn finding(State(l): State<Lyrics>) -> Response {
    run(l.bulk_status())
}

#[derive(Deserialize)]
struct FindBody {
    /// The songs to look for; none = the whole library.
    track_ids: Option<Vec<i64>>,
    /// Stop using the lyrics saved with their files, too.
    #[serde(default)]
    drop_files: bool,
}

/// `POST /api/lyrics/find` `{"track_ids": […]}`: looks for better lyrics in
/// the background.
async fn find(State(l): State<Lyrics>, body: Result<Json<FindBody>, JsonRejection>) -> Response {
    match body {
        Ok(Json(b)) if b.drop_files => run(l.drop_file_lyrics(b.track_ids.as_deref())),
        Ok(Json(b)) => run(l.bulk_start(b.track_ids.as_deref())),
        Err(e) => error(StatusCode::BAD_REQUEST, format!("expected songs: {e}")),
    }
}

/// `DELETE /api/lyrics/find`: stops; what was found so far stays.
async fn stop_finding(State(l): State<Lyrics>) -> Response {
    run(l.bulk_stop())
}

/// `POST /api/lyrics/find/undo`: stops and puts the earlier lyrics back.
async fn undo_find(State(l): State<Lyrics>) -> Response {
    run(l.bulk_undo())
}

/// `POST /api/lyrics/find/use-files`: the files' lyrics count again.
async fn use_files(State(l): State<Lyrics>) -> Response {
    run(l.use_file_lyrics())
}

/// `GET /api/lyrics/song/share?…`: what sharing the user's lyrics would
/// upload, or why it can't be done.
async fn can_share(State(l): State<Lyrics>, Query(q): Query<SongQuery>) -> Response {
    match l.share_preview(&q.song()).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct ShareBody {
    #[serde(flatten)]
    song: SongBody,
    /// The names to publish them under, as the user saw and left them.
    #[serde(rename = "as")]
    names: Names,
}

/// `POST /api/lyrics/song/share` `{…song, "as": {title, artist, album}}`:
/// publishes the user's own lyrics to LRCLIB. Only ever on the user's click.
async fn share(State(l): State<Lyrics>, body: Result<Json<ShareBody>, JsonRejection>) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected a song and its names: {e}"),
            )
        }
    };
    let r = SongRef {
        track_id: b.song.track_id,
        url: b.song.url,
        title: b.song.title,
        artist: b.song.artist,
        duration: b.song.duration,
    };
    match l.share(&r, b.names).await {
        Ok(()) => Json(json!({ "shared": true })).into_response(),
        Err(e) => fail(e),
    }
}

/// `GET /api/lyrics/song/translation?…`: the song's lyrics machine-translated,
/// how far that is, or which models it still needs.
async fn translation(State(l): State<Lyrics>, Query(q): Query<SongQuery>) -> Response {
    match l.translated(&q.song()).await {
        Ok(t) => Json(t).into_response(),
        Err(e) => fail(e),
    }
}

/// `GET /api/lyrics/translation/progress/{id}`: how far a translation is. It
/// goes on for as long as this is asked. Not found once it was let go; asking
/// for the song's translation again picks up where it was.
async fn translating(State(l): State<Lyrics>, Path(id): Path<u64>) -> Response {
    match l.translating(id) {
        Some(p) => Json(p).into_response(),
        None => error(StatusCode::NOT_FOUND, "that translation was stopped"),
    }
}

async fn models(State(l): State<Lyrics>) -> Response {
    Json(json!({ "models": l.models().all() })).into_response()
}

/// `POST /api/lyrics/translation/models/{id}`: starts downloading it.
async fn download_model(State(l): State<Lyrics>, Path(id): Path<String>) -> Response {
    let Some(m) = translate::model(&id) else {
        return error(StatusCode::NOT_FOUND, "no such translation model");
    };
    match l.models().download(m) {
        Ok(()) => Json(l.models().info(m)).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

async fn remove_model(State(l): State<Lyrics>, Path(id): Path<String>) -> Response {
    let Some(m) = translate::model(&id) else {
        return error(StatusCode::NOT_FOUND, "no such translation model");
    };
    match l.models().remove(m) {
        Ok(()) => Json(l.models().info(m)).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
}

async fn search(State(l): State<Lyrics>, Query(q): Query<SearchQuery>) -> Response {
    let query = q.q.trim().to_string();
    if query.is_empty() {
        return error(StatusCode::BAD_REQUEST, "type some words to search for");
    }
    l.read_new_files().await;
    let me = l.clone();
    let q2 = query.clone();
    match tokio::task::spawn_blocking(move || me.search(&q2)).await {
        Ok(Ok(results)) => Json(json!({ "query": query, "results": results })).into_response(),
        Ok(Err(e)) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct OnlineBody {
    q: String,
    songs: Vec<OnlineSong>,
}

/// `POST /api/lyrics/search/online` `{"q", "songs": [{url, title, artist,
/// duration, cover_url}]}`: which of these songs (a site's search results
/// for the words) really have the line in their lyrics.
async fn search_online(
    State(l): State<Lyrics>,
    body: Result<Json<OnlineBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected words and songs: {e}"),
            )
        }
    };
    let query = b.q.trim().to_string();
    if query.is_empty() {
        return error(StatusCode::BAD_REQUEST, "type some words to search for");
    }
    if b.songs.len() > MAX_ONLINE * 2 {
        return error(StatusCode::BAD_REQUEST, "too many songs to check at once");
    }
    match l.search_among(&query, &b.songs).await {
        Ok(results) => Json(json!({ "query": query, "results": results })).into_response(),
        Err(e) => fail(e),
    }
}

async fn get_settings(State(l): State<Lyrics>) -> Response {
    let s = l.settings();
    let p = store::progress(&l.db.conn(), BACKGROUND_RETRY_DAYS);
    match (s, p) {
        (Ok(s), Ok(p)) => Json(json!({
            "settings": s,
            "library": p,
            "languages": translate::LANGUAGES,
        }))
        .into_response(),
        (Err(e), _) | (_, Err(e)) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn put_settings(
    State(l): State<Lyrics>,
    body: Result<Json<LyricsSettings>, JsonRejection>,
) -> Response {
    let s = match body {
        Ok(Json(s)) => s,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected lyrics settings: {e}"),
            )
        }
    };
    if translate::language(&s.translate_into).is_none() {
        return error(StatusCode::BAD_REQUEST, "no translation into that language");
    }
    match l.set_settings(s) {
        Ok(()) => get_settings(State(l)).await,
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `GET /api/lyrics/song/autotime?…`: what auto-timing needs, and this song's
/// run if there is one.
async fn autotime(State(l): State<Lyrics>, Query(q): Query<SongQuery>) -> Response {
    match l.autotime_status(&q.song()) {
        Ok(s) => Json(s).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct TimeBody {
    #[serde(flatten)]
    song: SongBody,
    lines: Vec<String>,
}

/// `POST /api/lyrics/song/autotime` `{…song, "lines": [text]}`: times them.
async fn start_autotime(
    State(l): State<Lyrics>,
    body: Result<Json<TimeBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected a song and lines: {e}"),
            )
        }
    };
    let r = SongRef {
        track_id: b.song.track_id,
        url: b.song.url,
        title: b.song.title,
        artist: b.song.artist,
        duration: b.song.duration,
    };
    match l.autotime_start(&r, b.lines) {
        Ok(s) => Json(s).into_response(),
        Err(e) => fail(e),
    }
}

async fn stop_autotime(State(l): State<Lyrics>, Query(q): Query<SongQuery>) -> Response {
    match l.autotime_stop(&q.song()) {
        Ok(s) => Json(s).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct Words {
    lines: Vec<String>,
}

impl Words {
    fn hearing(&self) -> Hearing {
        let lines: Vec<&str> = self.lines.iter().map(String::as_str).collect();
        Hearing::of(&lines)
    }
}

/// `POST /api/lyrics/autotime/needs` `{"lines": [text]}`: what timing these
/// words needs.
async fn files_needed(State(l): State<Lyrics>, Json(w): Json<Words>) -> Response {
    Json(l.autotime().files.info(Some(w.hearing()))).into_response()
}

/// `POST /api/lyrics/autotime/files` `{"lines": [text]}`: downloads it.
async fn download_files(State(l): State<Lyrics>, Json(w): Json<Words>) -> Response {
    let hearing = w.hearing();
    match l.autotime().files.download(hearing) {
        Ok(()) => Json(l.autotime().files.info(Some(hearing))).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

async fn remove_files(State(l): State<Lyrics>) -> Response {
    match l.autotime().remove_files() {
        Ok(()) => Json(l.autotime().files.info(None)).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

/// `GET /api/lyrics/autotime`: the run there is, whichever song it's for.
async fn current_run(State(l): State<Lyrics>) -> Response {
    Json(serde_json::json!({ "run": l.autotime_current() })).into_response()
}

/// `GET /api/lyrics/autotime/files`
async fn files_info(State(l): State<Lyrics>) -> Response {
    Json(l.autotime().files.info(None)).into_response()
}
