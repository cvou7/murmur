//! HTTP routes, mounted under `/api/search`.

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use murmur_core::http::error;
use serde::Deserialize;
use serde_json::json;

use crate::pages::Site;
use crate::{Search, SearchError, Source};

pub fn router(s: Search) -> Router {
    Router::new()
        .route("/", get(search))
        .route("/artists", get(artists))
        .route("/albums", get(albums))
        .route("/playlists", get(playlists))
        .route("/playlist", get(playlist))
        .route("/artist", get(artist))
        .route("/artist/releases", get(releases))
        .route("/artist/related", get(related))
        .route("/artist/tracks", get(tracks))
        .route("/release", get(release))
        .route("/release/counts", get(release_counts))
        .route("/song/comments", get(song_comments))
        .route("/song/album", get(song_album))
        .route("/link", get(link))
        .route("/match", axum::routing::post(answer_match))
        .route("/years", axum::routing::post(years))
        .route("/cover", get(cover))
        .with_state(s)
}

fn answer<T: serde::Serialize>(r: Result<T, SearchError>) -> Response {
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e @ (SearchError::Query(_) | SearchError::Id(_))) => {
            error(StatusCode::BAD_REQUEST, e.to_string())
        }
        Err(e @ SearchError::ToolMissing(_)) => {
            error(StatusCode::SERVICE_UNAVAILABLE, e.to_string())
        }
        Err(e @ SearchError::Failed(_)) => {
            tracing::warn!("{e}");
            error(StatusCode::BAD_GATEWAY, e.to_string())
        }
    }
}

#[derive(Deserialize)]
struct Params {
    q: String,
    source: Source,
    #[serde(default)]
    offset: usize,
}

/// `GET /api/search?q=...&source=songs|videos|soundcloud[&offset=N]`: one
/// page of results, starting at `offset` (more as you scroll).
async fn search(
    State(s): State<Search>,
    params: Result<Query<Params>, QueryRejection>,
) -> Response {
    let Ok(Query(p)) = params else {
        return error(
            StatusCode::BAD_REQUEST,
            "expected ?q=<what to search for>&source=songs, videos or soundcloud",
        );
    };
    answer(s.search(p.source, &p.q, p.offset).await)
}

#[derive(Deserialize)]
struct ArtistSearch {
    q: String,
    site: Site,
    #[serde(default)]
    offset: usize,
}

/// `GET /api/search/artists?q=...&site=youtube|soundcloud`
async fn artists(
    State(s): State<Search>,
    params: Result<Query<ArtistSearch>, QueryRejection>,
) -> Response {
    let Ok(Query(p)) = params else {
        return error(
            StatusCode::BAD_REQUEST,
            "expected ?q=<what to search for>&site=youtube or soundcloud",
        );
    };
    answer(s.search_artists(p.site, &p.q, p.offset).await)
}

/// `GET /api/search/albums?q=...&site=youtube|soundcloud`: albums, EPs and
/// singles (YouTube Music) or sets (SoundCloud).
async fn albums(
    State(s): State<Search>,
    params: Result<Query<ArtistSearch>, QueryRejection>,
) -> Response {
    let Ok(Query(p)) = params else {
        return error(
            StatusCode::BAD_REQUEST,
            "expected ?q=<what to search for>&site=youtube or soundcloud",
        );
    };
    answer(s.search_albums(p.site, &p.q, p.offset).await)
}

/// `GET /api/search/playlists?q=...&site=youtube|soundcloud[&offset=N]`:
/// community playlists.
async fn playlists(
    State(s): State<Search>,
    params: Result<Query<ArtistSearch>, QueryRejection>,
) -> Response {
    let Ok(Query(p)) = params else {
        return error(
            StatusCode::BAD_REQUEST,
            "expected ?q=<what to search for>&site=youtube or soundcloud",
        );
    };
    answer(s.search_playlists(p.site, &p.q, p.offset).await)
}

#[derive(Deserialize)]
struct PlaylistPage {
    site: Site,
    id: String,
    #[serde(default)]
    offset: usize,
}

/// `GET /api/search/playlist?site=...&id=...[&offset=N]`: a community
/// playlist's page, its songs from `offset` on.
async fn playlist(
    State(s): State<Search>,
    p: Result<Query<PlaylistPage>, QueryRejection>,
) -> Response {
    let Ok(Query(p)) = p else {
        return error(StatusCode::BAD_REQUEST, EXPECTED_ID);
    };
    answer(s.playlist(p.site, &p.id, p.offset).await)
}

#[derive(Deserialize)]
struct Named {
    site: Site,
    id: String,
}

const EXPECTED_ID: &str = "expected ?site=youtube or soundcloud&id=<the site's ID>";

/// `GET /api/search/artist?site=...&id=...`: header, popular songs, videos.
async fn artist(State(s): State<Search>, p: Result<Query<Named>, QueryRejection>) -> Response {
    let Ok(Query(p)) = p else {
        return error(StatusCode::BAD_REQUEST, EXPECTED_ID);
    };
    answer(s.artist(p.site, &p.id).await)
}

/// `GET /api/search/artist/releases?site=...&id=...`: every album, EP and single.
async fn releases(State(s): State<Search>, p: Result<Query<Named>, QueryRejection>) -> Response {
    let Ok(Query(p)) = p else {
        return error(StatusCode::BAD_REQUEST, EXPECTED_ID);
    };
    answer(s.discography(p.site, &p.id).await)
}

/// `GET /api/search/artist/related?site=...&id=...`
async fn related(State(s): State<Search>, p: Result<Query<Named>, QueryRejection>) -> Response {
    let Ok(Query(p)) = p else {
        return error(StatusCode::BAD_REQUEST, EXPECTED_ID);
    };
    answer(
        s.related(p.site, &p.id)
            .await
            .map(|r| json!({ "artists": r })),
    )
}

