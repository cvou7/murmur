//! Songs that go with a song, album or artist, for the "radio" and "instant
//! mix" of phone apps.
//!
//! Only songs of the library, since those are what a phone can play: the ones
//! the song's site puts beside it first, then those that share an artist or a
//! genre. With nothing in common there's no answer rather than a guess.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use murmur_core::related::{RelatedSong, Seed};

use crate::catalog::{artist_id, Catalog, Song};
use crate::{Marks, Subsonic};

/// How long the site may take. Without it there's still the library's own
/// likeness, and an app shouldn't wait longer.
const SITE_TIME: Duration = Duration::from_secs(6);

/// Songs like the ones at `from`, best first, at most `count`. `chance` gives
/// a number from 0 to 1, so it isn't the same mix every time.
fn pick<'a>(
    c: &'a Catalog,
    m: &Marks,
    from: &[usize],
    beside: &[i64],
    count: usize,
    mut chance: impl FnMut() -> f64,
) -> Vec<&'a Song> {
    let seeds: HashSet<usize> = from.iter().copied().collect();
    let artists: HashSet<&str> = from
        .iter()
        .flat_map(|&i| c.songs[i].artists.iter().map(|a| a.id.as_str()))
        .filter(|id| *id != artist_id(crate::catalog::UNKNOWN_ARTIST))
        .collect();
    let genres: HashSet<String> = from
        .iter()
        .flat_map(|&i| c.songs[i].fact.genres.iter().map(|g| g.to_lowercase()))
        .collect();
    let beside: HashSet<i64> = beside.iter().copied().collect();
    let mut all: Vec<(f64, &Song)> = Vec::new();
    for (i, s) in c.songs.iter().enumerate() {
        if seeds.contains(&i) {
            continue;
        }
        let mut score = 0.0;
        if beside.contains(&s.id) {
            score += 6.0;
        }
        if s.artists.iter().any(|a| artists.contains(a.id.as_str())) {
            score += 3.0;
        }
        let shared = s
            .fact
            .genres
            .iter()
            .filter(|g| genres.contains(&g.to_lowercase()))
            .count();
        score += 2.0 * shared.min(3) as f64;
        if score == 0.0 {
            continue;
        }
        // Songs the user rates well come sooner, poor ones later.
        if let Some(r) = m.ratings.get(&s.id) {
            score += (r - 5.0) / 5.0;
        }
        all.push((score + 2.0 * chance(), s));
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    // No artist takes over while others are left.
    let most = (count / 4).max(2);
    let mut taken: HashMap<&str, usize> = HashMap::new();
    let (mut out, mut later) = (Vec::new(), Vec::new());
    for (_, s) in all {
        let n = taken
            .entry(s.artists.first().map_or("", |a| a.id.as_str()))
            .or_default();
        *n += 1;
        if *n <= most {
            out.push(s);
        } else {
            later.push(s);
        }
    }
    out.extend(later);
    out.truncate(count);
    out
}

/// The library's own copies of songs a site named.
fn in_library(c: &Catalog, found: &[RelatedSong]) -> Vec<i64> {
    let mut by_url: HashMap<&str, i64> = HashMap::new();
    let mut by_name: HashMap<(String, &str), i64> = HashMap::new();
    for s in &c.songs {
        if let Some(u) = &s.url {
            by_url.insert(u, s.id);
        }
        for a in &s.artists {
            by_name.insert((s.title.to_lowercase(), &a.id), s.id);
        }
    }
    found
        .iter()
        .filter_map(|r| {
            by_url.get(r.url.as_str()).copied().or_else(|| {
                let artist = artist_id(r.artist.as_deref()?);
                by_name
                    .get(&(r.title.to_lowercase(), artist.as_str()))
                    .copied()
            })
        })
        .collect()
}

impl Subsonic {
    /// `getSimilarSongs`: `from` are the places in the catalog of the song,
    /// or of the album's or artist's songs.
    pub(crate) async fn similar<'a>(
        &self,
        c: &'a Catalog,
        m: &Marks,
        from: &[usize],
        count: usize,
    ) -> Vec<&'a Song> {
        // One song is asked about; an artist's or album's stands for the rest.
        let beside = match (self.inner.ctx.related.get(), from.first()) {
            (Some(site), Some(&i)) => {
                let s = &c.songs[i];
                let seed = Seed {
                    title: Some(s.title.clone()),
                    artist: Some(s.artist.clone()),
                    url: s.url.clone(),
                    duration: s.duration,
                };
                match tokio::time::timeout(SITE_TIME, site.related(&seed)).await {
                    Ok(Ok(found)) => in_library(c, &found),
                    Ok(Err(e)) => {
                        tracing::debug!("phone apps: no related songs from the site: {e}");
                        Vec::new()
                    }
                    Err(_) => Vec::new(),
                }
            }
            _ => Vec::new(),
        };
        pick(c, m, from, &beside, count, || {
            let mut b = [0u8; 4];
            let _ = getrandom::fill(&mut b);
            f64::from(u32::from_le_bytes(b)) / f64::from(u32::MAX)
        })
    }
}
