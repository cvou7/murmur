//! HTTP routes, mounted under `/api/playlists`.

use axum::body::Bytes;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::DefaultBodyLimit;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use serde::Deserialize;
use serde_json::json;

use crate::store::{self, Error};
use crate::{folders, m3u, murmur, site, Playlists};

/// Most songs one request may add or ask about.
const MAX_IDS: usize = 5000;

pub fn router(p: Playlists) -> Router {
    Router::new()
        .route("/", get(list).post(create))
        .route("/membership", get(membership))
        .route("/folders", post(create_folder))
        .route("/folders/{id}/parent", post(move_folder))
        .route(
            "/folders/{id}",
            get(get_folder).patch(rename_folder).delete(remove_folder),
        )
        .route("/folders/{id}/tracks", get(folder_tracks))
        .route("/folders/{id}/murmur", get(folder_murmur_text))
        .route("/folders/{id}/export-murmur", post(export_folder_murmur))
        .route("/murmur/preview", post(murmur_preview))
        .route("/murmur/import", post(murmur_import))
        .route("/unavailable", get(unavailable))
        .route("/site", post(save_site))
        .route(
            "/site/{id}",
            axum::routing::patch(refresh_site).delete(remove_site),
        )
        .route("/site/{id}/folder", post(move_site))
        .route("/{id}", get(get_one).patch(edit).delete(remove_playlist))
        .route("/{id}/folder", post(move_to_folder))
        .route(
            "/{id}/picture",
            get(get_picture)
                .put(put_picture)
                .delete(remove_picture)
                // A little over the picture limit, so the answer says why.
                .layer(DefaultBodyLimit::max(store::MAX_PICTURE + 1024)),
        )
        .route("/{id}/tracks", post(add))
        .route("/{id}/entries/remove", post(remove_entries))
        .route("/{id}/entries/move", post(move_entries))
        .route("/{id}/entries/restore", post(restore_entries))
        .route("/{id}/entries/order", post(set_order))
        .route("/{id}/entries/{entry}", delete(remove_entry))
        .route("/{id}/entries/{entry}/move", post(move_entry))
        .route("/{id}/m3u", get(m3u_text))
        .route("/{id}/export", post(export))
        .route("/{id}/murmur", get(murmur_text))
        .route("/{id}/export-murmur", post(export_murmur))
        .layer(axum::middleware::from_fn_with_state(p.clone(), after))
        .with_state(p)
}

/// Tells whoever shares playlists that one may have changed.
async fn after(
    State(p): State<Playlists>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let reads = req.method() == axum::http::Method::GET;
    let res = next.run(req).await;
    if !reads && res.status().is_success() {
        p.shared.changed();
    }
    res
}

/// Refuses to change the songs of a playlist a friend only lets the user
/// listen to.
fn songs_fixed(p: &Playlists, id: i64) -> Option<Response> {
    let why = p.shared.limits(id).songs?;
    Some(error(StatusCode::FORBIDDEN, why))
}

fn fail(e: Error) -> Response {
    match e {
        Error::NotFound(m) => error(StatusCode::NOT_FOUND, m),
        Error::Invalid(m) => error(StatusCode::BAD_REQUEST, m),
        Error::Db(m) => error(StatusCode::INTERNAL_SERVER_ERROR, m),
    }
}

fn answer<T: serde::Serialize>(r: store::Result<T>) -> Response {
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => fail(e),
    }
}

fn body<T>(b: Result<Json<T>, JsonRejection>, expected: &str) -> Result<T, Box<Response>> {
    b.map(|Json(v)| v).map_err(|e| {
        Box::new(error(
            StatusCode::BAD_REQUEST,
            format!("expected {expected}: {e}"),
        ))
    })
}

