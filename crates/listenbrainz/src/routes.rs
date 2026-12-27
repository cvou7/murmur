//! HTTP routes, mounted under `/api/listenbrainz`.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use murmur_core::http::error;
use murmur_core::settings;
use serde::Deserialize;
use serde_json::json;

use crate::{store, Account, Listenbrainz};
use murmur_core::matching::{iso, Match, Matcher};

pub fn router(l: Listenbrainz) -> Router {
    Router::new()
        .route("/", get(status))
        .route("/artist", get(artist_numbers))
        .route("/token", put(set_token))
        .route("/disconnect", post(disconnect))
        .route("/settings", put(set_settings))
        .route("/flush", post(flush))
        .route("/import/fetch", post(fetch).delete(stop_fetch))
        .route("/import/history", get(history).delete(clear_history))
        .route("/import/summary", get(summary))
        .route("/import/record", post(record))
        .route("/import/undo", post(undo))
        .with_state(l)
}

fn bad_body(e: JsonRejection) -> Response {
    error(
        StatusCode::BAD_REQUEST,
        format!("that request isn't right: {e}"),
    )
}

fn db_error(e: impl std::fmt::Display) -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

fn status_json(l: &Listenbrainz) -> Result<serde_json::Value, rusqlite::Error> {
    // These take the database lock themselves, so they go before this function holds it.
    let account = l.account();
    let (scrobble, now_playing) = (l.scrobbling(), l.now_playing_on());
    let conn = l.db().conn();
    let newest = store::newest_uts(&conn)?;
    let rt = l.rt();
    Ok(json!({
        "configured": account.is_some(),
        "connected": account.is_some(),
        "user": account.map(|a| a.user),
        "scrobble": scrobble,
        "now_playing": now_playing,
        "queue": store::counts(&conn)?,
        "not_sent": store::not_sent(&conn)?,
        "error": rt.last_error,
        "history": { "count": store::history_count(&conn)?, "newest": newest },
        "fetch": rt.fetch,
        "last_import": store::last_import(&conn)?,
    }))
}

/// `GET /api/listenbrainz`: what's set up, what's queued, how an import is going.
/// The API secret and the session key are never included.
async fn status(State(l): State<Listenbrainz>) -> Response {
    match status_json(&l) {
        Ok(j) => Json(j).into_response(),
        Err(e) => db_error(e),
    }
}

#[derive(Deserialize)]
struct ArtistQuery {
    mbid: String,
    /// MusicBrainz IDs of names the artist had before, comma-separated.
    old: Option<String>,
    refresh: Option<u8>,
}

fn is_mbid(id: &str) -> bool {
    id.len() == 36
        && id.matches('-').count() == 4
        && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
}

