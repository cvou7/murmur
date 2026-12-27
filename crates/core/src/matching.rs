//! Finding the library song for a play in another service's history (Last.fm, ListenBrainz). A match is
//! exact (same title and a shared artist after tidying names like "feat."
//! and brackets); when two library songs fit, or none does, nothing is
//! chosen: the play is kept by name and flagged. Never a guess.

use std::collections::HashMap;

use crate::names::MatchKey;
use crate::tracks;
use rusqlite::Connection;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Match {
    Matched(i64),
    /// More than one library song fits.
    Ambiguous,
    Unmatched,
}

impl Match {
    pub fn track_id(self) -> Option<i64> {
        match self {
            Match::Matched(id) => Some(id),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Match::Matched(_) => "matched",
            Match::Ambiguous => "ambiguous",
            Match::Unmatched => "unmatched",
        }
    }
}

pub struct Matcher {
    by_title: HashMap<String, Vec<(MatchKey, i64)>>,
}

impl Matcher {
    pub fn load(conn: &Connection) -> rusqlite::Result<Matcher> {
        let mut by_title: HashMap<String, Vec<(MatchKey, i64)>> = HashMap::new();
        for c in tracks::candidates(conn)? {
            let key = MatchKey::new(&c.title, c.artist.as_deref(), None);
            if key.title.is_empty() {
                continue;
            }
            by_title
                .entry(key.title.clone())
                .or_default()
                .push((key, c.id));
        }
        Ok(Matcher { by_title })
    }

    pub fn find(&self, artist: &str, title: &str) -> Match {
        let key = MatchKey::new(title, Some(artist), None);
        let Some(list) = self.by_title.get(&key.title) else {
            return Match::Unmatched;
        };
        let mut hits = list
            .iter()
            .filter(|(k, _)| key.same_song(k))
            .map(|(_, id)| *id);
        match (hits.next(), hits.next()) {
            (None, _) => Match::Unmatched,
            (Some(id), None) => Match::Matched(id),
            _ => Match::Ambiguous,
        }
    }
}

/// `2026-12-01T20:15:00Z` for Unix seconds.
pub fn iso(uts: i64) -> String {
    let days = uts.div_euclid(86_400);
    let secs = uts.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}
