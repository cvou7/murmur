//! The names a song may be filed under on the lyrics sites.
//!
//! An upload is often titled with more than the song's name: "2010 justin
//! bieber prod m8i" is "2010 Justin Bieber" everywhere else, and "bleood -
//! cinderella" on somebody else's account is bleood's "cinderella". These are
//! used for looking lyrics up only; the title the user sees never changes.
//!
//! An upload's length often isn't the release's (a longer intro, a cut end),
//! so it doesn't have to agree here: timed lyrics can be shifted. The title
//! and an artist have to, and so do the words that make it another version
//! ("slowed", "remix"). Where the title is only close, the length decides
//! after all.

use std::collections::BTreeSet;

use murmur_core::names::{self, compact, fold, MatchKey};

use crate::lrclib::Song;

/// The most names tried for a song.
const MAX_READINGS: usize = 3;
/// A title that's only close needs a length this near.
const RELEASE_TOLERANCE: f64 = 2.0;

/// Words that make a song another version of itself.
const VERSIONS: &[&str] = &[
    "remix",
    "rmx",
    "slowed",
    "slow",
    "sped",
    "spedup",
    "speed",
    "reverb",
    "nightcore",
    "daycore",
    "live",
    "acoustic",
    "unplugged",
    "instrumental",
    "inst",
    "karaoke",
    "acapella",
    "acappella",
    "cover",
    "demo",
    "edit",
    "mix",
    "vip",
    "flip",
    "bootleg",
    "mashup",
    "extended",
    "chopped",
    "screwed",
    "8d",
    "reimagined",
    "reprise",
    "snippet",
    "og",
    "v1",
    "v2",
    "v3",
    "v4",
];

/// Of those, the ones an album's name says about its songs.
const ALBUM_VERSIONS: &[&str] = &[
    "slowed",
    "sped",
    "reverb",
    "nightcore",
    "instrumental",
    "instrumentals",
    "karaoke",
    "live",
    "acoustic",
    "remixes",
];

/// Names many songs have, one artist's own included: the length has to agree.
const COMMON: &[&str] = &[
    "intro",
    "outro",
    "interlude",
    "skit",
    "freestyle",
    "untitled",
    "bonus",
    "bonustrack",
    "track",
    "demo",
    "snippet",
    "unknown",
    "id",
];

/// What uploaders write after a title that isn't part of it. Longest first.
const PROMO: &[&str] = &[
    "out now on all platforms",
    "now on all platforms",
    "out on all platforms",
    "on all platforms",
    "official music video",
    "download in description",
    "link in description",
    "download in desc",
    "official visualizer",
    "official audio",
    "official video",
    "free download",
    "link in desc",
    "now on spotify",
    "out on spotify",
    "music video",
    "link in bio",
    "dl in desc",
    "unreleased",
    "free d/l",
    "free dl",
    "out now",
    "leaked",
];

/// A song as it may be filed: its title without the extra bits, and who it's by.
#[derive(Debug, Clone)]
pub struct Name {
    pub song: Song,
    key: MatchKey,
    versions: BTreeSet<String>,
}

fn versions(s: &str) -> BTreeSet<String> {
    fold(&plain_letters(s))
        .split(' ')
        .filter(|w| VERSIONS.contains(w))
        .map(str::to_string)
        .collect()
}

/// Whether a word starts a credit that runs to the end ("prod m8i", "w/ X").
fn starts_credit(word: &str, next: Option<&str>) -> bool {
    let w = word.to_lowercase();
    let w = w.trim_start_matches(['*', '~', '|', '-', '/', '+']);
    matches!(
        w,
        "prod" | "prodby" | "w/" | "feat" | "feat." | "ft" | "ft." | "featuring"
    ) || ["prod.", "prod:", "prod@", "w/"]
        .iter()
        .any(|p| w.starts_with(p))
        || (w == "produced" && next.is_some_and(|n| n.eq_ignore_ascii_case("by")))
}