/// `GET /artist?mbid=[&old=,][&refresh=1]`: the user's plays of an artist and
/// how many people listen to them. What ListenBrainz doesn't have is null.
async fn artist_numbers(State(l): State<Listenbrainz>, Query(q): Query<ArtistQuery>) -> Response {
    let mbid = q.mbid.to_ascii_lowercase();
    let old: Vec<String> = q
        .old
        .iter()
        .flat_map(|o| o.split(','))
        .filter(|i| !i.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    if !is_mbid(&mbid) || old.len() > 20 || !old.iter().all(|i| is_mbid(i)) {
        return error(StatusCode::BAD_REQUEST, "that isn't a MusicBrainz ID");
    }
    Json(l.artist_numbers(&mbid, &old, q.refresh == Some(1)).await).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TokenBody {
    token: String,
}

/// `PUT /token {"token"}`: the user's user token from listenbrainz.org/settings.
/// It's checked with ListenBrainz first, and kept only if it's valid.
async fn set_token(
    State(l): State<Listenbrainz>,
    body: Result<Json<TokenBody>, JsonRejection>,
) -> Response {
    let t = match body {
        Ok(Json(t)) => t.token.trim().to_string(),
        Err(e) => return bad_body(e),
    };
    if t.len() < 8 || t.len() > 100 || !t.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return error(
            StatusCode::BAD_REQUEST,
            "that doesn't look like a ListenBrainz token; copy it from listenbrainz.org/settings",
        );
    }
    match l.client().validate(&t).await {
        Ok(user) => {
            let a = Account { token: t, user };
            if let Err(e) = settings::set(&l.db().conn(), crate::ACCOUNT_KEY, &Some(a)) {
                return db_error(e);
            }
            l.rt().last_error = None;
            l.wake();
            status(State(l)).await
        }
        Err(e) if e.is_token_bad() => error(
            StatusCode::BAD_REQUEST,
            "ListenBrainz says that token isn't valid",
        ),
        Err(e) => error(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}

/// `POST /disconnect`: forgets the sign-in and drops plays still waiting to
/// be sent. The API key stays. Murmur's own play log is untouched.
async fn disconnect(State(l): State<Listenbrainz>) -> Response {
    {
        let conn = l.db().conn();
        if let Err(e) = settings::set(&conn, crate::ACCOUNT_KEY, &None::<Account>) {
            return db_error(e);
        }
        if let Err(e) = store::clear_pending(&conn) {
            return db_error(e);
        }
    }
    {
        let mut rt = l.rt();
        rt.last_error = None;
    }
    status(State(l)).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsBody {
    scrobble: Option<bool>,
    now_playing: Option<bool>,
}

/// `PUT /settings {"scrobble"?, "now_playing"?}`.
async fn set_settings(
    State(l): State<Listenbrainz>,
    body: Result<Json<SettingsBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => return bad_body(e),
    };
    {
        let conn = l.db().conn();
        if let Some(v) = b.scrobble {
            if let Err(e) = settings::set(&conn, crate::SCROBBLE_KEY, &v) {
                return db_error(e);
            }
        }
        if let Some(v) = b.now_playing {
            if let Err(e) = settings::set(&conn, crate::NOW_PLAYING_KEY, &v) {
                return db_error(e);
            }
        }
    }
    status(State(l)).await
}

/// `POST /flush`: sends the queue now.
async fn flush(State(l): State<Listenbrainz>) -> Response {
    l.flush().await;
    status(State(l)).await
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct FetchBody {
    /// Fetch everything again instead of only what's new.
    full: bool,
}

/// `POST /import/fetch {"full"?}`: starts fetching the user's listening
/// history in the background. It's only saved here, in this module's own
/// table; nothing reaches the play log until the user imports it.
async fn fetch(State(l): State<Listenbrainz>, body: Option<Json<FetchBody>>) -> Response {
    let full = body.map(|b| b.0.full).unwrap_or(false);
    let Some(account) = l.account() else {
        return error(StatusCode::CONFLICT, "connect ListenBrainz first");
    };
    if !l.start_fetch(account.user, full) {
        return error(StatusCode::CONFLICT, "already fetching");
    }
    status(State(l)).await
}

async fn stop_fetch(State(l): State<Listenbrainz>) -> Response {
    l.rt().cancel_fetch = true;
    status(State(l)).await
}

#[derive(Deserialize)]
struct Page {
    offset: Option<i64>,
    limit: Option<i64>,
}

/// Most history rows one request returns.
const MAX_PAGE: i64 = 1000;

/// `GET /import/history?offset=&limit=`: fetched plays, oldest first, each
/// with the library song it matches (`track_id`) or why it doesn't.
async fn history(State(l): State<Listenbrainz>, Query(q): Query<Page>) -> Response {
    let conn = l.db().conn();
    let rows = match store::history_page(
        &conn,
        q.offset.unwrap_or(0).max(0),
        q.limit.unwrap_or(500).clamp(1, MAX_PAGE),
    ) {
        Ok(r) => r,
        Err(e) => return db_error(e),
    };
    let matcher = match Matcher::load(&conn) {
        Ok(m) => m,
        Err(e) => return db_error(e),
    };
    let total = store::history_count(&conn).unwrap_or(0);
    let items: Vec<_> = rows
        .into_iter()
        .map(|r| {
            let m = matcher.find(&r.artist, &r.title);
            json!({
                "uts": r.uts,
                "played_at": iso(r.uts),
                "artist": r.artist,
                "title": r.title,
                "album": r.album,
                "track_id": m.track_id(),
                "match": m.name(),
            })
        })
        .collect();
    Json(json!({ "items": items, "total": total })).into_response()
}

async fn clear_history(State(l): State<Listenbrainz>) -> Response {
    match store::clear_history(&l.db().conn()) {
        Ok(n) => Json(json!({ "removed": n })).into_response(),
        Err(e) => db_error(e),
    }
}

/// `GET /import/summary`: how the fetched history matches the library, and
/// the songs most often left unmatched, for the preview.
async fn summary(State(l): State<Listenbrainz>) -> Response {
    use std::collections::HashMap;
    let conn = l.db().conn();
    let total = match store::history_count(&conn) {
        Ok(t) => t,
        Err(e) => return db_error(e),
    };
    let matcher = match Matcher::load(&conn) {
        Ok(m) => m,
        Err(e) => return db_error(e),
    };
    let (mut matched, mut ambiguous, mut unmatched) = (0u64, 0u64, 0u64);
    let mut songs: HashMap<(String, String), (Match, u64)> = HashMap::new();
    let (mut first, mut last) = (None::<i64>, None::<i64>);
    let mut offset = 0;
    loop {
        let rows = match store::history_page(&conn, offset, 5000) {
            Ok(r) => r,
            Err(e) => return db_error(e),
        };
        if rows.is_empty() {
            break;
        }
        offset += rows.len() as i64;
        for r in rows {
            first = Some(first.map_or(r.uts, |f| f.min(r.uts)));
            last = Some(last.map_or(r.uts, |f| f.max(r.uts)));
            let entry = songs
                .entry((r.artist.clone(), r.title.clone()))
                .or_insert_with(|| (matcher.find(&r.artist, &r.title), 0));
            entry.1 += 1;
            match entry.0 {
                Match::Matched(_) => matched += 1,
                Match::Ambiguous => ambiguous += 1,
                Match::Unmatched => unmatched += 1,
            }
        }
    }
    let top = |want: Match| {
        let mut v: Vec<_> = songs
            .iter()
            .filter(|(_, (m, _))| std::mem::discriminant(m) == std::mem::discriminant(&want))
            .map(|((a, t), (_, n))| (a.clone(), t.clone(), *n))
            .collect();
        v.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)).then(a.1.cmp(&b.1)));
        v.truncate(30);
        v.into_iter()
            .map(|(artist, title, plays)| json!({ "artist": artist, "title": title, "plays": plays }))
            .collect::<Vec<_>>()
    };
    Json(json!({
        "total": total,
        "matched": matched,
        "ambiguous": ambiguous,
        "unmatched": unmatched,
        "songs": songs.len(),
        "first": first.map(iso),
        "last": last.map(iso),
        "unmatched_top": top(Match::Unmatched),
        "ambiguous_top": top(Match::Ambiguous),
    }))
    .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordBody {
    added: i64,
    unmatched: i64,
    in_own_log: i64,
}

/// `POST /import/record`: the UI saved the plays in the play log; this keeps
/// a note of it so Undo knows what to take out.
async fn record(
    State(l): State<Listenbrainz>,
    body: Result<Json<RecordBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => return bad_body(e),
    };
    if let Err(e) = store::record_import(&l.db().conn(), b.added, b.unmatched, b.in_own_log) {
        return db_error(e);
    }
    status(State(l)).await
}

/// `POST /import/undo`: marks the last import undone (the UI removed the plays).
async fn undo(State(l): State<Listenbrainz>) -> Response {
    let result = {
        let conn = l.db().conn();
        match store::last_import(&conn) {
            Ok(Some(i)) if i.undone_at.is_none() => store::mark_undone(&conn, i.id).map(|_| true),
            Ok(_) => Ok(false),
            Err(e) => Err(e),
        }
    };
    match result {
        Ok(true) => status(State(l)).await,
        Ok(false) => error(StatusCode::CONFLICT, "there's no import to undo"),
        Err(e) => db_error(e),
    }
}
