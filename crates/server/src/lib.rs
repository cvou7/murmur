//! The server's routes, kept apart from `main` so tests can build the same app.

pub mod welcome;

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{delete, get};
use axum::{Json, Router};
use murmur_core::http::{error, guard, Guard};
use murmur_core::{covers, source_url, tracks, CoreContext, Module};
use serde_json::json;

#[derive(Clone)]
pub struct App {
    pub ctx: CoreContext,
    pub modules: Arc<Vec<Arc<dyn Module>>>,
    /// Where a song's file goes when the user deletes it with the song:
    /// the system's Recycle Bin, never a delete for good.
    pub bin: Arc<dyn murmur_core::files::Bin>,
    /// What every request has to carry (see `murmur_core::app_key`).
    pub key: murmur_core::AppKey,
}

/// Most tracks one request returns. The whole library fits in a few pages.
const MAX_TRACKS_PAGE: u32 = 5000;

pub fn build_router(app: App) -> Router {
    let mut router = Router::new()
        .route("/health", get(health))
        .route("/api/modules", get(modules))
        .route("/api/welcome", get(welcome::status).delete(welcome::done))
        .route("/api/welcome/tour", delete(welcome::tour_done))
        .route(
            "/api/whats-new",
            get(welcome::whats_new).put(welcome::whats_new_seen),
        )
        .route("/api/tracks", get(list_tracks).post(add_track))
        .route("/api/tracks/lookup", get(lookup_track))
        .route("/api/tracks/years", get(track_years))
        .route("/api/tracks/{id}", get(get_track).delete(remove_track))
        .route(
            "/api/tracks/restore/{token}",
            axum::routing::post(restore_track),
        )
        .route("/api/tracks/{id}/cover", get(cover))
        .route("/api/tracks/{id}/info", get(track_info))
        .route("/api/tracks/{id}/reveal", axum::routing::post(reveal_track))
        .route("/api/privacy", get(get_privacy).put(set_privacy))
        .with_state(app.clone());
    for m in app.modules.iter() {
        router = router.nest(&format!("/api/{}", m.name()), m.router());
    }
    let g = Guard::new(
        app.ctx.config.port,
        &app.ctx.config.allowed_origins,
        app.key.clone(),
    )
    .with_gate(app.modules.iter().find_map(|m| m.gate()));
    router.layer(axum::middleware::from_fn_with_state(g, guard))
}

async fn health(State(app): State<App>) -> Response {
    let mut modules = serde_json::Map::new();
    let mut ok = true;
    for m in app.modules.iter() {
        let h = m.health().await;
        ok &= h.ok;
        modules.insert(
            m.name().to_string(),
            json!({ "ok": h.ok, "details": h.details }),
        );
    }
    Json(json!({
        "status": if ok { "ok" } else { "degraded" },
        "version": env!("CARGO_PKG_VERSION"),
        "modules": modules,
    }))
    .into_response()
}

/// The modules that are on. The UI shows a module's screens only when it's listed.
async fn modules(State(app): State<App>) -> Response {
    let names: Vec<&str> = app.modules.iter().map(|m| m.name()).collect();
    Json(json!({ "modules": names })).into_response()
}

#[derive(serde::Deserialize)]
struct Page {
    limit: Option<u32>,
    offset: Option<u32>,
}

