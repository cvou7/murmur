//! HTTP routes, mounted under `/api/lastfm`.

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
use std::time::Instant;

use crate::{api, store, Lastfm, Session};
use murmur_core::matching::{iso, Match, Matcher};

pub fn router(l: Lastfm) -> Router {
    Router::new()
        .route("/", get(status))
        .route("/credentials", put(set_credentials))
        .route("/connect/start", post(connect_start))
        .route("/connect/finish", post(connect_finish))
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

fn status_json(l: &Lastfm) -> Result<serde_json::Value, rusqlite::Error> {
    // These take the database lock themselves, so they go before this function holds it.
    let session = l.session();
    let configured = l.credentials().is_some();
    let (scrobble, now_playing) = (l.scrobbling(), l.now_playing_on());
    let conn = l.db().conn();
    let newest = store::newest_uts(&conn)?;
    let rt = l.runtime();
    Ok(json!({
        "configured": configured,
        "connected": session.is_some(),
        "user": session.map(|s| s.user),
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

/// `GET /api/lastfm`: what's set up, what's queued, how an import is going.
/// The API secret and the session key are never included.
async fn status(State(l): State<Lastfm>) -> Response {
    match status_json(&l) {
        Ok(j) => Json(j).into_response(),
        Err(e) => db_error(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credentials {
    api_key: String,
    api_secret: String,
}

fn looks_like_key(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

/// `PUT /credentials {"api_key", "api_secret"}`: the user's own Last.fm API
/// account (https://www.last.fm/api/account/create). Disconnects.
async fn set_credentials(
    State(l): State<Lastfm>,
    body: Result<Json<Credentials>, JsonRejection>,
) -> Response {
    let c = match body {
        Ok(Json(c)) => c,
        Err(e) => return bad_body(e),
    };
    let (k, s) = (
        c.api_key.trim().to_lowercase(),
        c.api_secret.trim().to_lowercase(),
    );
    if !looks_like_key(&k) || !looks_like_key(&s) {
        return error(
            StatusCode::BAD_REQUEST,
            "the API key and the shared secret are each 32 letters and digits (a–f, 0–9); copy them from your Last.fm API account page",
        );
    }
    {
        let conn = l.db().conn();
        let r = settings::set(&conn, crate::API_KEY, &k)
            .and_then(|_| settings::set(&conn, crate::SECRET_KEY, &s))
            .and_then(|_| settings::set(&conn, crate::SESSION_KEY, &None::<Session>));
        if let Err(e) = r {
            return db_error(e);
        }
    }
    l.runtime().token = None;
    status(State(l)).await
}

/// `POST /connect/start`: asks Last.fm for a sign-in token and gives the page
/// where the user approves Murmur. The UI opens it in the browser.
async fn connect_start(State(l): State<Lastfm>) -> Response {
    let Some((key, secret)) = l.credentials() else {
        return error(
            StatusCode::CONFLICT,
            "add your Last.fm API key and secret first",
        );
    };
    match l
        .client()
        .call("auth.getToken", &key, Some(&secret), vec![], false)
        .await
    {
        Ok(body) => {
            let Some(token) = body
                .get("token")
                .and_then(|t| t.as_str())
                .filter(|t| t.len() <= 64 && t.bytes().all(|c| c.is_ascii_alphanumeric()))
            else {
                return error(
                    StatusCode::BAD_GATEWAY,
                    "Last.fm didn't give a sign-in token",
                );
            };
            l.runtime().token = Some((token.to_string(), Instant::now()));
            let url = format!("{}?api_key={key}&token={token}", api::AUTH_URL);
            Json(json!({ "url": url })).into_response()
        }
        Err(e) => error(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}

/// `POST /connect/finish`: after the user approved Murmur in the browser.
async fn connect_finish(State(l): State<Lastfm>) -> Response {
    let Some((key, secret)) = l.credentials() else {
        return error(
            StatusCode::CONFLICT,
            "add your Last.fm API key and secret first",
        );
    };
    let token = l
        .runtime()
        .token
        .clone()
        .filter(|(_, at)| at.elapsed() < crate::TOKEN_LIFETIME);
    let Some((token, _)) = token else {
        return error(StatusCode::CONFLICT, "start connecting first");
    };
    let r = l
        .client()
        .call(
            "auth.getSession",
            &key,
            Some(&secret),
            vec![("token".into(), token)],
            false,
        )
        .await;
    match r {
        Ok(body) => {
            let key = body.pointer("/session/key").and_then(|v| v.as_str());
            let user = body.pointer("/session/name").and_then(|v| v.as_str());
            let (Some(key), Some(user)) = (key, user) else {
                return error(StatusCode::BAD_GATEWAY, "Last.fm didn't give a session");
            };
            let s = Session {
                key: key.to_string(),
                user: user.to_string(),
            };
            if let Err(e) = settings::set(&l.db().conn(), crate::SESSION_KEY, &Some(s)) {
                return db_error(e);
            }
            {
                let mut rt = l.runtime();
                rt.token = None;
                rt.last_error = None;
            }
            l.wake();
            status(State(l)).await
        }
        // 14: the token hasn't been approved yet.
        Err(api::ApiError::Api { code: 14, .. }) => error(
            StatusCode::CONFLICT,
            "Last.fm hasn't heard from you yet: approve Murmur in the browser, then try again",
        ),
        Err(api::ApiError::Api { code: 4 | 15, .. }) => {
            l.runtime().token = None;
            error(StatusCode::CONFLICT, "that sign-in expired; start again")
        }
        Err(e) => error(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}

/// `POST /disconnect`: forgets the sign-in and drops plays still waiting to
/// be sent. The API key stays. Murmur's own play log is untouched.
async fn disconnect(State(l): State<Lastfm>) -> Response {
    {
        let conn = l.db().conn();
        if let Err(e) = settings::set(&conn, crate::SESSION_KEY, &None::<Session>) {
            return db_error(e);
        }
        if let Err(e) = store::clear_pending(&conn) {
            return db_error(e);
        }
    }
    {
        let mut rt = l.runtime();
        rt.token = None;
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
    State(l): State<Lastfm>,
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
async fn flush(State(l): State<Lastfm>) -> Response {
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
async fn fetch(State(l): State<Lastfm>, body: Option<Json<FetchBody>>) -> Response {
    let full = body.map(|b| b.0.full).unwrap_or(false);
    let (Some((key, _)), Some(session)) = (l.credentials(), l.session()) else {
        return error(StatusCode::CONFLICT, "connect Last.fm first");
    };
    if !l.start_fetch(session.user, key, full) {
        return error(StatusCode::CONFLICT, "already fetching");
    }
    status(State(l)).await
}

async fn stop_fetch(State(l): State<Lastfm>) -> Response {
    l.runtime().cancel_fetch = true;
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
async fn history(State(l): State<Lastfm>, Query(q): Query<Page>) -> Response {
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

async fn clear_history(State(l): State<Lastfm>) -> Response {
    match store::clear_history(&l.db().conn()) {
        Ok(n) => Json(json!({ "removed": n })).into_response(),
        Err(e) => db_error(e),
    }
}

/// `GET /import/summary`: how the fetched history matches the library, and
/// the songs most often left unmatched, for the preview.
async fn summary(State(l): State<Lastfm>) -> Response {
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
    State(l): State<Lastfm>,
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
async fn undo(State(l): State<Lastfm>) -> Response {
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
