//! "Recommended songs" under one of the user's playlists: songs that go with
//! what's in it and aren't in it yet. Matched the way mixes are, from the
//! radios of a few of its songs and from its most frequent artists. It takes
//! the playlist's songs from the request, so it needs no playlists module.
//!
//! - `POST /recommend` `{playlist: {id, created_at}, track_ids, refresh?}`:
//!   the playlist's list, which is gathered once and then stays the same, over
//!   restarts and changes to the playlist, until `refresh` asks for another.
//!   Up to 20 songs; one since added to the playlist, or turned down, gives
//!   its place to a spare and the rest stay where they are.
//!   Ask again (without `refresh`) while `refreshing`.
//! - `POST /recommend/dismiss` `{url, title, artist?, duration?, dismissed}`:
//!   "Not for me", or taking it back. Mixes leave the song out too.

use std::collections::{HashMap, HashSet};

use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use murmur_core::http::error;
use murmur_core::names::{compact, MatchKey};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::cache::Run;
use crate::mixes::{library, Pool};
use crate::routes::Song;
use crate::taste::lead;
use crate::{store, Discovery};

/// Songs offered at a time, at most: the UI shows 10, then the rest if asked.
const SIZE: usize = 20;
/// Gathered beyond those, to take the place of ones added or turned down.
const SPARE: usize = 20;
/// Links shown before that a refresh leaves out.
const SEEN: usize = 100;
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
    playlist: Playlist,
    track_ids: Vec<i64>,
    #[serde(default)]
    refresh: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Playlist {
    id: i64,
    created_at: String,
}

/// A playlist's kept list and what's needed to gather the next.
#[derive(Default)]
struct Kept {
    songs: Vec<Recommended>,
    round: i64,
    seen: Vec<String>,
}

/// The playlist's songs, as names to leave out.
fn names_of(songs: &[Song]) -> Vec<MatchKey> {
    songs
        .iter()
        .map(|s| MatchKey::new(&s.title, s.artist.as_deref(), None))
        .collect()
}

