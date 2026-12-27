//! New releases by artists the user already has. There's nobody to follow:
//! the list is the artists they have and play most.
//!
//! Only what a site dates counts as new. SoundCloud dates everything.
//! YouTube Music shows an album's year, so for this year's releases the day
//! is read from the release itself, once; where it can't be, the release is
//! listed last under its year, never given a day.
//!
//! - `GET /releases`, `POST /releases/refresh`
//! - `POST /releases/hide` `{key, hidden}`

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream::{self, StreamExt};
use murmur_core::catalog::{CatalogArtist, CatalogRelease};
use murmur_core::http::error;
use murmur_core::names::{compact, title_key};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::cache::{Run, DAY};
use crate::routes::{db_fail, Page};
use crate::taste::{self, lead, Liked};
use crate::{store, Discovery};

/// The user's artists looked at.
const ARTISTS: usize = 30;
/// How far back counts as new.
const WINDOW_DAYS: i64 = 120;
/// Releases listed per artist at most, so one prolific account isn't the feed.
const PER_ARTIST: usize = 4;
/// Albums per artist whose day is looked up.
const DATED_PER_ARTIST: usize = 3;
/// How long a release is marked as just found.
const JUST_FOUND: i64 = 7 * DAY;
const RESULT: &str = "result:releases";
/// When the feed was last looked for all the way through.
const COMPLETE: &str = "releases:complete";
/// Artists asked about at the same time.
const AT_ONCE: usize = 4;
const HOUR: i64 = 3600;
/// When the feed was first made: what was there then isn't "just found".
const FIRST: &str = "releases:first";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// What "hide" names it by.
    pub key: String,
    #[serde(flatten)]
    pub release: CatalogRelease,
    pub artist: String,
    pub artist_page: Page,
    /// Why it's here.
    pub reason: String,
    /// Already in the library.
    #[serde(default)]
    pub have: bool,
    /// Turned up since an earlier look.
    #[serde(default)]
    pub just_found: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Feed {
    pub items: Vec<Item>,
    /// How many of the user's artists were looked at.
    pub artists: usize,
}

struct Window {
    /// The oldest day that counts, `YYYY-MM-DD`.
    since: String,
    today: String,
    year: u16,
}

fn window(conn: &Connection) -> rusqlite::Result<Window> {
    conn.query_row(
        "SELECT date('now', ?1), date('now'), CAST(strftime('%Y', 'now') AS INTEGER)",
        [format!("-{WINDOW_DAYS} days")],
        |r| {
            Ok(Window {
                since: r.get(0)?,
                today: r.get(1)?,
                year: r.get(2)?,
            })
        },
    )
}

fn key_of(r: &CatalogRelease) -> String {
    match &r.url {
        Some(url) => url.clone(),
        None => format!("{}:{}", r.site, r.id),
    }
}

fn items(a: &Liked, page: &CatalogArtist, releases: Vec<CatalogRelease>) -> Vec<Item> {
    releases
        .into_iter()
        .map(|r| Item {
            key: key_of(&r),
            release: r,
            artist: a.name.clone(),
            artist_page: Page {
                site: page.site.clone(),
                id: page.id.clone(),
            },
            reason: reason(a),
            have: false,
            just_found: false,
        })
        .collect()
}

fn reason(a: &Liked) -> String {
    let songs = match a.songs {
        0 => None,
        1 => Some("You have a song by them".to_string()),
        n => Some(format!("You have {n} songs by them")),
    };
    match (songs, a.plays) {
        (Some(s), p) if p >= 5 => format!("{s} and played them {p} times"),
        (Some(s), _) => s,
        (None, p) => format!("You've played them {p} times"),
    }
}

impl Discovery {
    async fn date_of(&self, run: &mut Run, r: &CatalogRelease) -> Option<String> {
        let catalog = self.catalog().ok()?;
        let key = format!("date:{}:{}", r.site, r.id);
        // A day doesn't change; not finding one is tried again in a week.
        if let Some((day, at)) = self.kept::<Option<String>>(&key) {
            if day.is_some() || store::now() - at < 7 * DAY {
                return day;
            }
        }
        self.cached(run, &key, 0, || catalog.release_date(&r.site, &r.id))
            .await
            .flatten()
    }

    /// Everything the artist's page lists.
    async fn listed(&self, run: &mut Run, page: &CatalogArtist) -> Vec<CatalogRelease> {
        let Ok(catalog) = self.catalog() else {
            return Vec::new();
        };
        let key = format!("releases:{}:{}", page.site, page.id);
        let had = match self.kept::<Vec<CatalogRelease>>(&key) {
            // Now and then a site answers with an empty list for an artist
            // who has plenty, so "nothing" isn't believed for a whole day.
            Some((list, at)) => {
                let trust = if list.is_empty() { HOUR } else { DAY };
                if store::now() - at < trust {
                    return list;
                }
                !list.is_empty()
            }
            None => false,
        };
        self.cached(run, &key, 0, || async {
            let list = catalog.releases(&page.site, &page.id).await?;
            if list.is_empty() && had {
                anyhow::bail!("the site listed no releases this time");
            }
            Ok(list)
        })
        .await
        .unwrap_or_default()
    }