/// Whether what's in a pair of brackets says nothing about which song it is.
fn is_aside(inner: &str) -> bool {
    let inner = inner.trim();
    let mut words = inner.split_whitespace();
    let Some(first) = words.next() else {
        return true;
    };
    let lower = inner.to_lowercase();
    let year = inner.len() == 4 && inner.starts_with(['1', '2']) && inner.parse::<u16>().is_ok();
    year || starts_credit(first, words.next())
        || lower.starts_with("p. ")
        || lower.starts_with("with ")
        || PROMO.contains(&lower.trim_matches(|c: char| !c.is_alphanumeric()))
}

/// Letters picked for their looks ("𝚜𝚕𝚘𝚠𝚎𝚍") as the ones they stand for.
fn plain_letters(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    s.chars()
        .flat_map(|c| match c {
            '\u{1d400}'..='\u{1d7ff}' => c.nfkc().collect::<Vec<char>>(),
            c => vec![c],
        })
        .collect()
}

/// "<< BASiK >> x KiLLA V #tag" names the song between the arrows. The
/// brackets around them stay: the version may be in there.
fn between_arrows(title: &str) -> Option<String> {
    let (open, close) = (title.find("<<"), title.find(">>"));
    let (a, b) = (open?.min(close?), open?.max(close?));
    let name = title[a + 2..b].trim();
    if compact(name).is_empty() {
        return None;
    }
    let rest = title[..a].to_string() + &title[b + 2..];
    let brackets: Vec<&str> = names::bracket_groups(&rest)
        .into_iter()
        .map(|(_, whole)| whole)
        .collect();
    Some(format!("{name} {}", brackets.join(" ")))
}

/// Hashtags and "*@handles*" at the end go, unless they're all there is.
fn without_tags(title: &str) -> String {
    let mut t = title.trim_end();
    while let Some((before, last)) = t.rsplit_once(' ') {
        let tag = last.trim_start_matches('*');
        if !(tag.starts_with('#') || tag.starts_with('@')) || compact(before).is_empty() {
            break;
        }
        t = before.trim_end();
    }
    t.to_string()
}

/// The title without what uploaders add to it: producers, features, "free
/// dl", "out now", the year, video words and invisible letters. Words that
/// make it another version stay. Never empty.
pub fn clean(title: &str) -> String {
    let seen: String = plain_letters(title)
        .chars()
        .filter_map(|c| match c {
            '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{feff}'
            | '\u{ad}'
            | '\u{fe0f}' => None,
            // Letters that show as nothing, used as spaces.
            '\u{3164}' | '\u{115f}' | '\u{1160}' | '\u{ffa0}' => Some(' '),
            c => Some(c),
        })
        .collect();
    let seen = between_arrows(&seen).unwrap_or(seen);
    let mut t = seen.clone();
    for (inner, whole) in names::bracket_groups(&seen) {
        if is_aside(inner) {
            t = t.replacen(whole, " ", 1);
        }
    }
    let mut t = without_tags(&without_credit(&names::strip_video_words(&t)));
    // "*FREE DL*", "| OUT NOW!!"
    let marks = |c: char| c.is_whitespace() || "*~|-–—•/!".contains(c);
    'promo: loop {
        let end = t.trim_end_matches(marks);
        for p in PROMO {
            // Promo words are ASCII, so the cut is between letters.
            let Some(at) = end
                .len()
                .checked_sub(p.len())
                .filter(|&at| end.is_char_boundary(at))
            else {
                continue;
            };
            let before = &end[..at];
            if end[at..].eq_ignore_ascii_case(p)
                && !before.ends_with(char::is_alphanumeric)
                && !compact(before).is_empty()
            {
                t = before.trim_end_matches(marks).to_string();
                continue 'promo;
            }
        }
        break;
    }
    match compact(&t).is_empty() {
        true => names::tidy(&seen),
        false => names::tidy(&t),
    }
}

/// Cuts a credit written without brackets, up to the next bracket: what's in
/// there may be the version ("song prod. x (slowed)").
fn without_credit(title: &str) -> String {
    let words: Vec<&str> = title.split(' ').collect();
    let mut at = 0;
    for (i, w) in words.iter().enumerate() {
        if starts_credit(w, words.get(i + 1).copied()) && !compact(&title[..at]).is_empty() {
            let rest = title[at..]
                .find(['(', '['])
                .map_or("", |j| &title[at + j..]);
            return names::tidy(&format!("{} {rest}", title[..at].trim_end()));
        }
        at += w.len() + 1;
    }
    title.to_string()
}