fn is_taken(taken: &[MatchKey], song: &Song) -> bool {
    let names = MatchKey::new(&song.title, song.artist.as_deref(), None);
    taken
        .iter()
        .any(|t| t.title == names.title && t.same_song(&names))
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
            if out.len() >= SIZE + SPARE {
                break;
            }
            let artist = compact(&lead(c.song.artist.as_deref().unwrap_or("")));
            if skip.contains(&c.song.url)
                || dismissed.contains(&artist)
                || is_unwanted(&unwanted, &c.song)
                || is_taken(taken, &c.song)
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

    fn playlist_songs(&self, track_ids: &[i64]) -> Vec<Song> {
        let conn = self.db.conn();
        track_ids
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
    }

    fn kept_list(&self, list: &str) -> anyhow::Result<Option<Kept>> {
        let Some((songs, round, seen)) = store::recommended(&self.db.conn(), list)? else {
            return Ok(None);
        };
        Ok(Some(Kept {
            songs: serde_json::from_str(&songs)?,
            round,
            seen: serde_json::from_str(&seen)?,
        }))
    }

    /// Gathers another list for a playlist. It replaces the kept one only once
    /// it's whole, so a look that fails leaves that as it was.
    async fn recommend(&self, list: String, track_ids: Vec<i64>) -> anyhow::Result<()> {
        let key = format!("rec:{list}");
        let before = self.kept_list(&list)?;
        let round = before.as_ref().map_or(0, |k| k.round + 1);
        let mut seen = before.map(|k| {
            let mut seen = k.seen;
            seen.extend(k.songs.into_iter().take(SIZE).map(|r| r.song.url));
            seen
        });
        let seen = seen.get_or_insert_default();
        seen.drain(..seen.len().saturating_sub(SEEN));
        let songs = self.playlist_songs(&track_ids);
        if songs.is_empty() {
            return Ok(());
        }
        let taken = names_of(&songs);
        let skip: HashSet<String> = seen.iter().cloned().collect();
        let at_round = round as usize;
        let mut run = Run::default();
        let mut pool = Pool::default();

        // Songs spread across the playlist, moving along each round.
        let picks = BY_SONG.min(songs.len());
        for i in 0..picks {
            let at = (at_round + i * songs.len() / picks) % songs.len();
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
            let name = &artists[(at_round * BY_ARTIST + i) % many].1;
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
        run.outcome()?;
        let found = self.kept::<Vec<Recommended>>(&key).map(|k| k.0);
        if let Some(found) = found.filter(|f| !f.is_empty()) {
            store::keep_recommended(
                &self.db.conn(),
                &list,
                &serde_json::to_string(&found)?,
                round,
                &serde_json::to_string(&seen)?,
            )?;
        }
        Ok(())
    }

    /// A kept or half-gathered list as it can be shown now.
    fn still_offered(&self, songs: Vec<Recommended>, track_ids: &[i64]) -> Vec<Recommended> {
        let taken = names_of(&self.playlist_songs(track_ids));
        let conn = self.db.conn();
        let unwanted = store::unwanted(&conn).unwrap_or_default();
        let mut songs = in_place(songs, |r| {
            !is_unwanted(&unwanted, &r.song) && !is_taken(&taken, &r.song)
        });
        // The library may have gained or lost them since.
        if let Ok(owned) = library(&conn) {
            for r in &mut songs {
                let exact = MatchKey::new(&r.song.title, r.song.artist.as_deref(), r.song.duration);
                r.song.track_id = owned
                    .iter()
                    .find(|o| o.song.url == r.song.url || o.key.same_song(&exact))
                    .and_then(|o| o.song.track_id);
            }
        }
        songs
    }
}

/// The first [`SIZE`] songs, each one that can't be offered swapped where it
/// stands for the next spare, so nothing else moves. Worked out afresh each
/// time: taking an "add" or "not for me" back puts the song where it was.
fn in_place<T>(mut songs: Vec<T>, offered: impl Fn(&T) -> bool) -> Vec<T> {
    let spares = songs.split_off(songs.len().min(SIZE));
    let mut spares = spares.into_iter().filter(|s| offered(s));
    songs
        .into_iter()
        .filter_map(|s| if offered(&s) { Some(s) } else { spares.next() })
        .collect()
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
            "expected {playlist, track_ids, refresh?}",
        );
    };
    let list = format!("{}:{}", ask.playlist.id, ask.playlist.created_at);
    let name = list.clone();
    let key = format!("rec:{list}");
    let kept = match d.kept_list(&list) {
        Ok(k) => k,
        Err(e) => {
            tracing::warn!("discovery couldn't read a playlist's recommendations: {e:#}");
            None
        }
    };
    let job = d.job(&key);
    if !job.running && (ask.refresh || (kept.is_none() && job.error.is_none())) {
        // What an earlier look half gathered isn't this one's.
        if let Err(e) = store::forget(&d.db.conn(), &key) {
            return crate::routes::db_fail(e);
        }
        let ids = ask.track_ids.clone();
        d.spawn(&key, move |d| async move { d.recommend(list, ids).await });
    }
    let job = d.job(&key);
    let partial = || d.kept::<Vec<Recommended>>(&key).map(|k| k.0);
    let songs = if job.running {
        partial()
    } else {
        // Read again: the look may have just finished.
        d.kept_list(&name)
            .ok()
            .flatten()
            .map(|k| k.songs)
            .or_else(partial)
    };
    let songs = d.still_offered(songs.unwrap_or_default(), &ask.track_ids);
    Json(json!({
        "songs": songs,
        "refreshing": job.running,
        "error": job.error,
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_that_goes_is_swapped_where_it_stands() {
        let all: Vec<usize> = (0..25).collect();
        let shown = in_place(all.clone(), |n| *n != 3 && *n != 7 && *n != 20);
        let mut want: Vec<usize> = (0..SIZE).collect();
        (want[3], want[7]) = (21, 22);
        assert_eq!(shown, want);
        // Out of spares, the list just gets shorter.
        assert_eq!(in_place(vec![1, 2, 3], |n| *n != 2), [1, 3]);
    }
}
