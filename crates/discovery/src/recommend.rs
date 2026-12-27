//! "Recommended songs" under one of the user's playlists: songs that go with
//! what's in it and aren't in it yet. Matched the way mixes are, from the
//! radios of a few of its songs and from its most frequent artists. It takes
//! the playlist's songs from the request, so it needs no playlists module.
//!
//! - `POST /recommend` `{track_ids, round?, skip?}`: what's there so far;
//!   ask again while `refreshing`. `round` picks other songs to go by, and
//!   `skip` leaves out links already shown.
//! - `POST /recommend/dismiss` `{url, title, artist?, duration?, dismissed}`:
//!   "Not for me", or taking it back. Mixes leave the song out too.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use murmur_core::http::error;
use murmur_core::names::{compact, MatchKey};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::cache::{Run, DAY};
use crate::mixes::{library, Pool};
use crate::routes::Song;
use crate::taste::lead;
use crate::{store, Discovery};

/// Songs offered at a time.
const SIZE: usize = 10;
/// The playlist's songs whose radio is asked for, and its artists looked at.
const BY_SONG: usize = 3;
const BY_ARTIST: usize = 2;
const PER_ARTIST: usize = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Recommended {
    #[serde(flatten)]
    song: Song,
    reason: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Ask {
    track_ids: Vec<i64>,
    #[serde(default)]
    round: usize,
    #[serde(default)]
    skip: Vec<String>,
}

fn key_of(ask: &Ask) -> String {
    let mut h = DefaultHasher::new();
    let mut ids = ask.track_ids.clone();
    ids.sort_unstable();
    (ids, ask.round, &ask.skip).hash(&mut h);
    format!("rec:{:016x}", h.finish())
}

impl Discovery {
    /// Keeps the best of what's been gathered so far.
    fn keep_recommended(
        &self,
        key: &str,
        pool: &Pool,
        taken: &[MatchKey],
        skip: &HashSet<String>,
    ) -> anyhow::Result<()> {
        let (owned, dismissed, unwanted) = {
            let conn = self.db.conn();
            (
                library(&conn)?,
                store::dismissed(&conn)?,
                store::unwanted(&conn)?,
            )
        };
        let mut best: Vec<_> = pool.list.iter().collect();
        best.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.song.url.cmp(&b.song.url))
        });
        let mut per_artist: HashMap<String, usize> = HashMap::new();
        let mut out = Vec::new();
        for c in best {
            if out.len() >= SIZE {
                break;
            }
            let names = MatchKey::new(&c.song.title, c.song.artist.as_deref(), None);
            let artist = compact(&lead(c.song.artist.as_deref().unwrap_or("")));
            if skip.contains(&c.song.url)
                || dismissed.contains(&artist)
                || is_unwanted(&unwanted, &c.song)
                || taken
                    .iter()
                    .any(|t| t.title == names.title && t.same_song(&names))
            {
                continue;
            }
            let have = per_artist.entry(artist).or_default();
            if *have >= PER_ARTIST {
                continue;
            }
            *have += 1;
            let mut song = c.song.clone();
            // In the library already: it's that song.
            let exact = MatchKey::new(&song.title, song.artist.as_deref(), song.duration);
            if let Some(o) = owned
                .iter()
                .find(|o| o.song.url == song.url || o.key.same_song(&exact))
            {
                song.track_id = o.song.track_id;
            }
            out.push(Recommended {
                song,
                reason: c.reason.clone(),
            });
        }
        self.keep(key, &out);
        Ok(())
    }

    async fn recommend(&self, key: String, ask: Ask) -> anyhow::Result<()> {
        let songs: Vec<Song> = {
            let conn = self.db.conn();
            ask.track_ids
                .iter()
                .filter_map(|id| murmur_core::tracks::get(&conn, *id).ok().flatten())
                .map(|t| Song {
                    url: t.source_url.unwrap_or_default(),
                    title: t.title,
                    artist: t.artist,
                    duration: t.duration,
                    ..Default::default()
                })
                .collect()
        };
        if songs.is_empty() {
            return Ok(());
        }
        let taken: Vec<MatchKey> = songs
            .iter()
            .map(|s| MatchKey::new(&s.title, s.artist.as_deref(), None))
            .collect();
        let skip: HashSet<String> = ask.skip.iter().cloned().collect();
        let mut run = Run::default();
        let mut pool = Pool::default();

        // Songs spread across the playlist, moving along each round.
        let picks = BY_SONG.min(songs.len());
        for i in 0..picks {
            let at = (ask.round + i * songs.len() / picks) % songs.len();
            let seed = &songs[at];
            let found = self.radio(&mut run, seed).await;
            pool.add(found, 1.0, &format!("Goes with “{}”", seed.title));
            self.keep_recommended(&key, &pool, &taken, &skip)?;
        }

        // Its most frequent artists.
        let mut counts: HashMap<String, (usize, String)> = HashMap::new();
        for s in &songs {
            let name = lead(s.artist.as_deref().unwrap_or(""));
            if !compact(&name).is_empty() {
                counts.entry(compact(&name)).or_insert((0, name)).0 += 1;
            }
        }
        let mut artists: Vec<(usize, String)> = counts.into_values().collect();
        artists.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let many = artists.len();
        for i in 0..BY_ARTIST.min(many) {
            let name = &artists[(ask.round * BY_ARTIST + i) % many].1;
            let Some(page) = self.page_of(&mut run, name, "youtube", None).await else {
                continue;
            };
            let top = self.top_songs(&mut run, &page.site, &page.id).await;
            pool.add(
                top.into_iter().take(6).collect(),
                0.6,
                &format!("More by {name}"),
            );
            for near in self.related_to(&mut run, &page).await.into_iter().take(2) {
                let theirs = self.top_songs(&mut run, &near.site, &near.id).await;
                pool.add(
                    theirs.into_iter().take(2).collect(),
                    0.7,
                    &format!("{} is close to {name}", near.name),
                );
            }
            self.keep_recommended(&key, &pool, &taken, &skip)?;
        }
        if pool.list.is_empty() && (run.gave_up() || run.missed > 0) {
            anyhow::bail!("Couldn't reach the sites.");
        }
        run.outcome()
    }
}

