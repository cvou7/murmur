//! Which library songs are copies of the same song, and how sure that is.
//!
//! **Sure**: the same file or link, or the same title, a shared artist and
//! lengths within 3 seconds (the app's usual exact rule), or the same names
//! and the same sound. **Maybe**: something is missing or slightly off (no
//! artist, no length, "(Explicit)" on one, a few seconds apart), they sound
//! the same under different names, or one looks like somebody's upload of the
//! other: the same title and length on two sites, or "Artist - Song" under
//! the uploader's name. A different version (a remix, live,
//! sped up) is never a copy, however alike the rest is.

use std::collections::{BTreeSet, HashMap, HashSet};

use murmur_core::files::path_key;
use murmur_core::names::{self, LENGTH_TOLERANCE};
use murmur_core::source_url;
use serde::Serialize;

/// Lengths up to this far apart can still be the same song with a longer
/// ending (a maybe).
pub const LOOSE_LENGTH: f64 = 10.0;

/// How close the lengths must be when the artists differ: an upload of the
/// same recording is hardly ever further off.
const UPLOAD_LENGTH: f64 = 2.0;

/// Words that make a song another version of itself.
const VERSION_WORDS: &[&str] = &[
    "8d",
    "acapella",
    "acappella",
    "acoustic",
    "alt",
    "alternate",
    "bootleg",
    "chopped",
    "cover",
    "daycore",
    "demo",
    "edit",
    "extended",
    "flip",
    "hardstyle",
    "instrumental",
    "instrumentals",
    "karaoke",
    "live",
    "mashup",
    "nightcore",
    "orchestral",
    "piano",
    "remake",
    "remix",
    "remixed",
    "reprise",
    "reverb",
    "rework",
    "rmx",
    "screwed",
    "session",
    "sessions",
    "slowed",
    "sped",
    "speed",
    "take",
    "unplugged",
    "vip",
];

/// The ones that count when only an album's name has them.
const ALBUM_VERSIONS: &[&str] = &[
    "acoustic",
    "instrumental",
    "instrumentals",
    "karaoke",
    "live",
    "nightcore",
    "remixes",
    "slowed",
    "sped",
    "unplugged",
];

/// Words that name the release or master, not another version: a title that
/// differs only by these is a maybe.
const EDITION_WORDS: &[&str] = &[
    "album",
    "bonus",
    "clean",
    "deluxe",
    "dirty",
    "edition",
    "explicit",
    "mix",
    "mono",
    "original",
    "remaster",
    "remastered",
    "single",
    "stereo",
    "track",
    "version",
];

/// Titles so common that two of them on different albums are often
/// different songs.
const COMMON_TITLES: &[&str] = &[
    "bonustrack",
    "freestyle",
    "interlude",
    "intro",
    "outro",
    "skit",
    "untitled",
];

#[derive(Debug, Clone, Default)]
pub struct Song {
    pub id: i64,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    pub url: Option<String>,
    pub file_path: Option<String>,
    /// The song's fingerprint, by its content, when its file has been listened to.
    pub print: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Certainty {
    Sure,
    Maybe,
}

/// Why two songs are listed together.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum Reason {
    SameFile,
    SameLink,
    /// The same names, and they sound the same.
    SameSound,
    /// The same title, a shared artist, the same length.
    SameNames,
    /// They sound the same, but are named differently.
    SoundOnly,
    LengthUnknown,
    LengthsDiffer {
        seconds: u32,
    },
    ArtistMissing,
    /// The same title and length under different artists, on two sites or
    /// with the artist named in an upload's title.
    ArtistsDiffer,
    /// One title says more: "(Explicit)", "(2011 Remaster)".
    OtherEdition,
    /// "Intro" and the like, on two albums.
    CommonTitle,
    /// One is on an album whose name says "live", "acoustic"…
    AlbumVersion,
    /// The same names and length, but they don't sound the same.
    SoundsDifferent,
}

/// How the sound of two songs compares, when both were listened to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Same,
    Different,
    /// Alike in part, or one wasn't listened to.
    Unknown,
}