    /// The releases from the window. Missing days are looked up only with a
    /// `run`; without one, what's already known is used.
    async fn recent(
        &self,
        mut run: Option<&mut Run>,
        all: &[CatalogRelease],
        window: &Window,
    ) -> Vec<CatalogRelease> {
        // The songs of a new SoundCloud album are uploaded with it: the
        // album stands for them.
        let album_days: HashSet<&String> = all
            .iter()
            .filter(|r| r.url.is_none())
            .filter_map(|r| r.date.as_ref())
            .collect();
        let oldest_year: u16 = window.since[..4].parse().unwrap_or(window.year);
        let mut looked = 0;
        let mut out = Vec::new();
        for r in all {
            let mut r = r.clone();
            if out.len() >= PER_ARTIST {
                break;
            }
            if r.url.is_some() && r.date.as_ref().is_some_and(|d| album_days.contains(d)) {
                continue;
            }
            if r.date.is_none() {
                if r.id.is_empty() || r.year.is_none_or(|y| y < oldest_year) {
                    continue;
                }
                match run.as_deref_mut() {
                    Some(run) if looked < DATED_PER_ARTIST => {
                        looked += 1;
                        r.date = self.date_of(run, &r).await;
                    }
                    _ => {
                        r.date = self
                            .kept::<Option<String>>(&format!("date:{}:{}", r.site, r.id))
                            .and_then(|k| k.0);
                    }
                }
            }
            match &r.date {
                Some(d) if *d >= window.since && *d <= window.today => out.push(r),
                Some(_) => {}
                // No day: only this year's can be called new at all.
                None if r.year == Some(window.year) => out.push(r),
                None => {}
            }
        }
        out
    }

    /// Looks for new releases, saving what it has after every artist so the
    /// page fills as it goes.
    pub(crate) async fn find_releases(&self) -> anyhow::Result<()> {
        let (taste, window) = {
            let conn = self.db.conn();
            (taste::read(&conn)?, window(&conn)?)
        };
        let mine: Vec<Liked> = taste.artists.into_iter().take(ARTISTS).collect();
        let before = self.kept::<Feed>(RESULT).map(|k| k.0).unwrap_or_default();
        // Per artist: what was found, or `None` to leave what was there.
        let mut found: Vec<Option<Vec<Item>>> = vec![None; mine.len()];
        let mut listed = Vec::new();
        let unreachable = Arc::new(AtomicBool::new(false));
        let mut failed_in_row = 0;

        // Every list first: days are looked up after, being slower, and a
        // site refusing those (a different page) mustn't keep artists out.
        let asks = mine.clone().into_iter().enumerate().map(|(i, a)| {
            let d = self.clone();
            let unreachable = unreachable.clone();
            async move {
                let mut run = if unreachable.load(Ordering::Relaxed) {
                    Run::given_up()
                } else {
                    Run::default()
                };
                let page = d.page_of(&mut run, &a.name, a.site, a.url.as_deref()).await;
                let all = match &page {
                    Some(page) => d.listed(&mut run, page).await,
                    None => Vec::new(),
                };
                (i, a, page, all, run.failed())
            }
        });
        let mut answers = stream::iter(asks).buffer_unordered(AT_ONCE);
        while let Some((i, a, page, all, failed)) = answers.next().await {
            failed_in_row = if failed { failed_in_row + 1 } else { 0 };
            if failed_in_row >= AT_ONCE {
                unreachable.store(true, Ordering::Relaxed);
            }
            if failed && all.is_empty() {
                continue;
            }
            let Some(page) = page else {
                found[i] = Some(Vec::new());
                continue;
            };
            let recent = self.recent(None, &all, &window).await;
            found[i] = Some(items(&a, &page, recent));
            self.publish(&mine, &found, &before)?;
            listed.push((i, a, page, all));
        }

        let gave_up = unreachable.load(Ordering::Relaxed);
        let mut dating = if gave_up {
            Run::given_up()
        } else {
            Run::default()
        };
        listed.sort_by_key(|l| l.0);
        for (i, a, page, all) in listed {
            let recent = self.recent(Some(&mut dating), &all, &window).await;
            let now = Some(items(&a, &page, recent));
            if found[i] != now {
                found[i] = now;
                self.publish(&mine, &found, &before)?;
            }
        }
        self.publish(&mine, &found, &before)?;
        if self.kept::<i64>(FIRST).is_none() && found.iter().flatten().any(|f| !f.is_empty()) {
            self.keep(FIRST, &store::now());
        }
        if gave_up {
            anyhow::bail!("Couldn't reach the sites.");
        }
        self.keep(COMPLETE, &store::now());
        Ok(())
    }

