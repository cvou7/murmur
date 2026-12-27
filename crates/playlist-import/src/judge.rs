//! Deciding whether two songs are the same, exactly.
//!
//! A match needs all three: the same title (after the usual tidying of
//! "feat.", brackets and video words, but never version words like "Remix"
//! or "Sped Up"), at least one shared artist, and both lengths known and
//! within three seconds. Anything less is at most a choice for the user,
//! never a match on its own.

use std::collections::HashMap;

use murmur_core::names::{MatchKey, LENGTH_TOLERANCE};
use murmur_core::tracks;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// A song as the playlist names it.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Wanted {
    pub title: String,
    #[serde(default)]
    pub artists: Vec<String>,
    #[serde(default)]
    pub duration: Option<f64>,
}

impl Wanted {
    pub fn key(&self) -> MatchKey {
        let artist = (!self.artists.is_empty()).then(|| self.artists.join(", "));
        MatchKey::new(&self.title, artist.as_deref(), self.duration)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// The same song.
    Exact,
    /// Same title and a shared artist, but the lengths differ or one isn't
    /// known: maybe another version. The user decides.
    Close,
    /// Same title only, or a shared artist with a different title.
    Loose,
    No,
}

pub fn fit(a: &MatchKey, b: &MatchKey) -> Fit {
    let title = !a.title.is_empty() && a.title == b.title;
    let artist = !a.artists.is_empty() && a.artists.iter().any(|x| b.artists.contains(x));
    let length = match (a.duration, b.duration) {
        (Some(x), Some(y)) => (x - y).abs() <= LENGTH_TOLERANCE,
        _ => false,
    };
    match (title, artist, length) {
        (true, true, true) => Fit::Exact,
        (true, true, false) => Fit::Close,
        (true, false, _) => Fit::Loose,
        // Another title by a shared artist is offered only when one title
        // holds the other ("Song" and "Song (Sped Up)"), never any song of theirs.
        (false, true, _)
            if !a.title.is_empty()
                && !b.title.is_empty()
                && (a.title.contains(&b.title) || b.title.contains(&a.title)) =>
        {
            Fit::Loose
        }
        _ => Fit::No,
    }
}

/// A library song, as the review shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LibSong {
    pub track_id: i64,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    pub downloaded: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LibraryMatch {
    /// This library song, for sure.
    Matched {
        song: LibSong,
    },
    /// More than one could be it, or one that's close but not certain.
    Choose {
        options: Vec<LibSong>,
    },
    None,
}

/// The library, indexed by title for matching.
pub struct Library {
    by_title: HashMap<String, Vec<(MatchKey, LibSong)>>,
}

const MAX_OPTIONS: usize = 5;

impl Library {
    pub fn load(conn: &Connection) -> rusqlite::Result<Library> {
        let mut by_title: HashMap<String, Vec<(MatchKey, LibSong)>> = HashMap::new();
        for c in tracks::candidates(conn)? {
            let key = MatchKey::new(&c.title, c.artist.as_deref(), c.duration);
            if key.title.is_empty() {
                continue;
            }
            by_title.entry(key.title.clone()).or_default().push((
                key,
                LibSong {
                    track_id: c.id,
                    title: c.title,
                    artist: c.artist,
                    duration: c.duration,
                    downloaded: c.downloaded,
                },
            ));
        }
        Ok(Library { by_title })
    }

