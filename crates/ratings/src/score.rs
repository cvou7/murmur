//! Album and artist scores from song ratings (pure, no I/O).
//!
//! - An album's score is the average of its rated songs, each weighted by
//!   its length, so a 9-minute song weighs more than a 40-second skit.
//!   Songs set to "don't count" are left out entirely. While some songs are
//!   unrated the score is partial: "7.4 · 3 of 12 rated".
//! - An artist's score is the plain average of their album scores, with
//!   their loose singles taken together as one more group. Groups with no
//!   rated songs are left out.

use serde::Serialize;

/// One song of an album, as the score sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Song {
    /// Tenths: 0 to 100. None when unrated.
    pub rating: Option<u8>,
    /// False when the user set it to "don't count".
    pub counts: bool,
    /// Seconds, when known.
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Score {
    /// 0.0 to 10.0, one decimal. None when no song that counts is rated.
    pub score: Option<f64>,
    /// Songs that count and are rated.
    pub rated: usize,
    /// Songs that count.
    pub total: usize,
}

/// The unrounded length-weighted average, in points (0 to 10).
fn weighted(songs: &[Song]) -> Option<f64> {
    let rated: Vec<&Song> = songs
        .iter()
        .filter(|s| s.counts && s.rating.is_some())
        .collect();
    if rated.is_empty() {
        return None;
    }
    // A song of unknown length weighs as much as the average known one.
    let known: Vec<f64> = rated
        .iter()
        .filter_map(|s| s.duration)
        .filter(|d| d.is_finite() && *d > 0.0)
        .collect();
    let fallback = if known.is_empty() {
        1.0
    } else {
        known.iter().sum::<f64>() / known.len() as f64
    };
    let (mut sum, mut weight) = (0.0, 0.0);
    for s in rated {
        let w = s
            .duration
            .filter(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(fallback);
        sum += w * f64::from(s.rating.unwrap_or(0)) / 10.0;
        weight += w;
    }
    Some(sum / weight)
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

pub fn album(songs: &[Song]) -> Score {
    Score {
        score: weighted(songs).map(round1),
        rated: songs
            .iter()
            .filter(|s| s.counts && s.rating.is_some())
            .count(),
        total: songs.iter().filter(|s| s.counts).count(),
    }
}

/// The average of the groups' scores (unrounded until the end), and how
/// many groups had one.
pub fn artist(groups: &[Vec<Song>]) -> (Option<f64>, usize) {
    let scores: Vec<f64> = groups.iter().filter_map(|g| weighted(g)).collect();
    if scores.is_empty() {
        return (None, 0);
    }
    (
        Some(round1(scores.iter().sum::<f64>() / scores.len() as f64)),
        scores.len(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(rating: Option<u8>, duration: f64) -> Song {
        Song {
            rating,
            counts: true,
            duration: Some(duration),
        }
    }

    #[test]
    fn album_is_weighted_by_length() {
        // A 10 for 300 s and a 4 for 100 s: (3000 + 400) / 400 = 8.5.
        let a = album(&[s(Some(100), 300.0), s(Some(40), 100.0)]);
        assert_eq!(a.score, Some(8.5));
        assert_eq!((a.rated, a.total), (2, 2));
    }

    #[test]
    fn partial_until_everything_is_rated() {
        let a = album(&[s(Some(74), 200.0), s(None, 200.0), s(None, 180.0)]);
        assert_eq!(a.score, Some(7.4));
        assert_eq!((a.rated, a.total), (1, 3));
        let none = album(&[s(None, 200.0)]);
        assert_eq!(none.score, None);
        assert_eq!((none.rated, none.total), (0, 1));
    }

    #[test]
    fn dont_count_songs_are_left_out() {
        let mut skit = s(Some(10), 40.0);
        skit.counts = false;
        let mut unrated_skit = s(None, 30.0);
        unrated_skit.counts = false;
        let a = album(&[s(Some(80), 200.0), skit, unrated_skit]);
        assert_eq!(a.score, Some(8.0));
        assert_eq!((a.rated, a.total), (1, 1), "neither skit is counted");
    }

    #[test]
    fn unknown_lengths_weigh_like_the_average() {
        let mut u = s(Some(20), 0.0);
        u.duration = None;
        // Known: 100 s at 8.0. Unknown weighs 100 s: (800 + 200) / 200 = 5.0.
        assert_eq!(album(&[s(Some(80), 100.0), u]).score, Some(5.0));
        // Nothing known: a plain average.
        let mut v = u;
        v.rating = Some(60);
        assert_eq!(album(&[u, v]).score, Some(4.0));
    }

    #[test]
    fn artist_averages_albums_and_singles() {
        let album_a = vec![s(Some(90), 100.0), s(Some(70), 100.0)]; // 8.0
        let album_b = vec![s(Some(60), 100.0), s(None, 100.0)]; // 6.0, partial
        let unrated = vec![s(None, 100.0)];
        let singles = vec![s(Some(100), 100.0)]; // 10.0
        let (score, groups) = artist(&[album_a, album_b, unrated, singles]);
        assert_eq!(score, Some(8.0));
        assert_eq!(groups, 3);
        assert_eq!(artist(&[]), (None, 0));
    }

    #[test]
    fn artist_rounds_once() {
        // 7.25 and 7.35 average to 7.3; rounding each first would give 7.35 -> 7.4.
        let a = vec![s(Some(70), 100.0), s(Some(75), 100.0)];
        let b = vec![s(Some(70), 100.0), s(Some(77), 100.0)];
        assert_eq!(artist(&[a, b]).0, Some(7.3));
    }
}
