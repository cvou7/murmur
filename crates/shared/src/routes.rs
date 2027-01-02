//! HTTP routes, mounted under `/api/shared`.
//!
//! An invite code is only ever in the answer to the one who made it and in the
//! body of the one who uses it: never in an address, a log or an error.

use std::convert::Infallible;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use futures_util::{Stream, StreamExt};
use murmur_core::http::error;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio_stream::wrappers::WatchStream;

use crate::code::Code;
use crate::lists::{Error, Lists, Result, View};
use crate::ops::{self, ListId, Role};
use crate::store::Status;
use crate::Shared;

pub fn router(s: Shared) -> Router {
    Router::new()
        .route("/", get(all).post(share))
        .route("/name", put(name))
        .route("/join", post(join))
        .route("/events", get(events))
        .route("/{id}", axum::routing::delete(forget))
        .route("/{id}/codes", post(invite).delete(end_codes))
        .route("/{id}/people/{who}", put(role))
        .route("/{id}/leave", post(leave))
        .with_state(s)
}

type Body<T> = std::result::Result<Json<T>, JsonRejection>;

/// The rejection's own text can repeat what was sent, so it isn't used.
fn bad() -> Response {
    error(StatusCode::BAD_REQUEST, "that request isn't complete")
}

fn list_id(text: &str) -> Result<ListId> {
    ListId::parse(text).ok_or(Error::NotFound("That playlist isn't shared."))
}

/// Runs the database work off the async threads.
async fn run<T: Send + 'static>(
    s: &Shared,
    f: impl FnOnce(&Lists) -> Result<T> + Send + 'static,
) -> Result<T> {
    let lists = s.lists.clone();
    tokio::task::spawn_blocking(move || f(&lists))
        .await
        .map_err(|e| Error::Failed(e.into()))?
}

fn refuse(e: Error) -> Response {
    let status = match &e {
        Error::Refused(_) => StatusCode::CONFLICT,
        Error::NotFound(_) => StatusCode::NOT_FOUND,
        Error::Failed(e) => {
            tracing::warn!("shared playlists: {e:#}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    error(status, e.to_string())
}

/// The same, for something that changes a list: the friends hear at once.
async fn change<T: Send + 'static>(
    s: &Shared,
    f: impl FnOnce(&Lists) -> Result<T> + Send + 'static,
) -> Result<T> {
    let r = run(s, f).await?;
    s.net.poke();
    Ok(r)
}

fn shown(s: &Shared, v: &View, me: Option<&iroh::PublicKey>) -> Value {
    let on = v.list.status == Status::On;
    let people: Vec<Value> = v
        .state
        .members()
        .iter()
        .map(|m| {
            json!({
                "id": ops::id_text(&m.who),
                "name": m.name,
                "me": Some(&m.who) == me,
                // None for the owner.
                "role": m.role,
                "left": m.left,
                "online": on && s.net.online(&m.who),
                "direct": if on { s.net.direct(&m.who) } else { None },
            })
        })
        .collect();
    json!({
        "id": v.list.id.to_string(),
        "playlist_id": v.list.playlist,
        "status": v.list.status,
        "title": v.state.title().map(|t| t.0),
        "mine": Some(&v.state.owner) == me,
        "can_edit": me.is_some_and(|m| v.state.can_edit(m)),
        "people": people,
        "codes": v.state.invites().count(),
        // Changes whenever anything about the playlist does.
        "version": v.state.root(),
    })
}

async fn all(State(s): State<Shared>) -> Response {
    let got = run(&s, |l| Ok((l.me()?, l.all()?))).await;
    match got {
        Ok((me, views)) => {
            let id = me.as_ref().map(|(k, _)| k.public());
            let lists: Vec<Value> = views
                .iter()
                .filter(|v| v.list.status != Status::Left)
                .map(|v| shown(&s, v, id.as_ref()))
                .collect();
            Json(json!({
                "name": me.map(|(_, n)| n),
                "relay": s.net.relay(),
                "lists": lists,
            }))
            .into_response()
        }
        Err(e) => refuse(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Name {
    name: String,
}

async fn name(State(s): State<Shared>, body: Body<Name>) -> Response {
    let Ok(Json(b)) = body else { return bad() };
    match change(&s, move |l| {
        l.set_name(&b.name)?;
        l.catch_up()
    })
    .await
    {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => refuse(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Share {
    playlist_id: i64,
}

async fn share(State(s): State<Shared>, body: Body<Share>) -> Response {
    let Ok(Json(b)) = body else { return bad() };
    match change(&s, move |l| l.share(b.playlist_id)).await {
        Ok(id) => (StatusCode::CREATED, Json(json!({ "id": id.to_string() }))).into_response(),
        Err(e) => refuse(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Join {
    code: String,
}

async fn join(State(s): State<Shared>, body: Body<Join>) -> Response {
    let Ok(Json(b)) = body else { return bad() };
    let joined = change(&s, move |l| {
        l.join(&Code::parse(&b.code).map_err(Error::Refused)?)
    });
    match joined.await {
        Ok(id) => (StatusCode::CREATED, Json(json!({ "id": id.to_string() }))).into_response(),
        Err(e) => refuse(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoleBody {
    role: Role,
}

async fn invite(State(s): State<Shared>, Path(id): Path<String>, body: Body<RoleBody>) -> Response {
    let Ok(Json(b)) = body else { return bad() };
    match change(&s, move |l| l.invite(&list_id(&id)?, b.role)).await {
        Ok(code) => (
            StatusCode::CREATED,
            Json(json!({ "code": code.text(), "days": crate::lists::CODE_DAYS })),
        )
            .into_response(),
        Err(e) => refuse(e),
    }
}

async fn end_codes(State(s): State<Shared>, Path(id): Path<String>) -> Response {
    done(change(&s, move |l| l.end_codes(&list_id(&id)?)).await)
}

async fn role(
    State(s): State<Shared>,
    Path((id, who)): Path<(String, String)>,
    body: Body<RoleBody>,
) -> Response {
    let Ok(Json(b)) = body else { return bad() };
    done(
        change(&s, move |l| {
            let who =
                ops::person(&who).ok_or(Error::NotFound("That person isn't in this playlist."))?;
            l.set_role(&list_id(&id)?, &who, b.role)
        })
        .await,
    )
}

async fn leave(State(s): State<Shared>, Path(id): Path<String>) -> Response {
    done(change(&s, move |l| l.leave(&list_id(&id)?)).await)
}

async fn forget(State(s): State<Shared>, Path(id): Path<String>) -> Response {
    done(change(&s, move |l| l.forget(&list_id(&id)?)).await)
}

fn done<T>(r: Result<T>) -> Response {
    match r {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => refuse(e),
    }
}

/// Server-sent events: `changed` whenever `GET /` may answer differently.
async fn events(
    State(s): State<Shared>,
) -> Sse<impl Stream<Item = std::result::Result<Event, Infallible>>> {
    let stream = WatchStream::new(s.net.news())
        .map(|n| Ok(Event::default().event("changed").data(n.to_string())));
    Sse::new(stream).keep_alive(KeepAlive::default())
}
