//! HTTP routes, mounted under `/api/discovery`.
//!
//! - `GET /artists`: artists the user might like, as kept; refreshed in the
//!   background when a day old (`refreshing` says so).
//! - `POST /artists/refresh`: look again now.
//! - `POST /artists/dismiss` `{name, dismissed}`: "Not interested".
//! - `GET /artists/songs?site=...&id=...`: an artist's most played songs.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use murmur_core::http::error;
use murmur_core::names::{compact, split_dash, strip_video_words};
use murmur_core::related::{PageRef, RelatedSong};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::cache::{Run, DAY};
use crate::{store, Discovery};

pub fn router(d: Discovery) -> Router {
    Router::new()
        .route("/artists", get(artists))
        .route("/artists/refresh", post(refresh_artists))
        .route("/artists/dismiss", post(dismiss))
        .route("/artists/songs", get(artist_songs))
        .merge(crate::mixes::routes())
        .merge(crate::feed::routes())
        .with_state(d)
}

pub(crate) fn db_fail(e: impl std::fmt::Display) -> Response {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("database error: {e}"),
    )
}

fn start_artists(d: &Discovery) {
    d.spawn("artists", |d| async move { d.find_artists().await });
}

/// Kept results older than this are refreshed when the page is opened.
const STALE: i64 = DAY;

fn stale(at: Option<i64>) -> bool {
    at.is_none_or(|at| store::now() - at > STALE)
}

async fn artists(State(d): State<Discovery>) -> Response {
    let job = d.job("artists");
    let at = match d.suggestions() {
        Ok((_, at)) => at,
        Err(e) => return db_fail(e),
    };
    // After a failure, wait to be asked: "Refresh" tries again.
    if stale(at) && !job.running && job.error.is_none() {
        start_artists(&d);
    }
    match d.suggestions() {
        Ok((s, at)) => {
            let job = d.job("artists");
            Json(json!({
                "items": s.items,
                "based_on": s.based_on,
                "made_at": at,
                "refreshing": job.running,
                "error": job.error,
            }))
            .into_response()
        }
        Err(e) => db_fail(e),
    }
}

async fn refresh_artists(State(d): State<Discovery>) -> Response {
    start_artists(&d);
    StatusCode::ACCEPTED.into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dismiss {
    name: String,
    dismissed: bool,
}

async fn dismiss(
    State(d): State<Discovery>,
    body: Result<Json<Dismiss>, JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return error(StatusCode::BAD_REQUEST, "expected {name, dismissed}");
    };
    let key = compact(&b.name);
    if key.is_empty() {
        return error(StatusCode::BAD_REQUEST, "no name");
    }
    match store::dismiss(&d.db.conn(), &key, b.dismissed) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => db_fail(e),
    }
}

/// A song to play, as the player takes it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Song {
    pub url: String,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    pub cover_url: Option<String>,
    pub artist_page: Option<Page>,
    pub release_page: Option<Page>,
    /// Its library entry, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Page {
    pub site: String,
    pub id: String,
}

impl From<PageRef> for Page {
    fn from(p: PageRef) -> Page {
        Page {
            site: p.site,
            id: p.id,
        }
    }
}

/// A radio can answer with videos: "Artist - Song (Official Video)" put up by
/// a channel. Shows the artist and the song where the names bear that out.
fn named(title: &str, artist: Option<String>) -> (String, Option<String>) {
    let clean = strip_video_words(title);
    let title = if clean.is_empty() {
        title.to_string()
    } else {
        clean
    };
    let Some(channel) = artist else {
        return (title, None);
    };
    let mut own = compact(&channel);
    for tail in ["vevo", "official"] {
        if let Some(rest) = own.strip_suffix(tail).filter(|r| !r.is_empty()) {
            own = rest.to_string();
        }
    }
    let theirs = |part: &str| compact(part).starts_with(&own);
    match split_dash(&title) {
        Some((left, right)) if !own.is_empty() && theirs(&left) => (right, Some(left)),
        Some((left, right)) if compact(&right) == own => (left, Some(right)),
        _ => (title, Some(channel)),
    }
}

impl From<RelatedSong> for Song {
    fn from(s: RelatedSong) -> Song {
        let (title, artist) = named(&s.title, s.artist);
        Song {
            url: s.url,
            title,
            artist,
            duration: s.duration,
            cover_url: s.cover_url,
            artist_page: s.artist_page.map(Page::from),
            release_page: s.release_page.map(Page::from),
            track_id: None,
        }
    }
}

impl Discovery {
    pub(crate) async fn top_songs(&self, run: &mut Run, site: &str, id: &str) -> Vec<Song> {
        let Ok(catalog) = self.catalog() else {
            return Vec::new();
        };
        let key = format!("songs:{site}:{id}");
        self.cached(run, &key, 7 * DAY, || async {
            Ok(catalog
                .top_songs(site, id)
                .await?
                .into_iter()
                .map(Song::from)
                .collect::<Vec<_>>())
        })
        .await
        .unwrap_or_default()
    }
}

#[derive(Deserialize)]
struct Named {
    site: String,
    id: String,
}

async fn artist_songs(
    State(d): State<Discovery>,
    q: Result<Query<Named>, QueryRejection>,
) -> Response {
    let Ok(Query(q)) = q else {
        return error(StatusCode::BAD_REQUEST, "expected ?site=&id=");
    };
    // Search checks the site and the ID before anything is asked.
    let mut run = Run::default();
    let songs = d.top_songs(&mut run, &q.site, &q.id).await;
    if songs.is_empty() && run.missed > 0 {
        return error(
            StatusCode::BAD_GATEWAY,
            "Couldn't get their songs. Try again.",
        );
    }
    Json(json!({ "songs": songs })).into_response()
}

#[cfg(test)]
mod tests {
    use super::named;

    #[test]
    fn a_video_is_shown_as_its_song() {
        let show = |t: &str, a: &str| named(t, Some(a.into()));
        let is = |t: &str, a: &str| (t.to_string(), Some(a.to_string()));
        assert_eq!(
            show(
                "DaBaby - Red Light Green Light [Official Music Video]",
                "DaBabyVEVO"
            ),
            is("Red Light Green Light", "DaBaby")
        );
        assert_eq!(
            show(
                "Crawling [Official HD Music Video] - Linkin Park",
                "Linkin Park"
            ),
            is("Crawling", "Linkin Park")
        );
        // Another channel's upload is left as it says.
        assert_eq!(
            show("Korn - Blind (Lyrics)", "Rock Universe"),
            is("Korn - Blind", "Rock Universe")
        );
        assert_eq!(
            show("Song - Remix", "Someone"),
            is("Song - Remix", "Someone")
        );
    }
}