/// "syxxru/lucy bedroque" as the sites write several artists.
fn listed(artist: &str) -> String {
    artist
        .replace(" / ", ", ")
        .replace('/', ", ")
        .replace(" x ", ", ")
}

impl Name {
    fn new(title: String, artist: Option<String>, duration: Option<f64>, whole: &str) -> Name {
        let song = Song {
            title,
            artist,
            duration,
        };
        Name {
            key: song.key(),
            song,
            versions: versions(whole),
        }
    }

    /// A release found on a music site, for the upload `of` it.
    pub fn of_release(title: &str, artist: &str, of: &Song) -> Name {
        Name::new(clean(title), Some(artist.into()), of.duration, title)
    }

    /// Whether `other` finds everything this one would.
    pub fn same_as(&self, other: &Name) -> bool {
        self.key.title == other.key.title
            && self
                .key
                .artists
                .iter()
                .all(|a| other.key.artists.contains(a))
    }

    /// How far the lengths are apart, for choosing among entries that fit.
    pub fn off(&self, duration: Option<f64>) -> f64 {
        match (self.key.duration, duration) {
            (Some(a), Some(b)) => (a - b).abs(),
            _ => f64::MAX,
        }
    }

    fn same_version(&self, title: &str, album: Option<&str>) -> bool {
        let theirs = versions(title);
        // Words the upload's own name has may be missing from the title only
        // when they're in the title both agree on, so the sets are compared.
        self.versions == theirs
            && album.is_none_or(|a| {
                fold(a)
                    .split(' ')
                    .all(|w| !ALBUM_VERSIONS.contains(&w) || self.versions.contains(w))
            })
    }

    /// By the same artist. Being on it together is enough only when the
    /// lengths agree: else a guest's own song could pass for someone's.
    fn by_them(&self, key: &MatchKey) -> bool {
        let (ours, theirs) = (&self.key.artists, &key.artists);
        let lead = |a: &[String], b: &[String]| a.first().is_some_and(|a| b.contains(a));
        match self.off(key.duration) <= names::LENGTH_TOLERANCE {
            true => ours.iter().any(|a| theirs.contains(a)),
            false => lead(ours, theirs) && lead(theirs, ours),
        }
    }

    /// Whether an entry is this song: the same title, one of its artists and
    /// the same version, whatever its length. A name many songs have needs
    /// the length too.
    pub fn fits(
        &self,
        title: &str,
        artist: &str,
        album: Option<&str>,
        length: Option<f64>,
    ) -> bool {
        let key = MatchKey::new(&clean(title), Some(artist), length);
        let common = COMMON.contains(&key.title.as_str()) || key.title.chars().count() < 3;
        !key.title.is_empty()
            && key.title == self.key.title
            && self.by_them(&key)
            && self.same_version(title, album)
            && (!common || self.off(length) <= names::LENGTH_TOLERANCE)
    }

    /// Whether a release by the same artist, as long as this upload, has
    /// almost this name: one holds the other ("mad", "urr mad"), or they
    /// differ by a letter or two ("loove3 foolish").
    pub fn near(
        &self,
        title: &str,
        artist: &str,
        album: Option<&str>,
        length: Option<f64>,
    ) -> bool {
        let key = MatchKey::new(&clean(title), Some(artist), length);
        let numbers = |s: &str| -> Vec<String> {
            fold(s)
                .split(|c: char| !c.is_numeric())
                .filter(|n| !n.is_empty())
                .map(str::to_string)
                .collect()
        };
        if self.off(length) > RELEASE_TOLERANCE
            || !self.by_them(&key)
            || !self.same_version(title, album)
            || COMMON.contains(&self.key.title.as_str())
        {
            return false;
        }
        let (a, b) = (fold(&self.song.title), fold(&clean(title)));
        let (short, long) = if a.len() < b.len() {
            (&a, &b)
        } else {
            (&b, &a)
        };
        let holds =
            short.chars().count() >= 3 && format!(" {long} ").contains(&format!(" {short} "));
        let most = self
            .key
            .title
            .chars()
            .count()
            .max(key.title.chars().count());
        let close = most >= 5 && letters_apart(&self.key.title, &key.title) * 5 <= most;
        holds || (close && numbers(&a) == numbers(&b))
    }

