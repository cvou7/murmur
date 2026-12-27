//! What a source says a song is (a candidate), how well it fits the song as
//! Murmur has it, and the before → after rows the user ticks.
//!
//! Nothing here decides which candidate is the song: the user does. The fit
//! marks only say what's plainly the same or different.

use murmur_core::names::{self, artist_keys, title_key, LENGTH_TOLERANCE};
use serde::{Deserialize, Serialize};

/// The song as Murmur has it now.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Current {
    pub title: String,
    /// The app's artist line ("A, B").
    pub artist: Option<String>,
    pub album: Option<String>,
    /// `album`, `ep` or `single`.
    pub kind: Option<String>,
    /// "2024", "2024-05" or "2024-05-16".
    pub released: Option<String>,
    pub duration: Option<f64>,
    /// The cover the user took before, if any (an https link).
    pub chosen_cover: Option<String>,
}

/// One answer from a source: a recording on one release, or the song's own
/// page.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Candidate {
    /// Unique within one lookup: `own`, `mb:<recording>:<release>`.
    pub id: String,
    /// `own` (the song's own site or file), `musicbrainz`.
    pub source: String,
    /// What to call the source on screen: "YouTube Music", "SoundCloud",
    /// "Your file", "MusicBrainz".
    pub source_label: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub kind: Option<String>,
    /// Extra words about the release ("Compilation", "Live").
    pub kind_note: Option<String>,
    pub released: Option<String>,
    /// Says where the date came from when it isn't a release date
    /// ("upload date").
    pub released_note: Option<String>,
    pub duration: Option<f64>,
    /// A picture for the release (https).
    pub cover_url: Option<String>,
    /// Whether `cover_url` is the release's own cover art (not a video
    /// thumbnail).
    pub release_cover: bool,
    /// Where to see this on the web.
    pub link: Option<String>,
    /// MusicBrainz IDs, for the album step and later steps.
    pub recording_id: Option<String>,
    pub release_id: Option<String>,
    /// The site and ID of the release for the album step: `musicbrainz`,
    /// `youtube` or `soundcloud`.
    pub release_site: Option<String>,
    pub track_number: Option<String>,
    pub country: Option<String>,
    /// MusicBrainz release status: "Official", "Bootleg"...
    pub status: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Same {
    Same,
    Some,
    Other,
    Unknown,
}

/// Plain marks of how well a candidate fits the song.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Fit {
    pub title: Same,
    pub artists: Same,
    /// Candidate length minus the song's, in whole seconds, when both known.
    pub length_diff: Option<i64>,
    /// Same title, an artist in common and lengths within 3 s.
    pub good: bool,
}

pub fn fit(current: &Current, c: &Candidate) -> Fit {
    let title = {
        let (a, b) = (title_key(&current.title), title_key(&c.title));
        if a.is_empty() || b.is_empty() {
            Same::Unknown
        } else if a == b {
            Same::Same
        } else {
            Same::Other
        }
    };
    let artists = match current.artist.as_deref() {
        None => Same::Unknown,
        Some(line) if c.artists.is_empty() => {
            let _ = line;
            Same::Unknown
        }
        Some(line) => {
            let mine: Vec<String> = artist_keys(line);
            let theirs: Vec<String> = c.artists.iter().flat_map(|a| artist_keys(a)).collect();
            let shared = theirs.iter().any(|k| mine.contains(k));
            let whole_mine = names::compact(line);
            let whole_theirs = names::compact(&c.artists.join(names::ARTIST_JOIN));
            if whole_mine == whole_theirs
                || (shared
                    && c.artists
                        .iter()
                        .all(|a| artist_keys(a).iter().any(|k| mine.contains(k)))
                    && mine.iter().all(|k| theirs.contains(k)))
            {
                Same::Same
            } else if shared {
                Same::Some
            } else {
                Same::Other
            }
        }
    };
    let length_diff = match (current.duration, c.duration) {
        (Some(a), Some(b)) if a > 0.0 && b > 0.0 => Some((b - a).round() as i64),
        _ => None,
    };
    let close = match (current.duration, c.duration) {
        (Some(a), Some(b)) => (a - b).abs() <= LENGTH_TOLERANCE,
        _ => false,
    };
    Fit {
        good: title == Same::Same && matches!(artists, Same::Same | Same::Some) && close,
        title,
        artists,
        length_diff,
    }
}

/// The details Look up can take.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Title,
    Artist,
    Album,
    Kind,
    Released,
    Cover,
}

pub const ALL_FIELDS: [Field; 6] = [
    Field::Title,
    Field::Artist,
    Field::Album,
    Field::Kind,
    Field::Released,
    Field::Cover,
];

/// One before → after line.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Row {
    pub field: Field,
    pub current: Option<String>,
    pub new: String,
    /// The same as now: nothing to take.
    pub same: bool,
    /// Ticked to begin with.
    pub tick: bool,
}

/// How precise a date is: 1 year, 2 month, 3 day.
fn precision(d: &str) -> usize {
    d.split('-').count()
}

fn same_text(a: Option<&str>, b: &str) -> bool {
    a.is_some_and(|a| names::tidy(a) == names::tidy(b))
}

