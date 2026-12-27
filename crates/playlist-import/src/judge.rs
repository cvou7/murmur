//! Deciding whether two songs are the same, exactly.
//!
//! A match needs all three: the same title (after the usual tidying of
//! "feat.", brackets and video words, but never version words like "Remix"
//! or "Sped Up"), at least one shared artist, and both lengths known and
//! within three seconds. Anything less is at most a choice for the user,
//! never a match on its own.

use std::collections::HashMap;

use murmur_core::names::MatchKey;
pub use murmur_core::same_song::{fit, judge, Fit, Found, Judged, Wanted, MAX_OPTIONS};
use murmur_core::tracks;
use rusqlite::Connection;
use serde::Serialize;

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