    pub fn find(&self, w: &Wanted) -> LibraryMatch {
        let key = w.key();
        let Some(list) = self.by_title.get(&key.title) else {
            return LibraryMatch::None;
        };
        let mut exact = Vec::new();
        let mut close = Vec::new();
        for (k, s) in list {
            match fit(&key, k) {
                Fit::Exact => exact.push(s.clone()),
                Fit::Close => close.push(s.clone()),
                _ => {}
            }
        }
        // A song with a file wins over a streaming entry of the same song.
        let files: Vec<LibSong> = exact.iter().filter(|s| s.downloaded).cloned().collect();
        let pool = if files.is_empty() { exact } else { files };
        match pool.len() {
            1 => LibraryMatch::Matched {
                song: pool.into_iter().next().unwrap(),
            },
            0 if close.is_empty() => LibraryMatch::None,
            0 => LibraryMatch::Choose {
                options: close.into_iter().take(MAX_OPTIONS).collect(),
            },
            _ => LibraryMatch::Choose {
                options: pool.into_iter().take(MAX_OPTIONS).collect(),
            },
        }
    }
}

/// A site's search result, as the UI passes it back.
#[derive(Debug, Clone, Deserialize)]
pub struct Found {
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Judged {
    /// The result that is this song, by its position in the list.
    pub exact: Option<usize>,
    /// Results worth offering when there's no exact one, best first.
    pub close: Vec<usize>,
}

/// Which of a site's results is the song. Several exact results are the same
/// recording uploaded more than once (a single and its album): the closest
/// length wins, then the site's order.
pub fn judge(w: &Wanted, results: &[Found]) -> Judged {
    let key = w.key();
    let fits: Vec<(usize, Fit, f64)> = results
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let k = MatchKey::new(&r.title, r.artist.as_deref(), r.duration);
            let gap = match (key.duration, k.duration) {
                (Some(a), Some(b)) => (a - b).abs(),
                _ => f64::INFINITY,
            };
            (i, fit(&key, &k), gap)
        })
        .collect();
    let exact = fits
        .iter()
        .filter(|(_, f, _)| *f == Fit::Exact)
        .min_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)))
        .map(|(i, _, _)| *i);
    let mut close: Vec<&(usize, Fit, f64)> = fits
        .iter()
        .filter(|(_, f, _)| matches!(f, Fit::Close | Fit::Loose))
        .collect();
    close.sort_by_key(|(i, f, _)| (if *f == Fit::Close { 0 } else { 1 }, *i));
    Judged {
        exact,
        close: close
            .into_iter()
            .map(|(i, _, _)| *i)
            .take(MAX_OPTIONS)
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(title: &str, artists: &[&str], d: f64) -> Wanted {
        Wanted {
            title: title.into(),
            artists: artists.iter().map(|s| s.to_string()).collect(),
            duration: Some(d),
        }
    }

    fn f(title: &str, artist: &str, d: f64) -> Found {
        Found {
            title: title.into(),
            artist: Some(artist.into()),
            duration: Some(d),
        }
    }

    #[test]
    fn exact_needs_title_artist_and_length() {
        let want = w("i am impossible", &["Lucy Bedroque"], 142.0);
        let j = judge(
            &want,
            &[
                f("i am impossible (sped up)", "Lucy Bedroque", 120.0),
                f("i am impossible", "Someone Else", 142.0),
                f("i am impossible", "Lucy Bedroque", 160.0),
                f("i am impossible (prod. m8i)", "Lucy Bedroque", 143.5),
            ],
        );
        assert_eq!(j.exact, Some(3));
        // The other versions are offered, the same-title-and-artist one first.
        assert_eq!(j.close[0], 2);
        assert!(j.close.contains(&0) && j.close.contains(&1));
    }

    #[test]
    fn closest_length_then_site_order() {
        let want = w("HUMBLE.", &["Kendrick Lamar"], 177.0);
        let j = judge(
            &want,
            &[
                f("HUMBLE.", "Kendrick Lamar", 179.5),
                f("HUMBLE.", "Kendrick Lamar", 177.2),
                f("HUMBLE.", "Kendrick Lamar", 177.2),
            ],
        );
        assert_eq!(j.exact, Some(1));
    }

    #[test]
    fn features_and_collabs_share_an_artist() {
        let want = w("Wanted (feat. Kenny Mason)", &["JID", "Kenny Mason"], 200.0);
        let j = judge(&want, &[f("Wanted", "JID & Kenny Mason", 201.0)]);
        assert_eq!(j.exact, Some(0));
    }

    #[test]
    fn unknown_length_is_never_exact() {
        let want = w("song", &["artist"], 100.0);
        let j = judge(
            &want,
            &[Found {
                title: "song".into(),
                artist: Some("artist".into()),
                duration: None,
            }],
        );
        assert_eq!(j.exact, None);
        assert_eq!(j.close, vec![0]);
    }

    #[test]
    fn versions_are_not_the_same_song() {
        let want = w("Song", &["A"], 100.0);
        assert_eq!(judge(&want, &[f("Song (Remix)", "A", 100.0)]).exact, None);
        assert_eq!(
            judge(&want, &[f("Song (Official Video)", "A", 101.0)]).exact,
            Some(0)
        );
    }

    #[test]
    fn other_songs_by_the_artist_are_not_offered() {
        let want = w("HUMBLE.", &["Kendrick Lamar"], 177.0);
        let j = judge(
            &want,
            &[
                f("m.A.A.d city", "Kendrick Lamar", 351.0),
                f("HUMBLE. (Remix)", "Kendrick Lamar", 290.0),
            ],
        );
        assert_eq!(j.exact, None);
        assert_eq!(j.close, vec![1]);
    }
}