async fn list_tracks(State(app): State<App>, Query(q): Query<Page>) -> Response {
    let conn = app.ctx.db.conn();
    let limit = q.limit.unwrap_or(100).min(MAX_TRACKS_PAGE);
    let result = tracks::list_page(&conn, limit, q.offset.unwrap_or(0))
        .and_then(|t| Ok((t, tracks::count(&conn)?)));
    match result {
        Ok((t, total)) => Json(json!({ "tracks": t, "total": total })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// A song to add to the library from its link, as search shows it.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct AddTrack {
    url: String,
    /// The source's own track ID, for SoundCloud where the link doesn't carry it.
    source_id: Option<String>,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    duration: Option<f64>,
    cover_url: Option<String>,
    /// The year it came out, when the site said.
    year: Option<i32>,
    /// The release date, when the site said more than the year ("2024-05-16").
    released: Option<String>,
}

const MAX_TEXT: usize = 500;

fn text(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().chars().take(MAX_TEXT).collect::<String>())
        .filter(|s| !s.is_empty())
}

/// Builds the new library entry. The link follows the same rules as
/// downloads and streams; everything else is display text.
fn new_track(b: AddTrack) -> Result<tracks::NewTrack, String> {
    let clean = source_url::clean(&b.url).map_err(|e| e.to_string())?;
    let title = text(Some(b.title)).ok_or("a song needs a title")?;
    let source_id = match clean.source_id {
        // The link's own ID wins over anything sent along with it.
        Some(id) => Some(id),
        None => b.source_id.filter(|id| {
            !id.is_empty() && id.len() <= 20 && id.bytes().all(|c| c.is_ascii_digit())
        }),
    };
    let cover_url = b.cover_url.filter(|c| {
        url::Url::parse(c).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some())
    });
    Ok(tracks::NewTrack {
        source: clean.site.source().to_string(),
        source_id,
        source_url: Some(clean.url),
        title,
        artist: text(b.artist),
        album: text(b.album),
        duration: b
            .duration
            .filter(|d| d.is_finite() && *d > 0.0 && *d < 86_400.0),
        cover_url,
        ..Default::default()
    })
}