/// The rows a candidate offers. A value a source doesn't have isn't
/// offered (Look up never empties a detail). Ticked to begin with: a value
/// that differs, except a date less precise than the one known and a
/// thumbnail over a known picture.
pub fn rows(current: &Current, c: &Candidate) -> Vec<Row> {
    let mut out = Vec::new();
    let mut push = |field: Field,
                    cur: Option<String>,
                    new: Option<String>,
                    tick: &dyn Fn(&Option<String>, &str) -> bool| {
        let Some(new) = new.map(|n| names::tidy(&n)).filter(|n| !n.is_empty()) else {
            return;
        };
        let same = same_text(cur.as_deref(), &new);
        let tick = !same && tick(&cur, &new);
        out.push(Row {
            field,
            current: cur,
            new,
            same,
            tick,
        });
    };
    let differs = |_: &Option<String>, _: &str| true;
    push(
        Field::Title,
        Some(current.title.clone()),
        Some(c.title.clone()),
        &differs,
    );
    let artists = (!c.artists.is_empty()).then(|| c.artists.join(names::ARTIST_JOIN));
    push(Field::Artist, current.artist.clone(), artists, &differs);
    push(
        Field::Album,
        current.album.clone(),
        c.album.clone(),
        &differs,
    );
    push(Field::Kind, current.kind.clone(), c.kind.clone(), &differs);
    push(
        Field::Released,
        current.released.clone(),
        c.released.clone(),
        &|cur: &Option<String>, new: &str| match cur {
            None => true,
            Some(cur) => precision(new) >= precision(cur),
        },
    );
    let release_cover = c.release_cover;
    push(
        Field::Cover,
        current.chosen_cover.clone(),
        c.cover_url.clone().filter(|u| u.starts_with("https://")),
        &|cur: &Option<String>, _: &str| cur.is_none() && release_cover,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn current() -> Current {
        Current {
            title: "enamored with dread (prod. damian1k)".into(),
            artist: Some("alpines 3".into()),
            album: None,
            kind: None,
            released: Some("2024".into()),
            duration: Some(150.0),
            chosen_cover: None,
        }
    }

    fn cand() -> Candidate {
        Candidate {
            id: "mb:r:x".into(),
            source: "musicbrainz".into(),
            title: "enamored with dread".into(),
            artists: vec!["bleood".into(), "m4ri".into()],
            album: Some("enamored with dread".into()),
            kind: Some("single".into()),
            released: Some("2024-05-16".into()),
            duration: Some(151.4),
            cover_url: Some("https://coverartarchive.org/release/x/front-500".into()),
            release_cover: true,
            ..Default::default()
        }
    }

    #[test]
    fn fit_marks_say_what_is_plainly_the_same() {
        let f = fit(&current(), &cand());
        assert_eq!(f.title, Same::Same, "prod. parts don't count");
        assert_eq!(f.artists, Same::Other);
        assert_eq!(f.length_diff, Some(1));
        assert!(!f.good, "no artist in common");

        let mut c = current();
        c.artist = Some("bleood, m4ri".into());
        assert_eq!(fit(&c, &cand()).artists, Same::Same);
        assert!(fit(&c, &cand()).good);
        c.artist = Some("bleood".into());
        assert_eq!(fit(&c, &cand()).artists, Same::Some);
        let mut far = cand();
        far.duration = Some(160.0);
        assert!(!fit(&c, &far).good, "lengths must be within 3 s");
        far.duration = None;
        assert_eq!(fit(&c, &far).length_diff, None);
    }

    #[test]
    fn rows_tick_what_differs_but_never_a_vaguer_date() {
        let r = rows(&current(), &cand());
        let get = |f: Field| r.iter().find(|x| x.field == f).unwrap();
        assert!(get(Field::Title).tick);
        assert!(get(Field::Artist).tick);
        assert!(get(Field::Album).tick && get(Field::Album).current.is_none());
        assert!(get(Field::Released).tick, "a full date over a year");
        assert!(get(Field::Cover).tick, "release art, no cover taken before");

        let mut c = current();
        c.released = Some("2024-05-16".into());
        let mut vague = cand();
        vague.released = Some("2024".into());
        let r = rows(&c, &vague);
        let d = r.iter().find(|x| x.field == Field::Released).unwrap();
        assert!(!d.tick, "a year over a full date isn't ticked");
        assert!(!d.same);
    }

    #[test]
    fn values_a_source_lacks_are_not_offered_and_same_values_are_not_ticked() {
        let mut c = cand();
        c.album = None;
        c.kind = Some("  ".into());
        c.cover_url = Some("http://insecure/x.jpg".into());
        c.title = "enamored with dread (prod. damian1k)".into();
        let r = rows(&current(), &c);
        assert!(r
            .iter()
            .all(|x| !matches!(x.field, Field::Album | Field::Kind | Field::Cover)));
        let t = r.iter().find(|x| x.field == Field::Title).unwrap();
        assert!(t.same && !t.tick);
    }

    #[test]
    fn a_thumbnail_is_not_ticked() {
        let mut c = cand();
        c.release_cover = false;
        let r = rows(&current(), &c);
        assert!(!r.iter().find(|x| x.field == Field::Cover).unwrap().tick);
    }
}