/// Whether the user said a song isn't for them, under this link or another.
pub(crate) fn is_unwanted(unwanted: &[(String, MatchKey)], song: &Song) -> bool {
    let names = MatchKey::new(&song.title, song.artist.as_deref(), song.duration);
    unwanted
        .iter()
        .any(|(url, k)| *url == song.url || (k.title == names.title && k.same_song(&names)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NotForMe {
    url: String,
    title: String,
    artist: Option<String>,
    duration: Option<f64>,
    dismissed: bool,
}

pub(crate) async fn dismiss(
    State(d): State<Discovery>,
    body: Result<Json<NotForMe>, JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return error(StatusCode::BAD_REQUEST, "expected {url, title, dismissed}");
    };
    if b.url.is_empty() || b.title.trim().is_empty() {
        return error(StatusCode::BAD_REQUEST, "no song");
    }
    match store::not_for_me(
        &d.db.conn(),
        &b.url,
        &b.title,
        b.artist.as_deref(),
        b.duration,
        b.dismissed,
    ) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => crate::routes::db_fail(e),
    }
}

pub(crate) async fn recommend(
    State(d): State<Discovery>,
    body: Result<Json<Ask>, JsonRejection>,
) -> Response {
    let Ok(Json(ask)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            "expected {track_ids, round?, skip?}",
        );
    };
    let key = key_of(&ask);
    let job = d.job(&key);
    let kept = d.kept::<Vec<Recommended>>(&key);
    let stale = kept.as_ref().is_none_or(|k| store::now() - k.1 > DAY);
    if stale && !job.running && job.error.is_none() {
        let k = key.clone();
        d.spawn(&key, move |d| async move { d.recommend(k, ask).await });
    }
    let job = d.job(&key);
    let mut songs = d
        .kept::<Vec<Recommended>>(&key)
        .map(|k| k.0)
        .unwrap_or_default();
    // Turned down since this was gathered.
    let unwanted = store::unwanted(&d.db.conn()).unwrap_or_default();
    songs.retain(|r| !is_unwanted(&unwanted, &r.song));
    Json(json!({
        "songs": songs,
        "refreshing": job.running,
        "error": job.error,
    }))
    .into_response()
}
