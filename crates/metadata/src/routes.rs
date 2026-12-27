//! HTTP routes, mounted under `/api/metadata`.
//!
//! - `GET /{track_id}/lookup`: the song now, what was picked before, and
//!   every candidate with its fit marks and before → after rows. Slow: it
//!   asks the sites. `lookup_id` names the answer for Apply.
//! - `POST /{track_id}/apply` `{"lookup_id", "candidate", "fields": [..]}`:
//!   writes the ticked fields of one candidate.
//!   `?title=&artist=` searches the catalogs with the user's own words.
//! - `POST /{track_id}/typed` `{"title", "artist", "album", "kind",
//!   "released"}`: details the user typed ("Edited by you").
//! - `POST /{track_id}/none`: "None of these" (remembered; nothing changes).
//! - `POST /{track_id}/undo`: takes the last pick back, unless something
//!   else changed the song since.
//! - `POST /album/plan` `{"lookup_id", "candidate", "track_ids": [..]}`: the
//!   release's tracks paired with the album's songs.
//! - `POST /album/apply` `{"plan_id", "songs": [{"track_id", "fields"}]}`:
//!   applies the paired songs together (one batch).
//! - `POST /batch/{batch}/undo`: takes a batch back.
//! - `/resolve/…`: the Resolve metadata page, see `resolve`.

#![allow(clippy::result_large_err)]

use std::collections::HashMap;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use murmur_core::names;
use murmur_core::{covers, tracks};
use serde::Deserialize;
use serde_json::json;

use crate::album::{self, Song};
use crate::apply::{self, UndoError};
use crate::candidate::Row;
use crate::candidate::{Candidate, Field, ALL_FIELDS};
use crate::lookup::{self, Offered};
use crate::samecover::{self, Print};
use crate::store::{self, Pick, Summary};
use crate::Metadata;
use crate::{catalogs, sources};

const MAX_ALBUM: usize = 300;

pub fn router(m: Metadata) -> Router {
    Router::new()
        .route("/{track_id}/lookup", get(look_up))
        .route("/{track_id}/apply", post(apply_one))
        .route("/{track_id}/typed", post(typed))
        .route("/{track_id}/none", post(none))
        .route("/{track_id}/undo", post(undo_one))
        .route("/album/plan", post(album_plan))
        .route("/album/apply", post(album_apply))
        .route("/batch/{batch}/undo", post(undo_batch))
        .with_state(m.clone())
        .nest("/resolve", crate::resolve::router(m))
}

pub(crate) fn internal(e: impl std::fmt::Display) -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

fn summary(m: &Metadata, p: &Pick) -> Summary {
    let c = p.candidate.as_ref();
    Summary {
        state: p.state.clone(),
        source_label: c.map(|c| c.source_label.clone()),
        title: c.map(|c| c.title.clone()),
        album: c.and_then(|c| c.album.clone()),
        kind: c.and_then(|c| c.kind.clone()),
        released: c.and_then(|c| c.released.clone()),
        fields: p.fields.clone(),
        picked_at: p.picked_at.clone(),
        can_undo: p.state == "picked"
            && p.after
                .as_ref()
                .is_some_and(|a| apply::can_undo(&m.db, p.track_id, a)),
    }
}

/// The song and the other songs on its album in the library: the same
/// album name and an artist in common. Empty when the song has no album.
fn album_songs(m: &Metadata, track_id: i64) -> Vec<i64> {
    let conn = m.db.conn();
    let Ok(Some(t)) = tracks::get(&conn, track_id) else {
        return Vec::new();
    };
    let Some(album) = t.album.as_deref().map(str::trim).filter(|a| !a.is_empty()) else {
        return Vec::new();
    };
    let mine: Vec<String> = t
        .artist
        .as_deref()
        .map(names::artist_keys)
        .unwrap_or_default();
    let Ok(mut st) = conn.prepare(
        "SELECT id, artist FROM tracks WHERE hidden = 0 AND lower(trim(album)) = lower(?1) ORDER BY id",
    ) else {
        return Vec::new();
    };
    let rows = st.query_map([album], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?))
    });
    let mut out: Vec<i64> = rows
        .map(|rows| {
            rows.flatten()
                .filter(|(id, a)| {
                    *id == track_id
                        || a.as_deref()
                            .is_some_and(|a| names::artist_keys(a).iter().any(|k| mine.contains(k)))
                })
                .map(|(id, _)| id)
                .collect()
        })
        .unwrap_or_default();
    out.truncate(MAX_ALBUM);
    out
}