fn words(s: &str) -> BTreeSet<String> {
    names::fold(s)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// Drops "(Explicit)", "[2011 Remaster]" and a final " - Remastered 2011".
fn without_edition(title: &str) -> String {
    let edition = |s: &str| {
        let w = words(s);
        w.iter().any(|w| EDITION_WORDS.contains(&w.as_str()))
            && w.iter().all(|w| {
                EDITION_WORDS.contains(&w.as_str())
                    || (w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit()))
            })
    };
    let mut t = title.to_string();
    for (inner, whole) in names::bracket_groups(title) {
        if edition(inner) {
            t = t.replacen(whole, " ", 1);
        }
    }
    if let Some(i) = t.rfind(" - ") {
        if edition(&t[i + 3..]) {
            t.truncate(i);
        }
    }
    names::tidy(&t)
}

/// A song as it's compared.
struct Key {
    /// The title for matching.
    title: String,
    /// The title without edition words.
    loose: String,
    artists: Vec<String>,
    /// "Artist - Song" under a name that isn't the artist's: the song and the
    /// artists its title names.
    upload: Option<(String, Vec<String>)>,
    versions: BTreeSet<String>,
    album: String,
    album_versions: BTreeSet<String>,
    duration: Option<f64>,
    link: Option<(String, String)>,
    file: Option<String>,
}

impl Key {
    fn of(s: &Song) -> Key {
        let artist = s.artist.as_deref();
        let bare = without_edition(&s.title);
        let (title, artists) = names::song_keys(&s.title, artist);
        let (loose, _) = names::song_keys(&bare, artist);
        // "Live - Selling the Drama": the artist's name isn't a version.
        let own = names::split_dash(&s.title)
            .filter(|(left, _)| {
                artists.is_empty() || names::artist_keys(left).iter().any(|k| artists.contains(k))
            })
            .map(|(_, right)| right)
            .unwrap_or_else(|| s.title.clone());
        let versions = words(&own)
            .into_iter()
            .filter(|w| VERSION_WORDS.contains(&w.as_str()))
            .collect();
        let upload = names::split_dash(&bare)
            .map(|(left, right)| (names::title_key(&right), names::artist_keys(&left)))
            .filter(|(t, by)| {
                !t.is_empty() && !artists.is_empty() && !by.iter().any(|k| artists.contains(k))
            });
        let album = s.album.as_deref().unwrap_or("");
        Key {
            title,
            loose,
            artists,
            upload,
            versions,
            album: names::compact(&without_edition(album)),
            album_versions: words(album)
                .into_iter()
                .filter(|w| ALBUM_VERSIONS.contains(&w.as_str()))
                .collect(),
            duration: s.duration.filter(|d| d.is_finite() && *d > 0.0),
            link: s
                .url
                .as_deref()
                .and_then(|u| source_url::clean(u).ok())
                .map(|c| {
                    let id = c.source_id.unwrap_or(c.url);
                    (c.site.source().to_string(), id)
                }),
            file: s.file_path.as_deref().map(path_key),
        }
    }
}

/// Whether one can be somebody's upload of the other, going by what their
/// titles say and where they're from.
fn uploaded(a: &Key, b: &Key) -> bool {
    let shares = |x: &[String], y: &[String]| x.iter().any(|k| y.contains(k));
    let names = |x: &Key, y: &Key| {
        x.upload
            .as_ref()
            .is_some_and(|(t, by)| *t == y.loose && shares(by, &y.artists))
    };
    let two_sites = match (&a.link, &b.link) {
        (Some((x, _)), Some((y, _))) => x != y,
        _ => false,
    };
    let both = match (&a.upload, &b.upload) {
        (Some((t, x)), Some((u, y))) => t == u && shares(x, y),
        _ => false,
    };
    names(a, b) || names(b, a) || both || (two_sites && !a.title.is_empty() && a.title == b.title)
}