/// Every playlist, folder and saved site playlist, each by name.
async fn list(State(p): State<Playlists>) -> Response {
    let conn = p.db.conn();
    answer((|| {
        Ok(json!({
            "playlists": store::list(&conn)?,
            "folders": folders::list(&conn)?,
            "site_playlists": site::list(&conn)?,
        }))
    })())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveSite {
    site: murmur_core::pages::Site,
    site_id: String,
    title: String,
    #[serde(default)]
    owner: Option<String>,
    #[serde(default)]
    cover_url: Option<String>,
    #[serde(default)]
    track_count: Option<u32>,
    #[serde(default)]
    folder_id: Option<i64>,
}

/// `POST /api/playlists/site {"site": "youtube", "site_id": "PL…", "title":
/// "…", "owner", "cover_url", "track_count", "folder_id"}`: saves a site
/// playlist as the site has it (or refreshes one already saved).
async fn save_site(
    State(p): State<Playlists>,
    b: Result<Json<SaveSite>, JsonRejection>,
) -> Response {
    match body(
        b,
        r#"{"site": "youtube", "site_id": "...", "title": "..."}"#,
    ) {
        Ok(b) => {
            let d = site::Details {
                title: b.title,
                owner: b.owner,
                cover_url: b.cover_url,
                track_count: b.track_count,
            };
            match site::save(&p.db.conn(), b.site, &b.site_id, &d, b.folder_id) {
                Ok(s) => (StatusCode::CREATED, Json(s)).into_response(),
                Err(e) => fail(e),
            }
        }
        Err(r) => *r,
    }
}

/// `PATCH /api/playlists/site/{id} {"title", "owner", "cover_url",
/// "track_count"}`: what the site says now.
async fn refresh_site(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<site::Details>, JsonRejection>,
) -> Response {
    match body(b, r#"{"title": "..."}"#) {
        Ok(d) => answer(site::refresh(&p.db.conn(), id, &d)),
        Err(r) => *r,
    }
}

/// `POST /api/playlists/site/{id}/folder {"folder_id": 3}` (or `null`).
async fn move_site(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<InFolder>, JsonRejection>,
) -> Response {
    match body(b, r#"{"folder_id": 1}"#) {
        Ok(b) => answer(site::set_folder(&p.db.conn(), id, b.folder_id)),
        Err(r) => *r,
    }
}

/// `DELETE /api/playlists/site/{id}`: out of the library; it held no songs.
async fn remove_site(State(p): State<Playlists>, Path(id): Path<i64>) -> Response {
    match site::remove(&p.db.conn(), id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Name {
    name: String,
}

async fn create(State(p): State<Playlists>, b: Result<Json<Name>, JsonRejection>) -> Response {
    let b = match body(b, r#"{"name": "..."}"#) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    match store::create(&p.db.conn(), &b.name) {
        Ok(s) => (StatusCode::CREATED, Json(s)).into_response(),
        Err(e) => fail(e),
    }
}

async fn get_one(State(p): State<Playlists>, Path(id): Path<i64>) -> Response {
    answer(store::get(&p.db.conn(), id))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    name: Option<String>,
    /// An empty one clears it.
    description: Option<String>,
}

/// `PATCH /api/playlists/{id} {"name": "...", "description": "..."}`, either or both.
async fn edit(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<Edit>, JsonRejection>,
) -> Response {
    let b = match body(b, r#"{"name": "...", "description": "..."}"#) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    if let Some(why) = p.shared.limits(id).details {
        return error(StatusCode::FORBIDDEN, why);
    }
    let conn = p.db.conn();
    let mut result = store::summary(&conn, id);
    if let Some(name) = &b.name {
        result = store::rename(&conn, id, name);
    }
    if let (Ok(_), Some(text)) = (&result, &b.description) {
        result = store::describe(&conn, id, text);
    }
    answer(result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InFolder {
    /// `null` for the top level.
    folder_id: Option<i64>,
}

/// `POST /api/playlists/{id}/folder {"folder_id": 3}` (or `null`).
async fn move_to_folder(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<InFolder>, JsonRejection>,
) -> Response {
    match body(b, r#"{"folder_id": 1}"#) {
        Ok(b) => answer(store::set_folder(&p.db.conn(), id, b.folder_id)),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewFolder {
    name: String,
    /// The folder to make it in; none for the top level.
    #[serde(default)]
    parent_id: Option<i64>,
}

async fn create_folder(
    State(p): State<Playlists>,
    b: Result<Json<NewFolder>, JsonRejection>,
) -> Response {
    let b = match body(b, r#"{"name": "...", "parent_id": 1}"#) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    match folders::create(&p.db.conn(), &b.name, b.parent_id) {
        Ok(f) => (StatusCode::CREATED, Json(f)).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InParent {
    /// `null` for the top level.
    parent_id: Option<i64>,
}

/// `POST /api/playlists/folders/{id}/parent {"parent_id": 3}` (or `null`).
async fn move_folder(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<InParent>, JsonRejection>,
) -> Response {
    match body(b, r#"{"parent_id": 1}"#) {
        Ok(b) => answer(folders::set_parent(&p.db.conn(), id, b.parent_id)),
        Err(r) => *r,
    }
}

/// `GET /api/playlists/{id}/picture`: the picture the user chose.
async fn get_picture(State(p): State<Playlists>, Path(id): Path<i64>) -> Response {
    match store::picture(&p.db.conn(), id) {
        Ok(Some((mime, data))) => (
            [
                (header::CONTENT_TYPE, mime),
                // The address carries a version, so a new picture is a new address.
                (header::CACHE_CONTROL, "max-age=31536000, immutable".into()),
            ],
            data,
        )
            .into_response(),
        Ok(None) => error(
            StatusCode::NOT_FOUND,
            format!("playlist {id} has no picture"),
        ),
        Err(e) => fail(e),
    }
}

/// `PUT /api/playlists/{id}/picture` with the image as the body.
async fn put_picture(State(p): State<Playlists>, Path(id): Path<i64>, bytes: Bytes) -> Response {
    answer(store::set_picture(&p.db.conn(), id, &bytes))
}

/// `DELETE /api/playlists/{id}/picture`: back to the cover from the songs.
async fn remove_picture(State(p): State<Playlists>, Path(id): Path<i64>) -> Response {
    answer(store::clear_picture(&p.db.conn(), id))
}

async fn get_folder(State(p): State<Playlists>, Path(id): Path<i64>) -> Response {
    answer(folders::view(&p.db.conn(), id))
}

async fn rename_folder(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<Name>, JsonRejection>,
) -> Response {
    match body(b, r#"{"name": "..."}"#) {
        Ok(b) => answer(folders::rename(&p.db.conn(), id, &b.name)),
        Err(r) => *r,
    }
}

/// Deletes the folder only: its playlists move to the top level.
async fn remove_folder(State(p): State<Playlists>, Path(id): Path<i64>) -> Response {
    match folders::delete(&mut p.db.conn(), id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => fail(e),
    }
}

/// The songs a folder plays, in order, each once.
async fn folder_tracks(State(p): State<Playlists>, Path(id): Path<i64>) -> Response {
    answer(folders::tracks(&p.db.conn(), id).map(|t| json!({ "tracks": t })))
}

/// Deletes the playlist only: its songs stay in the library, files untouched.
async fn remove_playlist(State(p): State<Playlists>, Path(id): Path<i64>) -> Response {
    match store::delete(&p.db.conn(), id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrackIds {
    track_ids: Vec<i64>,
}

/// `POST /api/playlists/{id}/tracks {"track_ids": [...]}`: library songs to
/// add at the end. Songs already in the playlist are skipped and counted.
async fn add(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<TrackIds>, JsonRejection>,
) -> Response {
    if let Some(no) = songs_fixed(&p, id) {
        return no;
    }
    let b = match body(b, r#"{"track_ids": [1, 2]}"#) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    if b.track_ids.len() > MAX_IDS {
        return error(StatusCode::BAD_REQUEST, "too many songs at once");
    }
    answer(store::add(&mut p.db.conn(), id, &b.track_ids))
}

async fn remove_entry(State(p): State<Playlists>, Path((id, entry)): Path<(i64, i64)>) -> Response {
    if let Some(no) = songs_fixed(&p, id) {
        return no;
    }
    match store::remove(&mut p.db.conn(), id, entry) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveTo {
    to: usize,
}

/// `POST /api/playlists/{id}/entries/{entry}/move {"to": 0}`
async fn move_entry(
    State(p): State<Playlists>,
    Path((id, entry)): Path<(i64, i64)>,
    b: Result<Json<MoveTo>, JsonRejection>,
) -> Response {
    if let Some(no) = songs_fixed(&p, id) {
        return no;
    }
    match body(b, r#"{"to": <position>}"#) {
        Ok(b) => match store::move_entry(&mut p.db.conn(), id, entry, b.to) {
            Ok(()) => StatusCode::NO_CONTENT.into_response(),
            Err(e) => fail(e),
        },
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryIds {
    entry_ids: Vec<i64>,
}

/// `POST /api/playlists/{id}/entries/remove {"entry_ids": [1, 2]}`: takes a
/// selection out. `{"removed": 2}`.
async fn remove_entries(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<EntryIds>, JsonRejection>,
) -> Response {
    if let Some(no) = songs_fixed(&p, id) {
        return no;
    }
    let b = match body(b, r#"{"entry_ids": [1, 2]}"#) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    if b.entry_ids.len() > MAX_IDS {
        return error(StatusCode::BAD_REQUEST, "too many songs at once");
    }
    match store::remove_many(&mut p.db.conn(), id, &b.entry_ids) {
        Ok(n) => Json(json!({ "removed": n })).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreBody {
    items: Vec<store::Restore>,
}

/// `POST /api/playlists/{id}/entries/restore {"items": [{"track_id": 1,
/// "position": 0, "added_at": "..."}]}`: puts removed songs back where they
/// were (undo). `{"restored": 1}`.
async fn restore_entries(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<RestoreBody>, JsonRejection>,
) -> Response {
    if let Some(no) = songs_fixed(&p, id) {
        return no;
    }
    let b = match body(
        b,
        r#"{"items": [{"track_id": 1, "position": 0, "added_at": "..."}]}"#,
    ) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    if b.items.len() > MAX_IDS {
        return error(StatusCode::BAD_REQUEST, "too many songs at once");
    }
    match store::restore(&mut p.db.conn(), id, &b.items) {
        Ok(n) => Json(json!({ "restored": n })).into_response(),
        Err(e) => fail(e),
    }
}

/// `POST /api/playlists/{id}/entries/order {"entry_ids": [3, 1, 2]}`: sets the
/// whole order (undoing a reorder).
async fn set_order(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<EntryIds>, JsonRejection>,
) -> Response {
    if let Some(no) = songs_fixed(&p, id) {
        return no;
    }
    let b = match body(b, r#"{"entry_ids": [3, 1, 2]}"#) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    if b.entry_ids.len() > MAX_IDS {
        return error(StatusCode::BAD_REQUEST, "too many songs at once");
    }
    match store::set_order(&mut p.db.conn(), id, &b.entry_ids) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveMany {
    entry_ids: Vec<i64>,
    slot: usize,
}

/// `POST /api/playlists/{id}/entries/move {"entry_ids": [1, 2], "slot": 0}`:
/// moves a selection together into the gap before the entry at `slot`.
async fn move_entries(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<MoveMany>, JsonRejection>,
) -> Response {
    if let Some(no) = songs_fixed(&p, id) {
        return no;
    }
    let b = match body(b, r#"{"entry_ids": [1, 2], "slot": <position>}"#) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    if b.entry_ids.len() > MAX_IDS {
        return error(StatusCode::BAD_REQUEST, "too many songs at once");
    }
    match store::move_entries(&mut p.db.conn(), id, &b.entry_ids, b.slot) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct Tracks {
    tracks: String,
}

/// `GET /api/playlists/membership?tracks=1,2,3`: for each song in any
/// playlist, which ones. `{"tracks": {"1": [{"id", "name"}]}}`.
async fn membership(
    State(p): State<Playlists>,
    q: Result<Query<Tracks>, QueryRejection>,
) -> Response {
    let Ok(Query(q)) = q else {
        return error(StatusCode::BAD_REQUEST, "expected ?tracks=1,2,3");
    };
    let ids: Result<Vec<i64>, _> = q
        .tracks
        .split(',')
        .filter(|s| !s.is_empty())
        .map(str::parse)
        .collect();
    let Ok(ids) = ids else {
        return error(StatusCode::BAD_REQUEST, "expected ?tracks=1,2,3");
    };
    if ids.len() > MAX_IDS {
        return error(StatusCode::BAD_REQUEST, "too many songs at once");
    }
    answer(store::membership(&p.db.conn(), &ids).map(|m| {
        let map: serde_json::Map<String, serde_json::Value> = m
            .into_iter()
            .map(|(t, lists)| (t.to_string(), json!(lists)))
            .collect();
        json!({ "tracks": map })
    }))
}

/// `GET /api/playlists/{id}/m3u`: the M3U text, for saving from a browser.
async fn m3u_text(State(p): State<Playlists>, Path(id): Path<i64>) -> Response {
    let pl = match store::get(&p.db.conn(), id) {
        Ok(pl) => pl,
        Err(e) => return fail(e),
    };
    let e = m3u::render(&pl);
    (
        [
            (
                header::CONTENT_TYPE,
                "audio/x-mpegurl; charset=utf-8".to_string(),
            ),
            (
                header::HeaderName::from_static("x-murmur-left-out"),
                e.left_out.to_string(),
            ),
        ],
        e.text,
    )
        .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportTo {
    path: String,
    /// The user confirmed replacing a file Murmur didn't make.
    #[serde(default)]
    replace: bool,
}

/// `POST /api/playlists/{id}/export {"path": "C:/.../Gym.m3u8"}`: writes the
/// M3U file where the user chose in the save dialog.
async fn export(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<ExportTo>, JsonRejection>,
) -> Response {
    let b = match body(b, r#"{"path": "<full path to a .m3u8 file>"}"#) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let target = match m3u::check_target(&b.path) {
        Ok(t) => t,
        Err(m) => return error(StatusCode::BAD_REQUEST, m),
    };
    let pl = match store::get(&p.db.conn(), id) {
        Ok(pl) => pl,
        Err(e) => return fail(e),
    };
    let e = m3u::render(&pl);
    let (path, text, db, replace) = (target.clone(), e.text, p.db.clone(), b.replace);
    let written =
        tokio::task::spawn_blocking(move || m3u::write(&db.conn(), &path, &text, replace)).await;
    match written {
        Ok(Ok(())) => {
            tracing::info!(playlist = id, songs = e.written, "exported M3U");
            Json(json!({
                "path": target.display().to_string(),
                "written": e.written,
                "left_out": e.left_out,
            }))
            .into_response()
        }
        Ok(Err(murmur_core::files::FileError::NeedsConfirm(_))) => (
            StatusCode::CONFLICT,
            Json(json!({
                "error": format!(
                    "{} already exists and wasn't made by Murmur",
                    target.display()
                ),
                "needs_confirm": true,
            })),
        )
            .into_response(),
        Ok(Err(err)) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("couldn't write {}: {err}", target.display()),
        ),
        Err(err) => error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    }
}

// ----- The Murmur playlist format ---------------------------------

fn murmur_answer(f: store::Result<murmur::File>) -> Response {
    match f {
        Ok(f) => (
            [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
            murmur::to_text(&f),
        )
            .into_response(),
        Err(e) => fail(e),
    }
}

/// `GET /api/playlists/{id}/murmur`: the file's text, for saving from a browser.
async fn murmur_text(State(p): State<Playlists>, Path(id): Path<i64>) -> Response {
    murmur_answer(murmur::export_playlist(&p.db.conn(), id))
}

async fn folder_murmur_text(State(p): State<Playlists>, Path(id): Path<i64>) -> Response {
    murmur_answer(murmur::export_folder(&p.db.conn(), id))
}

async fn write_murmur(
    p: Playlists,
    b: Result<Json<ExportTo>, JsonRejection>,
    make: impl FnOnce(&rusqlite::Connection) -> store::Result<murmur::File>,
) -> Response {
    let b = match body(b, r#"{"path": "<full path to a .murmur-playlist file>"}"#) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let target = match murmur::check_target(&b.path) {
        Ok(t) => t,
        Err(m) => return error(StatusCode::BAD_REQUEST, m),
    };
    let file = match make(&p.db.conn()) {
        Ok(f) => f,
        Err(e) => return fail(e),
    };
    let text = murmur::to_text(&file);
    let (path, db, replace) = (target.clone(), p.db.clone(), b.replace);
    let written = tokio::task::spawn_blocking(move || {
        murmur_core::files::write_chosen(&db.conn(), &path, text.as_bytes(), replace)
    })
    .await;
    match written {
        Ok(Ok(())) => Json(json!({ "path": target.display().to_string() })).into_response(),
        Ok(Err(murmur_core::files::FileError::NeedsConfirm(_))) => (
            StatusCode::CONFLICT,
            Json(json!({
                "error": format!("{} already exists and wasn't made by Murmur", target.display()),
                "needs_confirm": true,
            })),
        )
            .into_response(),
        Ok(Err(err)) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("couldn't write {}: {err}", target.display()),
        ),
        Err(err) => error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
    }
}

/// `POST /api/playlists/{id}/export-murmur {"path": ".../Gym.murmur-playlist"}`.
async fn export_murmur(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<ExportTo>, JsonRejection>,
) -> Response {
    write_murmur(p, b, |c| murmur::export_playlist(c, id)).await
}

/// `POST /api/playlists/folders/{id}/export-murmur`: the folder with everything inside.
async fn export_folder_murmur(
    State(p): State<Playlists>,
    Path(id): Path<i64>,
    b: Result<Json<ExportTo>, JsonRejection>,
) -> Response {
    write_murmur(p, b, |c| murmur::export_folder(c, id)).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FromFile {
    path: String,
}

fn read_file(b: Result<Json<FromFile>, JsonRejection>) -> Result<murmur::File, Box<Response>> {
    let b = body(b, r#"{"path": "<full path to a .murmur-playlist file>"}"#)?;
    let p = std::path::PathBuf::from(&b.path);
    if b.path.len() > 1024 || !p.is_absolute() {
        return Err(Box::new(error(
            StatusCode::BAD_REQUEST,
            "pick a .murmur-playlist file",
        )));
    }
    murmur::read(&p).map_err(|e| Box::new(fail(e)))
}

/// `POST /api/playlists/murmur/preview {"path"}`: what an import would do.
async fn murmur_preview(
    State(p): State<Playlists>,
    b: Result<Json<FromFile>, JsonRejection>,
) -> Response {
    let f = match read_file(b) {
        Ok(f) => f,
        Err(r) => return *r,
    };
    answer(murmur::preview(&p.db.conn(), &f))
}

/// `POST /api/playlists/murmur/import {"path"}`: brings it in, all or nothing.
async fn murmur_import(
    State(p): State<Playlists>,
    b: Result<Json<FromFile>, JsonRejection>,
) -> Response {
    let f = match read_file(b) {
        Ok(f) => f,
        Err(r) => return *r,
    };
    let r = murmur::import(&mut p.db.conn(), &f);
    if let Ok(i) = &r {
        tracing::info!(
            playlists = i.playlist_ids.len(),
            songs = i.totals.songs,
            "imported a Murmur playlist file"
        );
    }
    match r {
        Ok(i) => (StatusCode::CREATED, Json(i)).into_response(),
        Err(e) => fail(e),
    }
}

/// `GET /api/playlists/unavailable`: songs a playlist file couldn't bring back.
async fn unavailable(State(p): State<Playlists>) -> Response {
    match murmur::unavailable(&p.db.conn()) {
        Ok(list) => Json(json!({
            "songs": list
                .into_iter()
                .map(|(id, name)| json!({ "track_id": id, "file_name": name }))
                .collect::<Vec<_>>()
        }))
        .into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