    /// Saves the feed as it stands: new answers, and the old items of the
    /// artists not answered for yet.
    fn publish(
        &self,
        mine: &[Liked],
        found: &[Option<Vec<Item>>],
        before: &Feed,
    ) -> rusqlite::Result<()> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut looked = 0;
        for (a, f) in mine.iter().zip(found) {
            let theirs: Vec<Item> = match f {
                Some(f) => f.clone(),
                None => before
                    .items
                    .iter()
                    .filter(|i| i.artist == a.name)
                    .cloned()
                    .collect(),
            };
            looked += usize::from(f.is_some());
            out.extend(theirs.into_iter().filter(|i| seen.insert(i.key.clone())));
        }
        // Newest first; the ones without a day last.
        out.sort_by(|a, b| {
            b.release
                .date
                .cmp(&a.release.date)
                .then_with(|| a.artist.cmp(&b.artist))
                .then_with(|| a.release.title.cmp(&b.release.title))
        });
        {
            let conn = self.db.conn();
            for i in &out {
                conn.execute(
                    "INSERT OR IGNORE INTO discovery_releases (key, first_seen) VALUES (?1, ?2)",
                    params![i.key, store::now()],
                )?;
            }
        }
        self.keep(
            RESULT,
            &Feed {
                items: out,
                artists: looked.max(before.artists.min(mine.len())),
            },
        );
        Ok(())
    }

    fn feed(&self) -> anyhow::Result<(Feed, Option<i64>)> {
        let kept = self.kept::<Feed>(RESULT);
        let at = kept.as_ref().map(|k| k.1);
        let mut feed = kept.map(|k| k.0).unwrap_or_default();
        let first = self.kept::<i64>(FIRST).map(|k| k.0);
        let conn = self.db.conn();
        let seen: HashMap<String, (i64, bool)> = conn
            .prepare("SELECT key, first_seen, hidden FROM discovery_releases")?
            .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
            .collect::<rusqlite::Result<_>>()?;
        feed.items
            .retain(|i| !seen.get(&i.key).is_some_and(|s| s.1));
        let (links, albums) = library(&conn)?;
        for i in &mut feed.items {
            i.have = match &i.release.url {
                Some(url) => links.contains(url),
                None => albums.contains(&(compact(&i.artist), title_key(&i.release.title))),
            };
            i.just_found = seen.get(&i.key).is_some_and(|(found, _)| {
                first.is_some_and(|f| *found > f + 60) && store::now() - found < JUST_FOUND
            });
        }
        Ok((feed, at))
    }
}

type Albums = HashSet<(String, String)>;

/// The library's song links, and its albums by artist and title.
fn library(conn: &Connection) -> rusqlite::Result<(HashSet<String>, Albums)> {
    let mut links = HashSet::new();
    let mut albums = HashSet::new();
    let mut st = conn.prepare("SELECT source_url, artist, album FROM tracks WHERE hidden = 0")?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, Option<String>>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })?;
    for row in rows {
        let (url, artist, album) = row?;
        links.extend(url);
        if let (Some(artist), Some(album)) = (artist, album) {
            albums.insert((compact(&lead(&artist)), title_key(&album)));
        }
    }
    Ok((links, albums))
}

pub(crate) fn routes() -> Router<Discovery> {
    Router::new()
        .route("/releases", get(releases))
        .route("/releases/refresh", post(refresh))
        .route("/releases/hide", post(hide))
}

/// Releases are looked for again after this long.
const STALE: i64 = DAY / 2;

fn start(d: &Discovery) {
    d.spawn("releases", |d| async move { d.find_releases().await });
}

/// Looks again if the feed is old, unless the last try failed.
pub(crate) fn refresh_if_stale(d: &Discovery) {
    let job = d.job("releases");
    let at = d.kept::<i64>(COMPLETE).map(|k| k.0);
    if at.is_none_or(|at| store::now() - at > STALE) && !job.running && job.error.is_none() {
        start(d);
    }
}

async fn releases(State(d): State<Discovery>) -> Response {
    refresh_if_stale(&d);
    match d.feed() {
        Ok((feed, at)) => {
            let job = d.job("releases");
            Json(json!({
                "items": feed.items,
                "artists": feed.artists,
                "made_at": at,
                "refreshing": job.running,
                "error": job.error,
            }))
            .into_response()
        }
        Err(e) => db_fail(e),
    }
}

async fn refresh(State(d): State<Discovery>) -> Response {
    start(&d);
    StatusCode::ACCEPTED.into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hide {
    key: String,
    hidden: bool,
}

async fn hide(State(d): State<Discovery>, body: Result<Json<Hide>, JsonRejection>) -> Response {
    let Ok(Json(b)) = body else {
        return error(StatusCode::BAD_REQUEST, "expected {key, hidden}");
    };
    let done = d.db.conn().execute(
        "UPDATE discovery_releases SET hidden = ?2 WHERE key = ?1",
        params![b.key, b.hidden],
    );
    match done {
        Ok(0) => error(StatusCode::NOT_FOUND, "no such release"),
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => db_fail(e),
    }
}
