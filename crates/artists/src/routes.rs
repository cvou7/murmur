use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use serde::Deserialize;
use serde_json::json;

use crate::identity::{self, PageKey};
use crate::index::Index;
use crate::{library, local, mb, store, Artists};

pub fn router(a: Artists) -> Router {
    Router::new()
        .route("/identity", get(get_identity))
        .route("/local", post(get_local))
        .route("/library", get(get_library))
        .route("/library/album/{track_id}", get(get_album))
        .route("/credits", get(credits))
        .route("/links", post(add_link))
        .route("/links/{id}", delete(remove_link))
        .route("/site-credits", post(add_site_credits))
        .route("/aliases", post(add_alias))
        .route("/aliases/{id}", delete(remove_alias))
        .route("/musicbrainz", get(find_musicbrainz))
        .with_state(a)
}

fn db_fail(e: rusqlite::Error) -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

/// `GET /library`: every album and artist the library's songs make, for the
/// library panel.
async fn get_library(State(a): State<Artists>) -> Response {
    match library::lists(&a.db) {
        Ok(l) => Json(l).into_response(),
        Err(e) => db_fail(e),
    }
}

/// `GET /library/album/{track_id}`: the album that song is on, with its songs
/// in order, or null when it's on none.
async fn get_album(State(a): State<Artists>, Path(track_id): Path<i64>) -> Response {
    let conn = a.db.conn();
    let res = library::album_of(&conn, track_id).and_then(|album| {
        let Some(album) = album else {
            return Ok(json!(null));
        };
        let mut songs = Vec::new();
        for id in &album.tracks {
            songs.extend(murmur_core::tracks::get(&conn, *id)?);
        }
        Ok(json!({ "album": album, "songs": songs }))
    });
    match res {
        Ok(v) => Json(v).into_response(),
        Err(e) => db_fail(e),
    }
}

#[derive(Deserialize)]
struct IdentityQuery {
    site: String,
    id: String,
    /// The name the page shows, for site pages.
    name: Option<String>,
    refresh: Option<u8>,
    /// 1: answer only from what's stored, without asking MusicBrainz.
    quick: Option<u8>,
}

/// `GET /identity?site=local&id=Otuka[&quick=1]`: who the artist is, where else they
/// are, their links, other names and genres.
async fn get_identity(State(a): State<Artists>, Query(q): Query<IdentityQuery>) -> Response {
    let page = match PageKey::parse(&q.site, &q.id) {
        Ok(p) => p,
        Err(e) => return error(StatusCode::BAD_REQUEST, e),
    };
    let hint = q
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty() && n.chars().count() <= 300);
    match identity::identity(&a, &page, hint, q.refresh == Some(1), q.quick == Some(1)).await {
        Ok(i) => Json(i).into_response(),
        Err(e) => db_fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalBody {
    names: Vec<String>,
}

/// `POST /local {"names": ["alyx trick", "trustt"]}`: the library's songs
/// and albums under these names.
async fn get_local(
    State(a): State<Artists>,
    body: Result<Json<LocalBody>, JsonRejection>,
) -> Response {
    let names = match body {
        Ok(Json(b)) => b.names,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"names\": [...]}}: {e}"),
            )
        }
    };
    if names.is_empty() || names.len() > 50 || names.iter().any(|n| n.chars().count() > 300) {
        return error(StatusCode::BAD_REQUEST, "give 1 to 50 artist names");
    }
    let conn = a.db.conn();
    let res = Index::load(&conn).and_then(|idx| local::artist(&conn, &idx, &names));
    match res {
        Ok(l) => Json(l).into_response(),
        Err(e) => db_fail(e),
    }
}