fn judge(a: &Key, b: &Key, sound: impl Fn() -> Sound) -> Option<(Certainty, Reason)> {
    use Certainty::{Maybe, Sure};
    if a.file.is_some() && a.file == b.file {
        return Some((Sure, Reason::SameFile));
    }
    if a.link.is_some() && a.link == b.link {
        return Some((Sure, Reason::SameLink));
    }
    if a.versions != b.versions {
        return None;
    }
    let gap = match (a.duration, b.duration) {
        (Some(x), Some(y)) => Some((x - y).abs()),
        _ => None,
    };
    // The names don't match: only the sound, or an upload's title, tells.
    let other_names = || match sound() {
        Sound::Same => Some((Maybe, Reason::SoundOnly)),
        Sound::Different => None,
        Sound::Unknown => (gap.is_some_and(|g| g <= UPLOAD_LENGTH)
            && !COMMON_TITLES.contains(&a.loose.as_str())
            && uploaded(a, b))
        .then_some((Maybe, Reason::ArtistsDiffer)),
    };
    if a.loose.is_empty() || a.loose != b.loose {
        return other_names();
    }
    if a.artists.is_empty() || b.artists.is_empty() {
        return match sound() {
            Sound::Same if a.title == b.title => Some((Sure, Reason::SameSound)),
            Sound::Same => Some((Maybe, Reason::OtherEdition)),
            Sound::Different => None,
            Sound::Unknown => (gap.is_some_and(|g| g <= LENGTH_TOLERANCE)
                && !COMMON_TITLES.contains(&a.loose.as_str()))
            .then_some((Maybe, Reason::ArtistMissing)),
        };
    }
    if !a.artists.iter().any(|x| b.artists.contains(x)) {
        return other_names();
    }
    if gap.is_some_and(|g| g > LOOSE_LENGTH) {
        return None;
    }
    let sound = sound();
    if a.title != b.title {
        // A clean and an explicit version sound nearly the same, so even
        // the same sound leaves this to the user.
        return (sound != Sound::Different && gap.is_some_and(|g| g <= LENGTH_TOLERANCE))
            .then_some((Maybe, Reason::OtherEdition));
    }
    if sound == Sound::Same {
        return Some((Sure, Reason::SameSound));
    }
    match gap {
        Some(g) if g <= LENGTH_TOLERANCE => {
            let albums_differ = !a.album.is_empty() && !b.album.is_empty() && a.album != b.album;
            Some(if sound == Sound::Different {
                (Maybe, Reason::SoundsDifferent)
            } else if a.album_versions != b.album_versions && albums_differ {
                (Maybe, Reason::AlbumVersion)
            } else if albums_differ && COMMON_TITLES.contains(&a.title.as_str()) {
                (Maybe, Reason::CommonTitle)
            } else {
                (Sure, Reason::SameNames)
            })
        }
        _ if sound == Sound::Different => None,
        Some(g) => Some((
            Maybe,
            Reason::LengthsDiffer {
                seconds: g.round() as u32,
            },
        )),
        None => Some((Maybe, Reason::LengthUnknown)),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub certainty: Certainty,
    /// The weakest reason among its pairs.
    pub reason: Reason,
    pub ids: Vec<i64>,
}

fn pair(a: i64, b: i64) -> (i64, i64) {
    (a.min(b), a.max(b))
}

/// The groups of copies. `dismissed` pairs are never listed together.
/// `sounds` are pairs known to sound the same; `sound` compares any two.
/// Every song in a group matches every other one in it, and a song is in
/// one group at most: sure ones first, so a maybe that involves them shows
/// once they're settled.
pub fn find(
    songs: &[Song],
    dismissed: &HashSet<(i64, i64)>,
    sounds: &[(i64, i64)],
    sound: impl Fn(&Song, &Song) -> Sound,
) -> Vec<Group> {
    let keys: Vec<Key> = songs.iter().map(Key::of).collect();
    let at: HashMap<i64, usize> = songs.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
    // Only songs that share something are compared.
    let mut buckets: HashMap<(u8, String), Vec<usize>> = HashMap::new();
    for (i, k) in keys.iter().enumerate() {
        if !k.loose.is_empty() {
            buckets.entry((0, k.loose.clone())).or_default().push(i);
        }
        if let Some((title, _)) = &k.upload {
            buckets.entry((0, title.clone())).or_default().push(i);
        }
        if let Some((site, id)) = &k.link {
            buckets
                .entry((1, format!("{site} {id}")))
                .or_default()
                .push(i);
        }
        if let Some(f) = &k.file {
            buckets.entry((2, f.clone())).or_default().push(i);
        }
    }
    let mut pairs: BTreeSet<(usize, usize)> = BTreeSet::new();
    for b in buckets.values() {
        for (n, &i) in b.iter().enumerate() {
            pairs.extend(b[n + 1..].iter().map(|&j| (i.min(j), i.max(j))));
        }
    }
    for (a, b) in sounds {
        if let (Some(&i), Some(&j)) = (at.get(a), at.get(b)) {
            if i != j {
                pairs.insert((i.min(j), i.max(j)));
            }
        }
    }
    let mut edges: HashMap<(usize, usize), (Certainty, Reason)> = HashMap::new();
    for (i, j) in pairs {
        if dismissed.contains(&pair(songs[i].id, songs[j].id)) {
            continue;
        }
        if let Some(e) = judge(&keys[i], &keys[j], || sound(&songs[i], &songs[j])) {
            edges.insert((i, j), e);
        }
    }
    let edge = |i: usize, j: usize| edges.get(&(i.min(j), i.max(j)));

    let mut linked: Vec<usize> = edges.keys().flat_map(|&(i, j)| [i, j]).collect();
    linked.sort_unstable();
    linked.dedup();
    let mut taken: HashSet<usize> = HashSet::new();
    let mut out = Vec::new();
    for want in [Certainty::Sure, Certainty::Maybe] {
        let fits = |i: usize, j: usize| edge(i, j).is_some_and(|e| e.0 <= want);
        for &i in &linked {
            if taken.contains(&i) {
                continue;
            }
            let mut g = vec![i];
            for &j in linked.iter().filter(|&&j| j > i) {
                if !taken.contains(&j) && g.iter().all(|&k| fits(k, j)) {
                    g.push(j);
                }
            }
            if g.len() < 2 {
                continue;
            }
            let mut weakest: Option<&(Certainty, Reason)> = None;
            for (n, &a) in g.iter().enumerate() {
                for &b in &g[n + 1..] {
                    let e = edge(a, b).expect("every pair in a group matches");
                    if weakest.is_none_or(|w| e.0 > w.0) {
                        weakest = Some(e);
                    }
                }
            }
            let (certainty, reason) = weakest.expect("two songs or more").clone();
            taken.extend(&g);
            out.push(Group {
                certainty,
                reason,
                ids: g.into_iter().map(|i| songs[i].id).collect(),
            });
        }
    }
    let title: HashMap<i64, String> = songs
        .iter()
        .map(|s| (s.id, s.title.to_lowercase()))
        .collect();
    out.sort_by(|a, b| {
        (a.certainty, &title[&a.ids[0]], a.ids[0]).cmp(&(b.certainty, &title[&b.ids[0]], b.ids[0]))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: i64, title: &str, artist: &str, secs: f64) -> Song {
        Song {
            id,
            title: title.into(),
            artist: (!artist.is_empty()).then(|| artist.into()),
            duration: (secs > 0.0).then_some(secs),
            ..Default::default()
        }
    }

    fn run(songs: &[Song], s: Sound) -> Vec<Group> {
        find(songs, &HashSet::new(), &[], |_, _| s)
    }

    /// What a pair comes out as.
    fn two(a: Song, b: Song, s: Sound) -> Option<(Certainty, Reason)> {
        let g = run(&[a, b], s);
        assert!(g.len() <= 1);
        g.into_iter().next().map(|g| (g.certainty, g.reason))
    }

    use Certainty::*;
    use Sound::*;

    #[test]
    fn the_same_names_and_length_are_sure() {
        for (t, a) in [
            ("Song", "Artist"),
            ("Song (Official Video)", "Artist"),
            ("Artist - Song [Official Audio]", "Artist"),
            ("Song (feat. Other)", "Artist, Other"),
            ("song", "ARTIST"),
        ] {
            assert_eq!(
                two(
                    song(1, "Song", "Artist", 200.0),
                    song(2, t, a, 202.0),
                    Unknown
                ),
                Some((Sure, Reason::SameNames)),
                "{t}"
            );
        }
    }

    #[test]
    fn streams_from_two_sites_are_compared_by_their_names() {
        let on = |mut s: Song, url: &str| {
            s.url = Some(url.into());
            s
        };
        let yt = "https://music.youtube.com/watch?v=aaaaaaaaaaa";
        let sc = "https://soundcloud.com/otuka/moon";
        assert_eq!(
            two(
                on(song(1, "Moon", "Otuka", 200.0), yt),
                on(song(2, "moon", "otuka", 201.0), sc),
                Sound::Unknown
            ),
            Some((Certainty::Sure, Reason::SameNames))
        );
    }

    #[test]
    fn an_upload_under_another_name_is_a_maybe() {
        let on = |id, title: &str, artist: &str, secs, site: &str| Song {
            url: Some(match site {
                "yt" => format!("https://music.youtube.com/watch?v=aaaaaaaaaa{id}"),
                _ => format!("https://soundcloud.com/someone/song-{id}"),
            }),
            ..song(id, title, artist, secs)
        };
        let moon = || on(1, "Moon", "Otuka", 200.0, "yt");
        let differ = Some((Maybe, Reason::ArtistsDiffer));
        // The same title and length on two sites.
        let sc = || on(2, "Moon", "uploads4u", 201.0, "sc");
        assert_eq!(two(moon(), sc(), Unknown), differ);
        assert_eq!(two(moon(), sc(), Different), None);
        assert_eq!(
            two(moon(), on(2, "Moon", "uploads4u", 203.0, "sc"), Unknown),
            None
        );
        assert_eq!(
            two(
                moon(),
                on(2, "Moon (Slowed)", "uploads4u", 200.0, "sc"),
                Unknown
            ),
            None
        );
        assert_eq!(
            two(
                on(1, "Intro", "Otuka", 60.0, "yt"),
                on(2, "Intro", "x", 60.0, "sc"),
                Unknown
            ),
            None
        );
        // On one site, two artists' songs of one name are different songs,
        // unless an upload's title names the artist.
        assert_eq!(
            two(moon(), on(2, "Moon", "uploads4u", 200.0, "yt"), Unknown),
            None
        );
        let named = || on(2, "Otuka - Moon", "uploads4u", 200.0, "yt");
        assert_eq!(two(moon(), named(), Unknown), differ);
        assert_eq!(
            two(
                on(3, "Otuka - Moon", "other uploads", 200.0, "yt"),
                named(),
                Unknown
            ),
            differ
        );
        assert_eq!(
            two(on(1, "Moon", "Someone", 200.0, "yt"), named(), Unknown),
            None
        );
    }

    #[test]
    fn another_version_is_never_a_copy() {
        for t in [
            "Song (Remix)",
            "Song - Live",
            "Song (Sped Up)",
            "song slowed + reverb",
            "Song feat. Other (Remix)",
            "Song (Instrumental)",
            "Song (Demo)",
            "Song [Radio Edit]",
        ] {
            for s in [Unknown, Same] {
                assert_eq!(
                    two(
                        song(1, "Song", "Artist", 200.0),
                        song(2, t, "Artist", 200.0),
                        s
                    ),
                    None,
                    "{t}"
                );
            }
        }
        // The same version twice is.
        assert_eq!(
            two(
                song(1, "Song (Remix)", "Artist", 200.0),
                song(2, "Song [Remix]", "Artist", 200.0),
                Unknown
            ),
            Some((Sure, Reason::SameNames))
        );
        // A band called Live isn't a live version.
        assert_eq!(
            two(
                song(1, "Live - Selling the Drama", "Live", 200.0),
                song(2, "Selling the Drama", "Live", 200.0),
                Unknown
            ),
            Some((Sure, Reason::SameNames))
        );
    }

    #[test]
    fn a_doubt_makes_it_a_maybe() {
        let base = || song(1, "Song", "Artist", 200.0);
        let cases = [
            (
                song(2, "Song", "Artist", 207.0),
                Reason::LengthsDiffer { seconds: 7 },
            ),
            (song(2, "Song", "Artist", 0.0), Reason::LengthUnknown),
            (song(2, "Song", "", 201.0), Reason::ArtistMissing),
            (
                song(2, "Song (Explicit)", "Artist", 200.0),
                Reason::OtherEdition,
            ),
            (
                song(2, "Song - 2011 Remaster", "Artist", 200.0),
                Reason::OtherEdition,
            ),
        ];
        for (b, why) in cases {
            assert_eq!(two(base(), b.clone(), Unknown), Some((Maybe, why)), "{b:?}");
        }
        assert_eq!(two(base(), song(2, "Song", "Artist", 230.0), Unknown), None);
        assert_eq!(
            two(base(), song(2, "Song", "Someone", 200.0), Unknown),
            None
        );
        assert_eq!(two(base(), song(2, "Song", "", 0.0), Unknown), None);
    }

    #[test]
    fn albums_can_cast_doubt() {
        let on = |mut s: Song, album: &str| {
            s.album = Some(album.into());
            s
        };
        let two_of = |t: &str, a: &str, b: &str| {
            two(
                on(song(1, t, "Artist", 60.0), a),
                on(song(2, t, "Artist", 61.0), b),
                Unknown,
            )
        };
        assert_eq!(
            two_of("Intro", "First", "Second"),
            Some((Maybe, Reason::CommonTitle))
        );
        assert_eq!(
            two_of("Intro", "First", "First (Deluxe Edition)"),
            Some((Sure, Reason::SameNames))
        );
        assert_eq!(
            two_of("Song", "First", "Live at Home"),
            Some((Maybe, Reason::AlbumVersion))
        );
        // A single, and the album it ended up on.
        assert_eq!(
            two_of("Song", "Song", "First"),
            Some((Sure, Reason::SameNames))
        );
    }

    #[test]
    fn sound_settles_doubts_both_ways() {
        let base = || song(1, "Song", "Artist", 200.0);
        // A longer ending, but the same recording.
        assert_eq!(
            two(base(), song(2, "Song", "Artist", 207.0), Same),
            Some((Sure, Reason::SameSound))
        );
        assert_eq!(
            two(base(), song(2, "Song", "Artist", 207.0), Different),
            None
        );
        assert_eq!(
            two(base(), song(2, "Song", "Artist", 200.0), Different),
            Some((Maybe, Reason::SoundsDifferent))
        );
        // A clean version sounds nearly the same: never sure.
        assert_eq!(
            two(base(), song(2, "Song (Clean)", "Artist", 200.0), Same),
            Some((Maybe, Reason::OtherEdition))
        );
        // Named differently: found by sound, and only ever a maybe.
        let songs = [base(), song(2, "track 04", "", 200.0)];
        let g = find(&songs, &HashSet::new(), &[(2, 1)], |_, _| Same);
        assert_eq!(g[0].reason, Reason::SoundOnly);
        assert_eq!(g[0].certainty, Maybe);
    }

    #[test]
    fn the_same_link_or_file_is_sure_whatever_the_names() {
        let mut a = song(1, "Song", "Artist", 200.0);
        let mut b = song(2, "something else", "", 0.0);
        a.url = Some("https://www.youtube.com/watch?v=abcdefghijk".into());
        b.url = Some("https://music.youtube.com/watch?v=abcdefghijk".into());
        assert_eq!(
            two(a.clone(), b.clone(), Unknown),
            Some((Sure, Reason::SameLink))
        );
        b.url = None;
        a.file_path = Some("D:/Music/a.mp3".into());
        b.file_path = Some("d:\\music\\A.mp3".into());
        assert_eq!(two(a, b, Unknown), Some((Sure, Reason::SameFile)));
    }

    #[test]
    fn a_group_holds_only_songs_that_all_match() {
        let songs = [
            song(1, "Song", "A", 200.0),
            song(2, "Song", "A", 202.5),
            song(3, "Song", "A", 205.0),
            song(4, "Song", "A", 200.5),
        ];
        let g = run(&songs, Unknown);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].ids, vec![1, 2, 4]);
        // Said not to be the same: those two are never listed together.
        let g = find(&songs, &HashSet::from([(1, 2)]), &[], |_, _| Unknown);
        assert!(g
            .iter()
            .all(|g| !(g.ids.contains(&1) && g.ids.contains(&2))));
        assert_eq!(g[0].ids, vec![1, 4]);
    }
}