/// `GET /api/search/artist/tracks?site=...&id=...`: all uploads (SoundCloud).
async fn tracks(State(s): State<Search>, p: Result<Query<Named>, QueryRejection>) -> Response {
    let Ok(Query(p)) = p else {
        return error(StatusCode::BAD_REQUEST, EXPECTED_ID);
    };
    answer(
        s.artist_tracks(p.site, &p.id)
            .await
            .map(|t| json!({ "tracks": t })),
    )
}

#[derive(Deserialize)]
struct CoverQuery {
    url: String,
}

/// `GET /api/search/cover?url=...`: a SoundCloud song's art, as a redirect
/// to the picture (so an <img> can point here), or `404` when it has none.
async fn cover(State(s): State<Search>, q: Result<Query<CoverQuery>, QueryRejection>) -> Response {
    let Ok(Query(q)) = q else {
        return error(
            StatusCode::BAD_REQUEST,
            "expected ?url=<a SoundCloud song link>",
        );
    };
    let clean = match murmur_core::source_url::clean(&q.url) {
        Ok(c) if c.site == murmur_core::source_url::Site::Soundcloud => c,
        _ => {
            return error(
                StatusCode::BAD_REQUEST,
                "only SoundCloud song links have art here",
            )
        }
    };
    match s.sc_cover(&clean).await {
        Ok(Some(art)) => (
            StatusCode::FOUND,
            [
                (axum::http::header::LOCATION, art),
                (
                    axum::http::header::CACHE_CONTROL,
                    "max-age=86400".to_string(),
                ),
            ],
        )
            .into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "this song has no art"),
        Err(e) => answer::<()>(Err(e)),
    }
}

#[derive(Deserialize)]
struct ReleaseQuery {
    site: Site,
    id: String,
    /// Answer before music videos are swapped for their songs; the answer
    /// says `videos_pending` when there are some to ask for again.
    #[serde(default)]
    quick: bool,
}

/// `GET /api/search/release?site=...&id=...[&quick=true]`
async fn release(
    State(s): State<Search>,
    p: Result<Query<ReleaseQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(p)) = p else {
        return error(StatusCode::BAD_REQUEST, EXPECTED_ID);
    };
    answer(if p.quick {
        s.release_quick(p.site, &p.id).await
    } else {
        s.release(p.site, &p.id).await
    })
}

/// `GET /api/search/release/counts`: `{"<track id>": songs on its release}`,
/// for releases opened before. Asks no site.
async fn release_counts(State(s): State<Search>) -> Response {
    answer(s.release_counts())
}

#[derive(Deserialize)]
struct CommentsQuery {
    id: String,
    offset: Option<String>,
}

/// `GET /api/search/song/comments?id=<name>/<song>[&offset=...]`: the
/// comments on a SoundCloud song's page, a page at a time.
async fn song_comments(
    State(s): State<Search>,
    p: Result<Query<CommentsQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(p)) = p else {
        return error(StatusCode::BAD_REQUEST, "expected ?id=<name>/<song>");
    };
    answer(s.sc_comments(&p.id, p.offset.as_deref()).await)
}

/// `GET /api/search/song/album?id=<name>/<song>`: the one album SoundCloud
/// lists the song on, as `{"release": {site, id}}`, or `{"release": null}`.
async fn song_album(
    State(s): State<Search>,
    p: Result<Query<CommentsQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(p)) = p else {
        return error(StatusCode::BAD_REQUEST, "expected ?id=<name>/<song>");
    };
    answer(s.sc_song_album(&p.id).await.map(|r| match r {
        Some((release, title)) => json!({ "release": release, "title": title }),
        None => json!({ "release": null, "title": null }),
    }))
}

#[derive(Deserialize)]
struct Link {
    url: String,
}

/// `GET /api/search/link?url=...`: the artist or album page a pasted link
/// opens, or `{"page": null}`.
async fn link(State(s): State<Search>, p: Result<Query<Link>, QueryRejection>) -> Response {
    let Ok(Query(p)) = p else {
        return error(StatusCode::BAD_REQUEST, "expected ?url=<a link>");
    };
    if p.url.len() > 2048 {
        return error(StatusCode::BAD_REQUEST, "that link is too long");
    }
    Json(json!({ "page": s.page_for_link(&p.url) })).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MatchAnswer {
    url: String,
    source_id: Option<String>,
    track_id: i64,
    same: bool,
}

#[derive(Deserialize)]
struct YearsBody {
    ids: Vec<String>,
}

/// `POST /api/search/years {"ids": [YouTube Music release IDs]}`: each
/// release's year (null when its page doesn't say), for song rows.
async fn years(
    State(s): State<Search>,
    body: Result<Json<YearsBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return error(StatusCode::BAD_REQUEST, "expected {\"ids\": [release IDs]}");
    };
    if b.ids.len() > Search::MAX_YEARS {
        return error(
            StatusCode::BAD_REQUEST,
            format!("at most {} releases at a time", Search::MAX_YEARS),
        );
    }
    Json(json!({ "years": s.release_years(&b.ids).await })).into_response()
}

/// `POST /api/search/match`: the user's answer to a possible match.
async fn answer_match(
    State(s): State<Search>,
    body: Result<Json<MatchAnswer>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            "expected {\"url\", \"source_id\", \"track_id\", \"same\": true or false}",
        );
    };
    match s.answer_match(&b.url, b.source_id.as_deref(), b.track_id, b.same) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error(StatusCode::BAD_REQUEST, e.to_string()),
    }
}