/// `GET /credits`: each library song's artists, as names, so each can be a link.
async fn credits(State(a): State<Artists>) -> Response {
    match Index::load(&a.db.conn()) {
        Ok(idx) => {
            // Each name in the artist's most used spelling, so a list reads
            // the same everywhere ("Lucy bedroque" shows as "Lucy Bedroque").
            let credits: std::collections::HashMap<i64, Vec<String>> = idx
                .by_track
                .iter()
                .map(|(id, names)| {
                    let names = names
                        .iter()
                        .map(|n| {
                            idx.get(n)
                                .map(|a| a.name.clone())
                                .unwrap_or_else(|| n.clone())
                        })
                        .collect();
                    (*id, names)
                })
                .collect();
            Json(json!({ "credits": credits })).into_response()
        }
        Err(e) => db_fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkBody {
    site: String,
    id: String,
    url: String,
}

/// `POST /links {"site", "id", "url"}`: the user adds a link on a page.
async fn add_link(
    State(a): State<Artists>,
    body: Result<Json<LinkBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"site\", \"id\", \"url\"}}: {e}"),
            )
        }
    };
    let page = match PageKey::parse(&b.site, &b.id) {
        Ok(p) => p,
        Err(e) => return error(StatusCode::BAD_REQUEST, e),
    };
    if matches!(page, PageKey::MusicBrainz(_) | PageKey::Discogs(_)) {
        return error(
            StatusCode::BAD_REQUEST,
            "links are added on library or site pages",
        );
    }
    let url = b.url.trim();
    if url.len() > 2000 {
        return error(StatusCode::BAD_REQUEST, "that link is too long");
    }
    let Some(kind) = mb::read_link("", url) else {
        return error(StatusCode::BAD_REQUEST, "that isn't an https link");
    };
    // Store the link in its one accepted form.
    let url = match kind {
        mb::LinkKind::MusicBrainz(id) => format!("https://musicbrainz.org/artist/{id}"),
        mb::LinkKind::Youtube { channel, music } => {
            if music {
                format!("https://music.youtube.com/channel/{channel}")
            } else {
                format!("https://www.youtube.com/channel/{channel}")
            }
        }
        mb::LinkKind::Soundcloud(id) => format!("https://soundcloud.com/{id}"),
        mb::LinkKind::Other(l) => l.url,
    };
    let conn = a.db.conn();
    let k = page.db_key();
    if identity::link_key(&url).as_deref() == Some(k.as_str()) {
        return error(StatusCode::BAD_REQUEST, "that's this page");
    }
    match store::add_link(&conn, &k, &url) {
        Ok(id) => {
            // What the page is tied to may change: look again next time.
            let _ = store::recheck(&conn, &[k]);
            (StatusCode::CREATED, Json(json!({ "id": id, "url": url }))).into_response()
        }
        Err(e) => db_fail(e),
    }
}

async fn remove_link(State(a): State<Artists>, Path(id): Path<i64>) -> Response {
    let conn = a.db.conn();
    match store::remove_link(&conn, id) {
        Ok(Some(k)) => {
            let _ = store::recheck(&conn, &[k]);
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(None) => error(StatusCode::NOT_FOUND, format!("no link {id}")),
        Err(e) => db_fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AliasBody {
    /// The page the user is on.
    site: String,
    id: String,
    name: String,
    /// The other name: a SoundCloud, YouTube or MusicBrainz link, or an
    /// artist name from the library.
    other: String,
    /// What to call a linked page (a library name brings its own).
    other_name: Option<String>,
}

fn clean(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty() && s.chars().count() <= 300).then(|| s.to_string())
}

/// `POST /aliases`: the user says another page is the same person under
/// another name. Both pages stay separate and link to each other.
async fn add_alias(
    State(a): State<Artists>,
    body: Result<Json<AliasBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"site\", \"id\", \"name\", \"other\"}}: {e}"),
            )
        }
    };
    let page = match PageKey::parse(&b.site, &b.id) {
        Ok(p) => p,
        Err(e) => return error(StatusCode::BAD_REQUEST, e),
    };
    let Some(name) = clean(&b.name) else {
        return error(StatusCode::BAD_REQUEST, "the page needs a name");
    };
    let Some(other) = clean(&b.other) else {
        return error(StatusCode::BAD_REQUEST, "give a link or a library artist");
    };
    let given = b.other_name.as_deref().and_then(clean);
    let conn = a.db.conn();
    let (other_key, other_name) = if other.contains("://") {
        match mb::read_link("", &other) {
            Some(mb::LinkKind::Soundcloud(slug)) => {
                (format!("soundcloud:{slug}"), given.unwrap_or(slug))
            }
            Some(mb::LinkKind::Youtube { channel, .. }) => (
                format!("youtube:{channel}"),
                given.unwrap_or_else(|| "YouTube channel".into()),
            ),
            Some(mb::LinkKind::MusicBrainz(id)) => (
                format!("musicbrainz:{id}"),
                given.unwrap_or_else(|| "MusicBrainz artist".into()),
            ),
            _ => {
                return error(
                    StatusCode::BAD_REQUEST,
                    "use a SoundCloud, YouTube or MusicBrainz artist link",
                )
            }
        }
    } else {
        let idx = match Index::load(&conn) {
            Ok(i) => i,
            Err(e) => return db_fail(e),
        };
        match idx.get(&other) {
            Some(artist) => (identity::local_key(&artist.name), artist.name.clone()),
            None => {
                return error(
                    StatusCode::BAD_REQUEST,
                    format!("no artist called \"{other}\" in your library"),
                )
            }
        }
    };
    let this = page.db_key();
    if this == other_key {
        return error(StatusCode::BAD_REQUEST, "that's this page");
    }
    match store::add_alias(&conn, (&this, &name), (&other_key, &other_name)) {
        Ok(id) => (
            StatusCode::CREATED,
            Json(json!({ "id": id, "name": other_name })),
        )
            .into_response(),
        Err(e) => db_fail(e),
    }
}