fn file_status(m: &Metadata, track_id: i64) -> &'static str {
    let Ok(Some(t)) = tracks::get(&m.db.conn(), track_id) else {
        return "none";
    };
    if apply::file_left_alone(&m.db, &t) {
        "left_alone"
    } else if t
        .file_path
        .as_deref()
        .is_some_and(|p| std::path::Path::new(p).is_file())
    {
        "written"
    } else {
        "none"
    }
}

/// Longest search word or typed detail.
const MAX_TYPED: usize = 300;

#[derive(Deserialize, Default)]
struct Search {
    title: Option<String>,
    artist: Option<String>,
    /// An album name: search whole releases instead of songs (Look up on
    /// an album; picking one goes to the album step).
    album: Option<String>,
    /// `false`: ask no site yet (the panel opens on the song; the user
    /// presses Search). Only what the song's site said when downloaded.
    ask: Option<bool>,
}

/// A typed box: trimmed, `None` when empty.
fn typed_text(v: Option<String>) -> Result<Option<String>, &'static str> {
    let v = v.map(|v| names::tidy(&v)).filter(|v| !v.is_empty());
    match v {
        Some(v) if v.chars().count() > MAX_TYPED => Err("that's longer than any detail can be"),
        v => Ok(v),
    }
}

async fn look_up(
    State(m): State<Metadata>,
    Path(track_id): Path<i64>,
    Query(search): Query<Search>,
) -> Response {
    let t = match tracks::get(&m.db.conn(), track_id) {
        Ok(Some(t)) => t,
        Ok(None) => return error(StatusCode::NOT_FOUND, "that song isn't in the library"),
        Err(e) => return internal(e),
    };
    let current = match apply::current(&m.db, track_id) {
        Ok(c) => c,
        Err(e) => return internal(e),
    };
    // The user's own words search the catalogs; fit still compares with
    // the song as it is.
    let (title, artist, album) = match (
        typed_text(search.title),
        typed_text(search.artist),
        typed_text(search.album),
    ) {
        (Ok(t), Ok(a), Ok(al)) => (t, a, al),
        (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => {
            return error(StatusCode::BAD_REQUEST, e)
        }
    };
    if let Some(name) = album {
        return look_up_releases(&m, track_id, current, name, artist).await;
    }
    let searched = title.is_some() || artist.is_some();
    let mut query = current.clone();
    if let Some(t) = title {
        query.title = t;
    }
    if searched {
        query.artist = artist;
    }
    // All sources at once; each says its own trouble.
    let (mut p1, mut p2, mut p3, mut p4, mut p5) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let ask = search.ask.unwrap_or(true);
    let (own, mb, apple, dz, ytm) = if ask {
        tokio::join!(
            lookup::own(&m, &t, true, &mut p1),
            lookup::musicbrainz(&m, &query, searched, &mut p2),
            lookup::itunes(&m, &query, &mut p3),
            lookup::deezer(&m, &query, &mut p4),
            lookup::ytmusic(&m, &query, &mut p5),
        )
    } else {
        (
            lookup::own(&m, &t, false, &mut p1).await,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
    };
    let problems: Vec<String> = [p1, p2, p3, p4, p5].concat();
    let mut candidates: Vec<Candidate> = Vec::new();
    candidates.extend(own);
    candidates.extend(mb);
    candidates.extend(apple);
    candidates.extend(dz);
    // The song's own YouTube Music page is already there as its own source.
    let own_link = candidates
        .iter()
        .find(|c| c.source == "own")
        .and_then(|c| c.link.clone());
    candidates.extend(ytm.into_iter().filter(|c| {
        let video = c.id.trim_start_matches("ytm:");
        own_link.as_deref().is_none_or(|l| !l.contains(video))
    }));
    let mut offered: Vec<Offered> = candidates
        .into_iter()
        .map(|c| lookup::offer(&current, c))
        .collect();
    lookup::order(&mut offered);
    let now = if ask {
        current_print(&m, &t).await
    } else {
        None
    };
    mark_same_covers(
        &m,
        now,
        offered.iter_mut().flat_map(|o| o.rows.iter_mut()).collect(),
    )
    .await;
    let lookup_id = m.remember_lookup(
        track_id,
        offered.iter().map(|o| o.candidate.clone()).collect(),
    );
    let pick = store::get(&m.db.conn(), track_id).ok().flatten();
    let picked = pick.map(|p| summary(&m, &p));
    Json(json!({
        "lookup_id": lookup_id,
        "track_id": track_id,
        "current": current,
        "picked": picked,
        "candidates": offered,
        "releases": false,
        "asked": ask,
        "problems": problems,
        "file": file_status(&m, track_id),
        "album_songs": album_songs(&m, track_id).len(),
    }))
    .into_response()
}

/// Covers compared at most per lookup (each is one download).
const MAX_COVERS: usize = 12;

/// The print of the cover the song shows now, in the app's cover order:
/// the cover taken with Look up, the file's picture, the site's saved
/// picture. `None` when there's none of those (nothing is compared then).
async fn current_print(m: &Metadata, t: &tracks::Track) -> Option<Print> {
    let chosen = tracks::chosen(&m.db.conn(), t.id)
        .ok()
        .and_then(|c| c.cover_url)
        .filter(|u| u.starts_with("https://"));
    if let Some(u) = chosen {
        return fetch_print(m, u).await;
    }
    if let Some(path) = t.file_path.clone() {
        let found = tokio::task::spawn_blocking(move || {
            covers::read(std::path::Path::new(&path)).and_then(|c| samecover::print(&c.data))
        })
        .await
        .ok()
        .flatten();
        if found.is_some() {
            return found;
        }
    }
    let saved = t.cover_url.clone().filter(|u| u.starts_with("https://"))?;
    fetch_print(m, saved).await
}

async fn fetch_print(m: &Metadata, url: String) -> Option<Print> {
    let bytes = m.sources.picture(url).await?;
    tokio::task::spawn_blocking(move || samecover::print(&bytes))
        .await
        .ok()
        .flatten()
}

fn mark_same(r: &mut Row) {
    r.same = true;
    r.tick = false;
}

/// Marks cover rows whose picture is the song's own cover as "same", so
/// they aren't offered as a change.
async fn mark_same_covers(m: &Metadata, now: Option<Print>, rows: Vec<&mut Row>) {
    let Some(now) = now else { return };
    let mut covers: Vec<&mut Row> = rows
        .into_iter()
        .filter(|r| r.field == Field::Cover && !r.same)
        .collect();
    let mut urls: Vec<String> = Vec::new();
    for r in &covers {
        if !urls.contains(&r.new) && urls.len() < MAX_COVERS {
            urls.push(r.new.clone());
        }
    }
    let prints =
        futures_util::future::join_all(urls.iter().map(|u| fetch_print(m, u.clone()))).await;
    let same: Vec<&String> = urls
        .iter()
        .zip(prints)
        .filter(|(_, p)| p.is_some_and(|p| samecover::same(now, p)))
        .map(|(u, _)| u)
        .collect();
    for r in covers.iter_mut() {
        if same.contains(&&r.new) {
            mark_same(r);
        }
    }
}

/// Look up on an album: releases named like `name`, each to be used for
/// the album step. Fit compares the release with the song's album.
async fn look_up_releases(
    m: &Metadata,
    track_id: i64,
    current: crate::candidate::Current,
    name: String,
    artist: Option<String>,
) -> Response {
    let query = crate::candidate::Current {
        title: name,
        artist: artist.clone(),
        ..Default::default()
    };
    let mut problems = Vec::new();
    let found = crate::releases::search(m, &query, &mut problems).await;
    let as_album = crate::candidate::Current {
        title: current.album.clone().unwrap_or_default(),
        artist: current.artist.clone(),
        ..Default::default()
    };
    let mut offered: Vec<Offered> = found
        .into_iter()
        .map(|c| Offered {
            fit: crate::candidate::fit(&as_album, &c),
            rows: Vec::new(),
            candidate: c,
        })
        .collect();
    offered.sort_by_key(|o| {
        (
            o.fit.title != crate::candidate::Same::Same,
            o.fit.artists == crate::candidate::Same::Other,
        )
    });
    let lookup_id = m.remember_lookup(
        track_id,
        offered.iter().map(|o| o.candidate.clone()).collect(),
    );
    let pick = store::get(&m.db.conn(), track_id).ok().flatten();
    Json(json!({
        "lookup_id": lookup_id,
        "track_id": track_id,
        "current": current,
        "picked": pick.map(|p| summary(m, &p)),
        "candidates": offered,
        "releases": true,
        "asked": true,
        "problems": problems,
        "file": file_status(m, track_id),
        "album_songs": album_songs(m, track_id).len(),
    }))
    .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyBody {
    lookup_id: u64,
    candidate: String,
    fields: Vec<Field>,
}

/// Drops a cover the release doesn't really have (MusicBrainz releases
/// often have none). Returns a note when it was dropped.
pub(crate) async fn check_cover(
    m: &Metadata,
    c: &Candidate,
    fields: &mut Vec<Field>,
) -> Option<String> {
    if !fields.contains(&Field::Cover) {
        return None;
    }
    let ok = match c.cover_url.as_deref() {
        Some(u) if u.starts_with("https://") => {
            !c.release_cover || m.sources.exists(u.to_string()).await
        }
        _ => false,
    };
    if ok {
        return None;
    }
    fields.retain(|f| *f != Field::Cover);
    Some(format!(
        "{} has no cover for this release, so the cover wasn't changed.",
        c.source_label
    ))
}

pub(crate) fn record(
    m: &Metadata,
    track_id: i64,
    c: &Candidate,
    fields: &[Field],
    batch: Option<String>,
) -> anyhow::Result<()> {
    let (before, after) = apply::apply(&m.db, track_id, c, fields)?;
    store::stack(
        &m.db.conn(),
        Pick {
            track_id,
            state: "picked".into(),
            candidate: Some(c.clone()),
            fields: fields.to_vec(),
            before: Some(before),
            after: Some(after),
            batch,
            picked_at: String::new(),
            earlier: Vec::new(),
        },
    )?;
    Ok(())
}

fn dedupe_fields(fields: Vec<Field>) -> Vec<Field> {
    ALL_FIELDS
        .into_iter()
        .filter(|f| fields.contains(f))
        .collect()
}

async fn apply_one(
    State(m): State<Metadata>,
    Path(track_id): Path<i64>,
    body: Result<Json<ApplyBody>, JsonRejection>,
) -> Response {
    let Json(b) = match body {
        Ok(b) => b,
        Err(e) => return error(StatusCode::BAD_REQUEST, e.body_text()),
    };
    let Some(looked) = m.looked(b.lookup_id).filter(|l| l.track_id == track_id) else {
        return error(
            StatusCode::GONE,
            "that lookup has expired; look the song up again",
        );
    };
    let Some(c) = looked
        .candidates
        .iter()
        .find(|c| c.id == b.candidate)
        .cloned()
    else {
        return error(StatusCode::BAD_REQUEST, "no such candidate");
    };
    let mut fields = dedupe_fields(b.fields);
    if fields.is_empty() {
        return error(StatusCode::BAD_REQUEST, "nothing ticked to take");
    }
    let note = check_cover(&m, &c, &mut fields).await;
    if fields.is_empty() {
        return error(
            StatusCode::CONFLICT,
            note.unwrap_or_else(|| "nothing to take".into()),
        );
    }
    let m2 = m.clone();
    let r = tokio::task::spawn_blocking(move || record(&m2, track_id, &c, &fields, None)).await;
    match r {
        Ok(Ok(())) => {
            let track = tracks::get(&m.db.conn(), track_id).ok().flatten();
            Json(json!({ "track": track, "file": file_status(&m, track_id), "note": note }))
                .into_response()
        }
        Ok(Err(e)) => internal(format!("{e:#}")),
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TypedBody {
    title: Option<String>,
    /// Names with ", " between them.
    artist: Option<String>,
    album: Option<String>,
    kind: Option<String>,
    released: Option<String>,
}

/// Details the user typed, saved like a pick ("Edited by you"). On a
/// streaming song it's Murmur's own override: the site's details stay in
/// its saved page data and come back with Undo or "Use site details".
async fn typed(
    State(m): State<Metadata>,
    Path(track_id): Path<i64>,
    body: Result<Json<TypedBody>, JsonRejection>,
) -> Response {
    let Json(b) = match body {
        Ok(b) => b,
        Err(e) => return error(StatusCode::BAD_REQUEST, e.body_text()),
    };
    match tracks::get(&m.db.conn(), track_id) {
        Ok(Some(_)) => {}
        Ok(None) => return error(StatusCode::NOT_FOUND, "that song isn't in the library"),
        Err(e) => return internal(e),
    }
    let boxes = [b.title, b.artist, b.album, b.kind, b.released].map(typed_text);
    let mut v = Vec::new();
    for x in boxes {
        match x {
            Ok(x) => v.push(x),
            Err(e) => return error(StatusCode::BAD_REQUEST, e),
        }
    }
    let [title, artist, album, kind, released]: [Option<String>; 5] = v.try_into().expect("five");
    if let Some(k) = &kind {
        if !["album", "ep", "single"].contains(&k.as_str()) {
            return error(
                StatusCode::BAD_REQUEST,
                "release type is album, ep or single",
            );
        }
    }
    let released = match released {
        Some(d) => match tracks::tidy_date(&d) {
            Some(d) => Some(d),
            None => {
                return error(
                    StatusCode::BAD_REQUEST,
                    "write the date like 2024, 2024-05 or 2024-05-16",
                )
            }
        },
        None => None,
    };
    let c = Candidate {
        id: "typed".into(),
        source: "typed".into(),
        source_label: "Edited by you".into(),
        title: title.unwrap_or_default(),
        artists: artist
            .map(|a| {
                a.split(',')
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
        album,
        kind,
        released,
        ..Default::default()
    };
    let current = match apply::current(&m.db, track_id) {
        Ok(c) => c,
        Err(e) => return internal(e),
    };
    let fields: Vec<Field> = crate::candidate::rows(&current, &c)
        .into_iter()
        .filter(|r| !r.same && r.field != Field::Cover)
        .map(|r| r.field)
        .collect();
    if fields.is_empty() {
        return error(
            StatusCode::CONFLICT,
            "nothing typed differs from the song now",
        );
    }
    let m2 = m.clone();
    let r = tokio::task::spawn_blocking(move || record(&m2, track_id, &c, &fields, None)).await;
    match r {
        Ok(Ok(())) => {
            let track = tracks::get(&m.db.conn(), track_id).ok().flatten();
            Json(json!({ "track": track, "file": file_status(&m, track_id), "note": null }))
                .into_response()
        }
        Ok(Err(e)) => internal(format!("{e:#}")),
        Err(e) => internal(e),
    }
}

async fn none(State(m): State<Metadata>, Path(track_id): Path<i64>) -> Response {
    let conn = m.db.conn();
    match tracks::get(&conn, track_id) {
        Ok(Some(_)) => {}
        Ok(None) => return error(StatusCode::NOT_FOUND, "that song isn't in the library"),
        Err(e) => return internal(e),
    }
    // A pick that still holds stays undoable: "None of these" only says no
    // candidate fits now.
    if let Ok(Some(p)) = store::get(&conn, track_id) {
        if p.state == "picked" {
            return StatusCode::NO_CONTENT.into_response();
        }
    }
    let saved = store::save(
        &conn,
        &Pick {
            track_id,
            state: "none".into(),
            candidate: None,
            fields: Vec::new(),
            before: None,
            after: None,
            batch: None,
            picked_at: String::new(),
            earlier: Vec::new(),
        },
    );
    match saved {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => internal(e),
    }
}

pub(crate) fn undo_pick(m: &Metadata, p: &Pick) -> Result<(), UndoError> {
    let (Some(before), Some(after)) = (&p.before, &p.after) else {
        return Err(UndoError::Failed(anyhow::anyhow!("nothing to undo")));
    };
    apply::undo(&m.db, p.track_id, before, after)?;
    store::unstack(&m.db.conn(), p)?;
    Ok(())
}

async fn undo_one(State(m): State<Metadata>, Path(track_id): Path<i64>) -> Response {
    let r = tokio::task::spawn_blocking(move || -> Result<Option<tracks::Track>, Response> {
        let p = store::get(&m.db.conn(), track_id).map_err(internal)?;
        let Some(p) = p.filter(|p| p.state == "picked") else {
            return Err(error(StatusCode::CONFLICT, "nothing to undo for this song"));
        };
        match undo_pick(&m, &p) {
            Ok(()) => Ok(tracks::get(&m.db.conn(), track_id).ok().flatten()),
            Err(UndoError::ChangedSince) => Err(error(
                StatusCode::CONFLICT,
                "the song changed since, so Undo would lose that change",
            )),
            Err(UndoError::Failed(e)) => Err(internal(format!("{e:#}"))),
        }
    })
    .await;
    match r {
        Ok(Ok(track)) => Json(json!({ "track": track })).into_response(),
        Ok(Err(resp)) => resp,
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanBody {
    lookup_id: u64,
    candidate: String,
    /// The album's songs; left out, the looked-up song's album in the library.
    track_ids: Option<Vec<i64>>,
}

async fn album_plan(
    State(m): State<Metadata>,
    body: Result<Json<PlanBody>, JsonRejection>,
) -> Response {
    let Json(b) = match body {
        Ok(b) => b,
        Err(e) => return error(StatusCode::BAD_REQUEST, e.body_text()),
    };
    let Some(looked) = m.looked(b.lookup_id) else {
        return error(
            StatusCode::GONE,
            "that lookup has expired; look the song up again",
        );
    };
    let track_ids = match b.track_ids {
        Some(ids) => ids,
        None => album_songs(&m, looked.track_id),
    };
    if track_ids.is_empty() || track_ids.len() > MAX_ALBUM {
        return error(
            StatusCode::BAD_REQUEST,
            "this song's album has no songs to match",
        );
    }
    let Some(c) = looked
        .candidates
        .iter()
        .find(|c| c.id == b.candidate)
        .cloned()
    else {
        return error(StatusCode::BAD_REQUEST, "no such candidate");
    };
    let (Some(site), Some(rid)) = (c.release_site.clone(), c.release_id.clone()) else {
        return error(StatusCode::CONFLICT, "this match isn't on a release");
    };
    // The release's tracks, from where the candidate came.
    let mut release = c.clone();
    let tracks_found = if site == "musicbrainz" {
        if !sources::is_mbid(&rid) {
            return error(StatusCode::BAD_REQUEST, "not a MusicBrainz release");
        }
        let ask = m.sources.musicbrainz(
            format!("release/{rid}"),
            vec![(
                "inc".into(),
                "recordings+artist-credits+release-groups".into(),
            )],
        );
        match ask.await {
            Ok(Some(v)) => {
                if let Some(t) = v.get("title").and_then(|x| x.as_str()) {
                    release.album = Some(t.trim().to_string());
                }
                sources::parse_release_tracks(&v)
            }
            Ok(None) => {
                return error(
                    StatusCode::NOT_FOUND,
                    "MusicBrainz doesn't have that release any more",
                )
            }
            Err(e) => {
                return error(
                    StatusCode::BAD_GATEWAY,
                    format!("MusicBrainz didn't answer: {e:#}"),
                )
            }
        }
    } else if site == "itunes" || site == "deezer" {
        if !catalogs::is_number_id(&rid) {
            return error(StatusCode::BAD_REQUEST, "not a release");
        }
        let (url, query) = if site == "itunes" {
            (
                catalogs::ITUNES_LOOKUP.to_string(),
                vec![
                    ("id".to_string(), rid.clone()),
                    ("entity".to_string(), "song".to_string()),
                ],
            )
        } else {
            (format!("{}album/{rid}", catalogs::DEEZER), Vec::new())
        };
        match m.sources.web_json(url, query).await {
            Ok(Some(v)) => {
                let (title, tracks) = if site == "itunes" {
                    catalogs::parse_itunes_album(&v)
                } else {
                    catalogs::parse_deezer_album(&v)
                };
                if title.is_some() {
                    release.album = title;
                }
                tracks
            }
            Ok(None) => return error(StatusCode::NOT_FOUND, "that release isn't there any more"),
            Err(e) => {
                return error(
                    StatusCode::BAD_GATEWAY,
                    format!("{} didn't answer: {e:#}", c.source_label),
                )
            }
        }
    } else {
        let Some(url) = sources::release_page(&site, &rid) else {
            return error(StatusCode::BAD_REQUEST, "not a release page");
        };
        match m.sources.listing(url).await {
            Ok(v) => sources::parse_listing(&v),
            Err(e) => {
                return error(
                    StatusCode::BAD_GATEWAY,
                    format!("the site didn't answer: {e:#}"),
                )
            }
        }
    };
    let mut songs = Vec::new();
    for id in track_ids.iter().copied() {
        match apply::current(&m.db, id) {
            Ok(current) => songs.push(Song {
                track_id: id,
                current,
            }),
            Err(_) => continue,
        }
    }
    let mut plan = album::plan(&release, &tracks_found, &songs);
    // The release's one cover against each paired song's cover.
    if let Some(url) = release
        .cover_url
        .clone()
        .filter(|u| u.starts_with("https://"))
    {
        if let Some(theirs) = fetch_print(&m, url).await {
            for p in plan.pairs.iter_mut() {
                let t = tracks::get(&m.db.conn(), p.track_id).ok().flatten();
                let Some(t) = t else { continue };
                if current_print(&m, &t)
                    .await
                    .is_some_and(|mine| samecover::same(mine, theirs))
                {
                    p.rows
                        .iter_mut()
                        .filter(|r| r.field == Field::Cover)
                        .for_each(mark_same);
                }
            }
        }
    }
    let pairs: HashMap<i64, Candidate> = plan
        .pairs
        .iter()
        .map(|p| (p.track_id, p.candidate.clone()))
        .collect();
    let plan_id = m.remember_plan(pairs);
    Json(json!({
        "plan_id": plan_id,
        "release": {
            "title": release.album,
            "kind": release.kind,
            "released": release.released,
            "cover_url": release.cover_url,
            "source_label": release.source_label,
            "link": release.link,
        },
        "pairs": plan.pairs,
        "songs_left": plan.songs_left,
        "tracks_left": plan.tracks_left,
    }))
    .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AlbumSong {
    track_id: i64,
    fields: Vec<Field>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AlbumApplyBody {
    plan_id: u64,
    songs: Vec<AlbumSong>,
}

async fn album_apply(
    State(m): State<Metadata>,
    body: Result<Json<AlbumApplyBody>, JsonRejection>,
) -> Response {
    let Json(b) = match body {
        Ok(b) => b,
        Err(e) => return error(StatusCode::BAD_REQUEST, e.body_text()),
    };
    if b.songs.len() > MAX_ALBUM {
        return error(StatusCode::BAD_REQUEST, "too many songs at once");
    }
    let Some(plan) = m.planned(b.plan_id) else {
        return error(
            StatusCode::GONE,
            "that album plan has expired; look it up again",
        );
    };
    let mut todo: Vec<(i64, Candidate, Vec<Field>)> = Vec::new();
    for s in b.songs {
        let Some(c) = plan.pairs.get(&s.track_id) else {
            return error(
                StatusCode::BAD_REQUEST,
                "a song that isn't paired in the plan",
            );
        };
        let fields = dedupe_fields(s.fields);
        if !fields.is_empty() {
            todo.push((s.track_id, c.clone(), fields));
        }
    }
    // One cover check for the release.
    let mut note = None;
    if let Some((_, c, _)) = todo.iter().find(|(_, _, f)| f.contains(&Field::Cover)) {
        let mut f = vec![Field::Cover];
        note = check_cover(&m, &c.clone(), &mut f).await;
        if note.is_some() {
            for (_, _, fields) in todo.iter_mut() {
                fields.retain(|x| *x != Field::Cover);
            }
            todo.retain(|(_, _, f)| !f.is_empty());
        }
    }
    let batch = m.new_batch();
    let m2 = m.clone();
    let b2 = batch.clone();
    let r = tokio::task::spawn_blocking(move || {
        let mut applied = 0;
        for (id, c, fields) in todo {
            match record(&m2, id, &c, &fields, Some(b2.clone())) {
                Ok(()) => applied += 1,
                Err(e) => tracing::warn!(track_id = id, "album details not applied: {e:#}"),
            }
        }
        applied
    })
    .await;
    match r {
        Ok(applied) => {
            Json(json!({ "applied": applied, "batch": batch, "note": note })).into_response()
        }
        Err(e) => internal(e),
    }
}

async fn undo_batch(State(m): State<Metadata>, Path(batch): Path<String>) -> Response {
    let r = tokio::task::spawn_blocking(move || -> Result<(usize, usize), Response> {
        let picks = store::in_batch(&m.db.conn(), &batch).map_err(internal)?;
        let (mut undone, mut kept) = (0, store::buried(&m.db.conn(), &batch).map_err(internal)?);
        for p in picks.iter().filter(|p| p.state == "picked") {
            match undo_pick(&m, p) {
                Ok(()) => undone += 1,
                Err(_) => kept += 1,
            }
        }
        Ok((undone, kept))
    })
    .await;
    match r {
        Ok(Ok((undone, kept))) => {
            Json(json!({ "undone": undone, "changed_since": kept })).into_response()
        }
        Ok(Err(resp)) => resp,
        Err(e) => internal(e),
    }
}