/// Adds a streaming-only entry: the song is in the library at once and plays
/// as a stream until it's downloaded. Adding a song that's already there
/// returns the existing entry.
async fn add_track(
    State(app): State<App>,
    body: Result<Json<AddTrack>, JsonRejection>,
) -> Response {
    let mut released: Option<String> = None;
    let new = match body.map_err(|e| e.to_string()).and_then(|Json(b)| {
        released = b
            .released
            .as_deref()
            .and_then(tracks::tidy_date)
            .or_else(|| {
                b.year
                    .map(|y| format!("{y:04}"))
                    .as_deref()
                    .and_then(tracks::tidy_date)
            });
        new_track(b)
    }) {
        Ok(n) => n,
        Err(e) => return error(StatusCode::BAD_REQUEST, e),
    };
    let conn = app.ctx.db.conn();
    let existing = tracks::find_song(
        &conn,
        &new.source,
        new.source_id.as_deref(),
        new.source_url.as_deref(),
    );
    let result = match existing {
        Ok(Some(t)) => Ok((t, false)),
        Ok(None) => tracks::insert_or_get(&conn, &new),
        Err(e) => Err(e),
    };
    match result {
        Ok((t, added)) => {
            if let (true, Some(d)) = (added, released.as_deref()) {
                if let Err(e) = tracks::set_released(&conn, t.id, Some(d)) {
                    tracing::warn!("couldn't keep the song's release date: {e}");
                }
            }
            let status = if added {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            (status, Json(json!({ "track": t, "added": added }))).into_response()
        }
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// Files whose date tag is read per pass, and whether a pass is running.
const YEAR_READS_PER_PASS: usize = 300;
static READING_YEARS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `GET /api/tracks/years`: each library song's release date, as precise
/// as known ("2024", "2024-05" or "2024-05-16"; the Released column
/// ). Files whose date tag hasn't been read yet are
/// read in the background, a few hundred at a time; `reading` says so, and
/// asking again later gives their years.
async fn track_years(State(app): State<App>) -> Response {
    use std::sync::atomic::Ordering;
    let (years, unread) = {
        let conn = app.ctx.db.conn();
        let years = match tracks::release_dates(&conn) {
            Ok(y) => y,
            Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        };
        let unread = tracks::files_without_date(&conn, YEAR_READS_PER_PASS).unwrap_or_default();
        (years, unread)
    };
    let reading = !unread.is_empty();
    if reading && !READING_YEARS.swap(true, Ordering::SeqCst) {
        let db = app.ctx.db.clone();
        tokio::task::spawn_blocking(move || {
            for (id, path) in unread {
                // Only read: the file is never changed.
                let date = murmur_core::tags::read(std::path::Path::new(&path))
                    .ok()
                    .and_then(|i| i.released);
                if let Err(e) = tracks::set_released(&db.conn(), id, date.as_deref()) {
                    tracing::warn!("couldn't keep a song's release date: {e}");
                    break;
                }
            }
            READING_YEARS.store(false, Ordering::SeqCst);
        });
    }
    let years: std::collections::HashMap<String, String> =
        years.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    Json(json!({ "years": years, "reading": reading })).into_response()
}

#[derive(serde::Deserialize)]
struct RemoveQuery {
    #[serde(default)]
    keep_file: bool,
    #[serde(default)]
    recycle_file: bool,
    #[serde(default)]
    undo_add: bool,
}

/// `DELETE /api/tracks/{id}`: removes a song from the library.
/// - no flag: only a streaming entry (or one whose file is gone);
/// - `?keep_file=true`: a song with a file too, leaving the file where it is;
/// - `?recycle_file=true`: a song with a file too, sending the file to the
///   Recycle Bin (the user turned that on in the confirm). Never deleted
///   for good: if the bin can't take it, nothing changes;
/// - `?undo_add=true`: taking back an add (an undone playlist import), so
///   plays of the song stay in the log as plays of a stream.
///
/// Everything about the song goes to the archive with it (`archive`), and
/// comes back with Undo or when the song is added again.
async fn remove_track(
    State(app): State<App>,
    Path(id): Path<i64>,
    Query(q): Query<RemoveQuery>,
) -> Response {
    let conn = app.ctx.db.conn();
    let file = if q.recycle_file {
        tracks::File::Recycle(app.bin.as_ref())
    } else if q.keep_file {
        tracks::File::Keep
    } else {
        tracks::File::None
    };
    match tracks::remove(&conn, id, file, q.undo_add) {
        Ok(r) => {
            if r.recycled {
                tracing::info!("song {id} removed, its file sent to the Recycle Bin");
            }
            Json(json!({ "undo": r.undo, "recycled": r.recycled })).into_response()
        }
        Err(tracks::RemoveError::NotFound) => {
            error(StatusCode::NOT_FOUND, format!("no track {id}"))
        }
        Err(tracks::RemoveError::HasFile) => error(
            StatusCode::CONFLICT,
            "this song has a downloaded file, so it can't be removed from here yet",
        ),
        Err(tracks::RemoveError::SharedFile) => error(
            StatusCode::CONFLICT,
            "Another song in your library plays the same file, so it wasn't deleted. Nothing was removed.",
        ),
        Err(tracks::RemoveError::NotRecycled(e)) => {
            tracing::warn!("song {id}: {e}");
            error(
                StatusCode::CONFLICT,
                format!("{e}. The song is still in your library."),
            )
        }
        Err(tracks::RemoveError::Db(e)) => {
            tracing::warn!("couldn't remove track {id}: {e}");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Couldn't remove this song from the library ({e})."),
            )
        }
    }
}

/// `POST /api/tracks/restore/{token}`: puts a removed song back, with its playlist places, rating and the rest.
async fn restore_track(State(app): State<App>, Path(token): Path<i64>) -> Response {
    use murmur_core::trash::RestoreError;
    let conn = app.ctx.db.conn();
    let recycled = murmur_core::trash::recycled_file(&conn, token);
    match murmur_core::trash::restore(&conn, token) {
        Ok(id) => {
            // The song is back; its file comes out of the Recycle Bin after
            // it, so a library scan sees a file it already knows.
            let mut file_back = None;
            if let Some(path) = recycled {
                let back = app.bin.put_back(std::path::Path::new(&path));
                if let Err(e) = &back {
                    tracing::warn!("couldn't take {path} out of the Recycle Bin: {e}");
                }
                file_back = Some(matches!(back, Ok(true)));
            }
            Json(json!({ "id": id, "file_back": file_back })).into_response()
        }
        Err(RestoreError::Gone) => error(
            StatusCode::NOT_FOUND,
            "that removal can't be undone any more",
        ),
        Err(RestoreError::InLibrary) => error(
            StatusCode::CONFLICT,
            "that song is in the library again, so it can't be restored",
        ),
        Err(RestoreError::Db(e)) => {
            tracing::warn!("couldn't restore song (undo {token}): {e}");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Couldn't bring the song back ({e})."),
            )
        }
    }
}

/// `GET /api/privacy`: what the user keeps out of Last.fm and ListenBrainz.
async fn get_privacy(
    State(app): State<App>,
    axum::extract::Query(q): axum::extract::Query<PrivacyScope>,
) -> Response {
    match murmur_core::privacy::list_in(&app.ctx.db.conn(), q.scope) {
        Ok(l) => Json(l).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(serde::Deserialize)]
struct PrivacyScope {
    #[serde(default)]
    scope: murmur_core::privacy::Scope,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PrivacyChange {
    /// `song` (library ID), `folder` (path) or `playlist` (ID).
    kind: murmur_core::privacy::Kind,
    /// Which list: `scrobble` (the default) or `discord`.
    #[serde(default)]
    scope: murmur_core::privacy::Scope,
    refs: Vec<String>,
    excluded: bool,
}

/// `PUT /api/privacy {"kind", "refs": [...], "excluded"}`: keeps songs,
/// folders or playlists out of other services' scrobbles, or lets them back in.
/// Plays are still logged in Murmur either way.
async fn set_privacy(
    State(app): State<App>,
    body: Result<Json<PrivacyChange>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("that request isn't right: {e}"),
            )
        }
    };
    use murmur_core::privacy::{self, Kind};
    if b.refs.len() > privacy::MAX_CHANGE || b.refs.iter().any(|r| r.is_empty() || r.len() > 1024) {
        return error(StatusCode::BAD_REQUEST, "that's too many, or an empty one");
    }
    let bad = match b.kind {
        Kind::Song | Kind::Playlist => b.refs.iter().any(|r| r.parse::<i64>().is_err()),
        Kind::Folder => b.refs.iter().any(|r| {
            // A full path: a drive (D:\ or D:/), a share (\\), or a rooted path.
            let t = r.trim().as_bytes();
            let drive = t.len() >= 3
                && t[0].is_ascii_alphabetic()
                && t[1] == b':'
                && matches!(t[2], b'/' | b'\\');
            !drive && !matches!(t.first(), Some(b'/' | b'\\'))
        }),
    };
    if bad {
        return error(
            StatusCode::BAD_REQUEST,
            "songs and playlists are numbers; a folder is a full path",
        );
    }
    let mut conn = app.ctx.db.conn();
    if let Err(e) = privacy::set_in(&mut conn, b.scope, b.kind, &b.refs, b.excluded) {
        return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    match privacy::list_in(&conn, b.scope) {
        Ok(l) => Json(l).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(serde::Deserialize)]
struct Lookup {
    url: String,
}

/// `GET /api/tracks/lookup?url=`: the library entry for a song on a site,
/// found the way adding it would find it, or 404 when it isn't in the
/// library. Adds nothing.
async fn lookup_track(State(app): State<App>, Query(q): Query<Lookup>) -> Response {
    let clean = match source_url::clean(&q.url) {
        Ok(c) => c,
        Err(e) => return error(StatusCode::BAD_REQUEST, e.to_string()),
    };
    let found = tracks::find_song(
        &app.ctx.db.conn(),
        clean.site.source(),
        clean.source_id.as_deref(),
        Some(&clean.url),
    );
    match found {
        Ok(Some(t)) => Json(t).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "that song isn't in the library"),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn get_track(State(app): State<App>, Path(id): Path<i64>) -> Response {
    match tracks::get(&app.ctx.db.conn(), id) {
        Ok(Some(t)) => Json(t).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, format!("no track {id}")),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `GET /api/tracks/{id}/cover`: THE picture of a library song, used by
/// every screen (rows, playlist and folder covers, the sidebar, artist pages,
/// the player). One rule, decided only here, so no screen can drift:
/// 0. the cover the user took with Look up metadata;
/// 1. the picture inside the song's file, when the file is there;
/// 2. the site's picture saved with the song;
/// 3. the site's picture found from the song's link: a YouTube video's
///    thumbnail, or SoundCloud's (looked up once by search, then saved).
async fn cover(State(app): State<App>, Path(id): Path<i64>) -> Response {
    let track = match tracks::get(&app.ctx.db.conn(), id) {
        Ok(Some(t)) => t,
        Ok(None) => return error(StatusCode::NOT_FOUND, format!("no track {id}")),
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let picked = tracks::chosen(&app.ctx.db.conn(), id)
        .ok()
        .and_then(|c| c.cover_url)
        .filter(|u| u.starts_with("https://"));
    if let Some(u) = picked {
        return Redirect::temporary(&u).into_response();
    }
    if let Some(path) = track.file_path.clone() {
        // Reading tags is blocking file work. A file that's gone has none.
        let found = tokio::task::spawn_blocking(move || covers::read(std::path::Path::new(&path)))
            .await
            .ok()
            .flatten();
        if let Some(c) = found {
            return (
                [
                    (header::CONTENT_TYPE, c.mime),
                    // Short, so a cover changed in a tag editor shows up soon.
                    (header::CACHE_CONTROL, "private, max-age=300".to_string()),
                ],
                c.data,
            )
                .into_response();
        }
    }
    let search_on = app.modules.iter().any(|m| m.name() == "search");
    match site_art(&track, search_on) {
        Some(u) => Redirect::temporary(&u).into_response(),
        None => error(StatusCode::NOT_FOUND, "this song has no cover art"),
    }
}

/// Where a library song's site picture is, when its file has none (steps 2
/// and 3 of [`cover`]).
fn site_art(track: &tracks::Track, search_on: bool) -> Option<String> {
    if let Some(u) = track
        .cover_url
        .as_deref()
        .filter(|u| u.starts_with("https://"))
    {
        return Some(u.to_string());
    }
    let clean = source_url::clean(track.source_url.as_deref()?).ok()?;
    match clean.site {
        source_url::Site::Youtube | source_url::Site::YoutubeMusic => {
            // `mqdefault` always exists and, unlike `hqdefault`, has no
            // black bars (those show as a squashed picture in a square).
            let id = clean.source_id?;
            Some(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
        }
        // Search looks it up (SoundCloud's oEmbed) and saves it with the song.
        source_url::Site::Soundcloud if search_on => {
            let q: String = url::form_urlencoded::byte_serialize(clean.url.as_bytes()).collect();
            Some(format!("/api/search/cover?url={q}"))
        }
        source_url::Site::Soundcloud => None,
    }
}

/// `GET /api/tracks/{id}/info`: what the song info view shows about the
/// file (size, format, bitrate). A song with no file answers with its file
/// fields empty.
async fn track_info(State(app): State<App>, Path(id): Path<i64>) -> Response {
    let track = match tracks::get(&app.ctx.db.conn(), id) {
        Ok(Some(t)) => t,
        Ok(None) => return error(StatusCode::NOT_FOUND, format!("no track {id}")),
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let path = track.file_path.clone();
    let file = tokio::task::spawn_blocking(move || {
        let p = std::path::PathBuf::from(path?);
        let meta = std::fs::metadata(&p).ok().filter(|m| m.is_file())?;
        let props = murmur_core::tags::audio_props(&p).unwrap_or_default();
        Some((meta.len(), props))
    })
    .await
    .ok()
    .flatten();
    Json(json!({
        "track": track,
        "file_exists": file.is_some(),
        "size_bytes": file.as_ref().map(|f| f.0),
        "audio": file.map(|f| f.1),
    }))
    .into_response()
}

/// `POST /api/tracks/{id}/reveal`: shows the song's file in the system's
/// file manager. The path comes from the library, never from the request.
async fn reveal_track(State(app): State<App>, Path(id): Path<i64>) -> Response {
    let track = match tracks::get(&app.ctx.db.conn(), id) {
        Ok(Some(t)) => t,
        Ok(None) => return error(StatusCode::NOT_FOUND, format!("no track {id}")),
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let Some(path) = track
        .file_path
        .filter(|p| std::path::Path::new(p).is_file())
    else {
        return error(
            StatusCode::NOT_FOUND,
            "this song's file isn't on this computer",
        );
    };
    match reveal(&path) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

fn reveal(path: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer wants backslashes, and answers with exit code 1 even when it worked.
        let p = path.replace('/', "\\");
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{p}\""))
            .spawn()?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .args(["-R", path])
            .spawn()?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = std::path::Path::new(path)
            .parent()
            .map(|d| d.to_path_buf())
            .unwrap_or_default();
        std::process::Command::new("xdg-open").arg(dir).spawn()?;
        Ok(())
    }
}