async fn remove_alias(State(a): State<Artists>, Path(id): Path<i64>) -> Response {
    match store::remove_alias(&a.db.conn(), id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => error(StatusCode::NOT_FOUND, format!("no alias {id}")),
        Err(e) => db_fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SiteCreditBody {
    name: String,
    site: String,
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SiteCreditsBody {
    track_id: i64,
    credits: Vec<SiteCreditBody>,
}

/// `POST /site-credits {"track_id", "credits": [{"name", "site", "id"}]}`:
/// the artist pages a site linked on a song just saved from it.
async fn add_site_credits(
    State(a): State<Artists>,
    body: Result<Json<SiteCreditsBody>, JsonRejection>,
) -> Response {
    let b = match body {
        Ok(Json(b)) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"track_id\", \"credits\": [...]}}: {e}"),
            )
        }
    };
    if b.credits.len() > 20 {
        return error(StatusCode::BAD_REQUEST, "at most 20 credits");
    }
    let mut rows = Vec::new();
    for c in &b.credits {
        let Some(name) = clean(&c.name) else {
            return error(StatusCode::BAD_REQUEST, "each credit needs a name");
        };
        let page = match PageKey::parse(&c.site, &c.id) {
            Ok(p @ (PageKey::Youtube(_) | PageKey::Soundcloud(_))) => p,
            _ => {
                return error(
                    StatusCode::BAD_REQUEST,
                    "credits are YouTube or SoundCloud pages",
                )
            }
        };
        let (site, id) = match page {
            PageKey::Youtube(id) => ("youtube", id),
            PageKey::Soundcloud(id) => ("soundcloud", id),
            _ => unreachable!(),
        };
        rows.push((name, site.to_string(), id));
    }
    let conn = a.db.conn();
    let exists: bool = match conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM tracks WHERE id = ?1)",
        [b.track_id],
        |r| r.get(0),
    ) {
        Ok(e) => e,
        Err(e) => return db_fail(e),
    };
    if !exists {
        return error(StatusCode::NOT_FOUND, format!("no track {}", b.track_id));
    }
    if let Err(e) = store::save_site_credits(&conn, b.track_id, &rows) {
        return db_fail(e);
    }
    // The names' pages may gain a source: look again next time.
    let keys: Vec<String> = rows
        .iter()
        .map(|(n, _, _)| identity::local_key(n))
        .collect();
    let _ = store::recheck(&conn, &keys);
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
struct FindQuery {
    q: String,
}

/// `GET /musicbrainz?q=<name, MusicBrainz artist link or ID>`: artists for
/// the "same artist" picker. A link or ID gives that one artist.
async fn find_musicbrainz(State(a): State<Artists>, Query(q): Query<FindQuery>) -> Response {
    let text = q.q.trim();
    if text.is_empty() || text.chars().count() > 300 {
        return error(StatusCode::BAD_REQUEST, "type a name or paste a link");
    }
    let id = match mb::read_link("", text) {
        Some(mb::LinkKind::MusicBrainz(id)) => Some(id),
        _ if mb::is_mbid(text) => Some(text.to_ascii_lowercase()),
        _ if text.contains("://") => {
            return Json(json!({ "artists": [] })).into_response();
        }
        _ => None,
    };
    let found = match id {
        Some(id) => {
            let cached = store::mb_artist(&a.db.conn(), &id).ok().flatten();
            let artist = match cached {
                Some((m, _)) => Ok(Some(m)),
                None => a.mb.artist(&id).await.inspect(|m| {
                    if let Some(m) = m {
                        let _ = store::save_mb_artist(&a.db.conn(), m);
                    }
                }),
            };
            artist.map(|m| {
                m.into_iter()
                    .map(|m| mb::Found {
                        id: m.id,
                        name: m.name,
                        disambiguation: m.disambiguation,
                        kind: None,
                        country: None,
                    })
                    .collect::<Vec<_>>()
            })
        }
        None => a.mb.find(text).await,
    };
    match found {
        Ok(artists) => Json(json!({ "artists": artists })).into_response(),
        Err(e) => error(
            StatusCode::BAD_GATEWAY,
            format!("MusicBrainz couldn't be reached: {e}"),
        ),
    }
}