    /// Whether the upload's title is nothing but this artist and song, in
    /// either order and with nothing between them ("lucy bedroque pinterest").
    pub fn spells(&self, title: &str, artist: &str, album: Option<&str>) -> bool {
        let (t, a) = (compact(&clean(title)), compact(artist));
        let whole = compact(&self.song.title);
        t.chars().count() >= 3
            && !a.is_empty()
            && (whole == format!("{a}{t}") || whole == format!("{t}{a}"))
            && self.same_version(title, album)
    }
}

/// How many letters have to change to get from one to the other.
fn letters_apart(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (corner + usize::from(x != *y))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            corner = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row[b.len()]
}

/// The names to look a song up by, likeliest first. The first is always the
/// cleaned title by the song's own artist.
pub fn readings(song: &Song) -> Vec<Name> {
    let title = clean(&song.title);
    let own = song.artist.as_deref().map(listed);
    let new = |t: String, a: Option<String>| Name::new(t, a, song.duration, &song.title);
    let mut all = Vec::new();
    if let Some((left, right)) = names::split_dash(&title) {
        let mine = own.as_deref().map(names::artist_keys).unwrap_or_default();
        let has = |s: &str| names::artist_keys(s).iter().any(|k| mine.contains(k));
        if has(&left) {
            return vec![new(right, own)];
        }
        all.push(new(title.clone(), own));
        // Somebody else's account: the title says who it's by.
        all.push(new(right.clone(), Some(listed(&left))));
        all.push(new(left, Some(listed(&right))));
    } else {
        all.push(new(title, own));
    }
    all.truncate(MAX_READINGS);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, artist: &str, d: f64) -> Song {
        Song {
            title: title.into(),
            artist: Some(artist.into()),
            duration: Some(d),
        }
    }

    #[test]
    fn extra_bits_go_and_versions_stay() {
        for (input, out) in [
            ("2010 justin bieber prod m8i", "2010 justin bieber"),
            ("AUSTIN REAVES PROD YK JAYYSOUL", "AUSTIN REAVES"),
            ("song prod.m8i", "song"),
            ("song (prod. m8i) [free dl]", "song"),
            ("song [p. m8i]", "song"),
            ("song produced by m8i", "song"),
            ("song prod. m8i (slowed)", "song (slowed)"),
            ("vietnam w/ xannaholik", "vietnam"),
            ("song *FREE DL*", "song"),
            ("song | OUT NOW!!", "song"),
            ("song - out now on all platforms", "song"),
            ("tonevox (2024)", "tonevox"),
            ("song (unreleased)", "song"),
            ("song (remix)", "song (remix)"),
            (
                "lucy bedroque \u{200e}\u{200e} \u{200e} pinterest",
                "lucy bedroque pinterest",
            ),
            ("<< BASiK >> x KiLLA V #101 *@kaystrueno*", "BASiK"),
            ("(NOW ON SPOTIFY) >> spaced << #tag", "spaced"),
            ("GMS #MAPLE", "GMS"),
            ("#lust #greed anthem", "#lust #greed anthem"),
            ("#sloth", "#sloth"),
            ("𝚝𝚎𝚕𝚕 𝚑𝚊", "tell ha"),
            // Nothing before it, or part of a word: it's the name.
            ("prod. by me", "prod. by me"),
            ("Out Now", "Out Now"),
            ("Prodigy", "Prodigy"),
            ("my product", "my product"),
            ("blackout now", "blackout now"),
            ("1999", "1999"),
            ("最終列車は25時", "最終列車は25時"),
        ] {
            assert_eq!(clean(input), out, "{input}");
        }
    }

    #[test]
    fn length_does_not_have_to_agree_but_names_and_versions_do() {
        let n = &readings(&song("2010 justin bieber prod m8i", "Lucy Bedroque", 130.0))[0];
        assert!(n.fits(
            "2010 Justin Bieber",
            "Lucy Bedroque",
            Some("Unmusique"),
            Some(112.0)
        ));
        assert!(n.fits("2010 Justin Bieber (prod. m8i)", "lucybedroque", None, None));
        assert!(!n.fits("2010 Justin Bieber", "Justin Bieber", None, Some(130.0)));
        assert!(!n.fits(
            "2010 Justin Bieber (Sped Up)",
            "Lucy Bedroque",
            None,
            Some(130.0)
        ));
        assert!(!n.fits(
            "2010 Justin Bieber prod m8i slowed",
            "Lucy Bedroque",
            None,
            Some(130.0)
        ));
        assert!(!n.fits(
            "2010 Justin Bieber",
            "Lucy Bedroque",
            Some("Unmusique (Slowed)"),
            None
        ));
        // Somebody's song with them as a guest isn't theirs, unless it's as long.
        let tragic = &readings(&song("tragic", "AFFLICTED", 122.0))[0];
        assert!(!tragic.fits("tragic", "crusey, Afflicted", None, Some(127.0)));
        assert!(tragic.fits("tragic", "crusey, Afflicted", None, Some(122.5)));
        // The other way round: the upload is the slowed one.
        let slow = &readings(&song("song prod x slowed + reverb", "A", 200.0))[0];
        assert!(!slow.fits("song", "A", None, Some(200.0)));
        let arrows = &readings(&song("<< bandz >> *𝚜𝚕𝚘𝚠𝚎𝚍 + 𝚛𝚎𝚟𝚎𝚛𝚋*", "A", 82.0))[0];
        assert!(!arrows.fits("bandz", "A", None, Some(82.0)));
        let live = &readings(&song("Live Forever", "A", 200.0))[0];
        assert!(live.fits("Live Forever", "A", None, Some(260.0)));
    }

    #[test]
    fn names_many_songs_have_need_the_length() {
        let n = &readings(&song("intro (prod. x)", "A", 60.0))[0];
        assert!(n.fits("Intro", "A", None, Some(61.0)));
        assert!(!n.fits("Intro", "A", None, Some(90.0)));
        assert!(!n.fits("Intro", "A", None, None));
    }

    #[test]
    fn a_repost_is_read_as_artist_and_title() {
        let r = readings(&song("bleood - i swear prod zatru", "InhalingCancer", 99.0));
        assert_eq!(r.len(), 3);
        assert!(r[1].fits("i swear", "bleood", None, Some(120.0)));
        assert!(!r[1].fits("i swear", "Somebody", None, Some(99.0)));
        assert!(r[2].fits("bleood", "i swear", None, None));
        let r = readings(&song("syxxru/lucy bedroque - superstar (2023)", "x", 49.0));
        assert_eq!(r[1].song.artist.as_deref(), Some("syxxru, lucy bedroque"));
        // Their own account: only that.
        let r = readings(&song("Lucy Bedroque - Hot Boy", "lucybedroque", 108.0));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].song.title, "Hot Boy");
    }

    #[test]
    fn a_release_with_almost_the_name_needs_the_length() {
        let mad = &readings(&song("Mad", "Lucy Bedroque", 173.0))[0];
        assert!(mad.near("urr mad", "Lucy Bedroque", None, Some(172.0)));
        assert!(!mad.near("urr mad", "Lucy Bedroque", None, Some(180.0)));
        assert!(!mad.near("urr mad", "Lucy Bedroque", None, None));
        assert!(!mad.near("madness", "Lucy Bedroque", None, Some(173.0)));
        let two = &readings(&song("capsule half 2", "A", 100.0))[0];
        assert!(!two.near("capsule half 1", "A", None, Some(100.0)));
        assert!(two.near("capsul half 2", "A", None, Some(100.0)));
    }

    #[test]
    fn a_title_that_spells_artist_and_song() {
        let n = &readings(&song("lucy bedroque \u{200e} pinterest", "ivvys", 103.0))[0];
        assert!(n.spells("Pinterest", "Lucy Bedroque", None));
        assert!(!n.spells("Pinterest 2", "Lucy Bedroque", None));
        assert!(!n.spells("Pinterest", "Lucy", None));
    }
}
