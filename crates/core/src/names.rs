//! Song names: cleaning up what the sites give, and telling whether two songs
//! are the same by their names.
//!
//! Shared by downloads (cleaning a download's title and artists), the library
//! scan and search (matching songs), so every module reads names the same way.
//!
//! The rules are careful on purpose. A name is never split on commas or "&"
//! ("Tyler, the Creator" is one artist): artists come from the site's own list.
//! Words that mark a version ("Remix", "Live", "Sped Up") are never removed,
//! only words that describe the video. A change Murmur isn't sure about is a
//! suggestion for the user, never applied on its own.

use serde::{Deserialize, Serialize};

/// How the app shows several artists.
pub const ARTIST_JOIN: &str = ", ";
/// How several artists are written into a file: MusicBee reads "; " as a list.
pub const FILE_ARTIST_JOIN: &str = "; ";

/// A song's title and artists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Names {
    pub title: String,
    pub artists: Vec<String>,
}

impl Names {
    /// The artists as the app shows them, or `None` when there are none.
    pub fn artist(&self) -> Option<String> {
        (!self.artists.is_empty()).then(|| self.artists.join(ARTIST_JOIN))
    }

    /// The artists as they're written into a file's tags.
    pub fn file_artist(&self) -> Option<String> {
        (!self.artists.is_empty()).then(|| self.artists.join(FILE_ARTIST_JOIN))
    }
}

/// What a site says about a song, as yt-dlp reports it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SourceNames {
    /// The upload's title.
    pub title: String,
    /// The song's own title, when the site has music data (YouTube Music).
    pub track: Option<String>,
    /// The site's list of artists (yt-dlp's `artists`, or its `artist`).
    pub artists: Vec<String>,
    /// The account that uploaded it.
    pub uploader: Option<String>,
}

/// The result of cleaning a download's names.
#[derive(Debug, Clone, PartialEq)]
pub struct Cleanup {
    /// What the song is saved as.
    pub names: Names,
    /// A change Murmur isn't sure about, for the user to apply or dismiss.
    pub suggestion: Option<Names>,
}

/// Cleans a download's title and artists.
pub fn clean(src: &SourceNames) -> Cleanup {
    let site_artists = dedupe(
        src.artists
            .iter()
            .map(|a| tidy(a))
            .filter(|a| !a.is_empty())
            .collect(),
    );
    let uploader = src
        .uploader
        .as_deref()
        .map(uploader_name)
        .filter(|u| !u.is_empty());

    // The site's own song title is already the song: only tidy it.
    if let Some(track) = src
        .track
        .as_deref()
        .map(strip_video_words)
        .filter(|t| !t.is_empty())
    {
        let artists = if site_artists.is_empty() {
            uploader.into_iter().collect()
        } else {
            site_artists
        };
        return Cleanup {
            names: with_features(track, artists),
            suggestion: None,
        };
    }

    let title = strip_video_words(&src.title);
    let title = if title.is_empty() {
        tidy(&src.title)
    } else {
        title
    };
    let fallback_artists: Vec<String> = if site_artists.is_empty() {
        uploader.clone().into_iter().collect()
    } else {
        site_artists.clone()
    };

    if let Some((left, right)) = split_dash(&title) {
        let (left_main, left_feat) = split_feature(&left);
        let left_key = compact(&left_main);
        let known = |name: &str| !left_key.is_empty() && compact(name) == left_key;
        let joined_site = compact(&site_artists.join(" "));
        let matches_site = site_artists.iter().any(|a| known(a))
            || (!joined_site.is_empty() && joined_site == left_key);
        let matches_uploader = uploader.as_deref().is_some_and(known);
        let mut song = right;
        if let Some(f) = &left_feat {
            if !has_feature(&song) {
                song = format!("{song} (feat. {f})");
            }
        }
        let split = with_features(song, vec![left_main.clone()]);
        if matches_site || matches_uploader {
            // Keep the site's list when it named the same artists.
            let names = if matches_site && !site_artists.is_empty() && left_feat.is_none() {
                with_features(split.title, site_artists)
            } else {
                split
            };
            return Cleanup {
                names,
                suggestion: None,
            };
        }
        let names = with_features(title, fallback_artists);
        let suggestion = (split != names).then_some(split);
        return Cleanup { names, suggestion };
    }

    Cleanup {
        names: with_features(title, fallback_artists),
        suggestion: None,
    }
}

/// Adds featured artists named in the title to the artists, once.
fn with_features(title: String, artists: Vec<String>) -> Names {
    let mut artists = dedupe(artists);
    if let Some(feat) = feature_of(&title) {
        let fk = compact(&feat);
        // Already listed, whole or (for "A & B") in parts.
        let listed = artists.iter().any(|a| {
            let ak = compact(a);
            !ak.is_empty() && (ak == fk || fk.contains(&ak))
        });
        if !listed && !fk.is_empty() {
            artists.push(feat);
        }
    }
    Names { title, artists }
}

/// Drops repeated artists (ignoring case and punctuation), keeping the first.
pub fn dedupe(artists: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    artists
        .into_iter()
        .filter(|a| {
            let k = compact(a);
            !k.is_empty() && seen.insert(k)
        })
        .collect()
}

/// An uploader's name as an artist: without " - Topic" and a "VEVO" suffix.
fn uploader_name(u: &str) -> String {
    let u = tidy(u);
    let u = u.strip_suffix(" - Topic").unwrap_or(&u);
    let u = u
        .strip_suffix("VEVO")
        .or_else(|| u.strip_suffix("Vevo"))
        .or_else(|| u.strip_suffix("vevo"))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(u);
    u.trim().to_string()
}

/// Splits "Artist - Title" at the first dash surrounded by spaces.
pub fn split_dash(title: &str) -> Option<(String, String)> {
    for sep in [" - ", " – ", " — ", " -- "] {
        if let Some(i) = title.find(sep) {
            let (l, r) = (title[..i].trim(), title[i + sep.len()..].trim());
            if !l.is_empty() && !r.is_empty() {
                return Some((l.to_string(), r.to_string()));
            }
        }
    }
    None
}

pub const FEATURE_WORDS: &[&str] = &["feat.", "feat", "ft.", "ft", "featuring"];

/// Splits "A feat. B" into ("A", Some("B")) when there are no brackets.
fn split_feature(s: &str) -> (String, Option<String>) {
    // ASCII lowercasing keeps byte offsets the same as in `s`.
    let lower = s.to_ascii_lowercase();
    for w in FEATURE_WORDS {
        let pat = format!(" {w} ");
        if let Some(i) = lower.find(&pat) {
            let main = s[..i].trim().to_string();
            let feat = s[i + pat.len()..].trim().to_string();
            if !main.is_empty() && !feat.is_empty() {
                return (main, Some(feat));
            }
        }
    }
    (s.trim().to_string(), None)
}

fn has_feature(title: &str) -> bool {
    feature_of(title).is_some()
}

/// The featured artists named in a title: "(feat. X)", "[ft. X]" or " feat. X".
pub fn feature_of(title: &str) -> Option<String> {
    for (inner, _) in bracket_groups(title) {
        let lower = inner.to_ascii_lowercase();
        for w in FEATURE_WORDS {
            if let Some(rest) = lower.strip_prefix(&format!("{w} ")) {
                let start = inner.len() - rest.len();
                let f = inner[start..].trim();
                if !f.is_empty() {
                    return Some(f.to_string());
                }
            }
        }
    }
    let (_, f) = split_feature(title);
    f.map(|f| {
        // An unbracketed feature runs to the next bracket.
        f.split(['(', '[']).next().unwrap_or("").trim().to_string()
    })
    .filter(|f| !f.is_empty())
}

/// The bracketed parts of a text, as (inside, whole with brackets), in order.
pub fn bracket_groups(s: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let Some(off) = rest.find(['(', '[']) else {
            break;
        };
        let open_at = i + off;
        let close = if s[open_at..].starts_with('(') {
            ')'
        } else {
            ']'
        };
        match s[open_at + 1..].find(close) {
            Some(len) => {
                let inner = &s[open_at + 1..open_at + 1 + len];
                let whole = &s[open_at..open_at + 2 + len];
                out.push((inner, whole));
                i = open_at + 2 + len;
            }
            None => break,
        }
    }
    out
}

/// Words that only describe the video or upload, never the song's version.
const VIDEO_WORDS: &[&str] = &[
    "official",
    "officiel",
    "oficial",
    "video",
    "videoclip",
    "clip",
    "music",
    "audio",
    "lyric",
    "lyrics",
    "visualizer",
    "visualiser",
    "hd",
    "hq",
    "4k",
    "uhd",
    "1080p",
    "720p",
    "mv",
    "m",
    "v",
    "with",
    "full",
    "song",
    "color",
    "coded",
    "upload",
];

/// Whether a bracket's contents are only video words ("Official Music Video").
fn is_video_words(inner: &str) -> bool {
    if compact(inner) == "mv" {
        return true;
    }
    let words: Vec<String> = fold(inner).split_whitespace().map(str::to_string).collect();
    !words.is_empty()
        && words.iter().all(|w| VIDEO_WORDS.contains(&w.as_str()))
        // "(Music)" or "(Song)" alone could be part of a name.
        && words
            .iter()
            .any(|w| !matches!(w.as_str(), "music" | "song" | "with" | "full" | "m" | "v"))
}

/// Removes video words in brackets ("(Official Video)", "[HD]") and after a
/// final " | ", then tidies spaces. Versions ("(Remix)", "(Live)") stay.
pub fn strip_video_words(title: &str) -> String {
    let mut t = title.to_string();
    for (inner, whole) in bracket_groups(title) {
        if is_video_words(inner) {
            t = t.replacen(whole, " ", 1);
        }
    }
    if let Some(i) = t.rfind(" | ") {
        if is_video_words(&t[i + 3..]) {
            t.truncate(i);
        }
    }
    let t = tidy(&t);
    // A dash left dangling at the end ("Song -").
    t.trim_end_matches([' ', '-', '–', '—', '|'])
        .trim()
        .to_string()
}

/// Trims and collapses runs of spaces.
pub fn tidy(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lowercase words for comparing names: full-width letters become plain ones,
/// "&" becomes "and", and punctuation becomes spaces.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        // Full-width forms (U+FF01..U+FF5E), as Windows file names use them.
        let c = match c as u32 {
            0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        };
        if c == '&' {
            out.push_str(" and ");
        } else if c == '\'' || c == '’' || c == '‘' {
            // "Don't" and "Dont" are the same word.
        } else if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else {
            out.push(' ');
        }
    }
    tidy(&out)
}

/// A name with no spaces at all, for equality checks.
pub fn compact(s: &str) -> String {
    fold(s).replace(' ', "")
}

/// A title for matching: no video words, no "feat."/"prod." parts, folded.
pub fn title_key(title: &str) -> String {
    let mut t = strip_video_words(title);
    for (inner, whole) in bracket_groups(&t.clone()) {
        let lower = inner.to_ascii_lowercase();
        let credit = FEATURE_WORDS
            .iter()
            .chain(["prod.", "prod", "with", "produced by"].iter())
            .any(|w| lower.starts_with(&format!("{w} ")));
        if credit {
            t = t.replacen(whole, " ", 1);
        }
    }
    let (main, _) = split_feature(&t);
    let lower = main.to_ascii_lowercase();
    let main = match lower.find(" prod. ").or_else(|| lower.find(" prod ")) {
        Some(i) => main[..i].to_string(),
        None => main,
    };
    compact(&main)
}

/// The separate artists named in an artist line, for matching only (here a
/// blind split is fine: it only decides whether to suggest a match).
pub fn artist_keys(artist: &str) -> Vec<String> {
    let mut s = format!(" {} ", artist.to_lowercase());
    for sep in [
        ",",
        ";",
        "&",
        "/",
        " x ",
        " × ",
        " and ",
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        " featuring ",
        " with ",
        " vs. ",
        " vs ",
    ] {
        s = s.replace(sep, "\u{1}");
    }
    // Channel names: "ArtistVEVO", "Artist - Topic".
    let channel = |k: String| {
        let k = k.strip_suffix("topic").map(str::to_string).unwrap_or(k);
        k.strip_suffix("vevo").map(str::to_string).unwrap_or(k)
    };
    let mut keys: Vec<String> = s
        .split('\u{1}')
        .map(|p| channel(compact(p)))
        .filter(|k| !k.is_empty())
        .collect();
    let whole = channel(compact(artist));
    if !whole.is_empty() && !keys.contains(&whole) {
        keys.push(whole);
    }
    keys
}

/// The key a song is matched by: its title and artists. "Artist - Title"
/// uploads are read as the title when the artist part is the artist.
pub fn song_keys(title: &str, artist: Option<&str>) -> (String, Vec<String>) {
    let artists = artist.map(artist_keys).unwrap_or_default();
    let stripped = strip_video_words(title);
    if let Some((left, right)) = split_dash(&stripped) {
        let lk = artist_keys(&left);
        if artists.is_empty() || lk.iter().any(|k| artists.contains(k)) {
            let mut all = artists.clone();
            all.extend(lk.into_iter().filter(|k| !artists.contains(k)));
            return (title_key(&right), all);
        }
    }
    (title_key(title), artists)
}

/// Lengths closer than this are the same recording.
pub const LENGTH_TOLERANCE: f64 = 3.0;

/// A song as matching sees it.
#[derive(Debug, Clone)]
pub struct MatchKey {
    pub title: String,
    pub artists: Vec<String>,
    pub duration: Option<f64>,
}

impl MatchKey {
    pub fn new(title: &str, artist: Option<&str>, duration: Option<f64>) -> MatchKey {
        let (title, artists) = song_keys(title, artist);
        MatchKey {
            title,
            artists,
            duration: duration.filter(|d| d.is_finite() && *d > 0.0),
        }
    }

    /// Whether the two are probably the same song: the same title, a shared
    /// artist and lengths within [`LENGTH_TOLERANCE`]. With an artist missing
    /// on either side, both lengths must be known and agree.
    pub fn same_song(&self, other: &MatchKey) -> bool {
        if self.title.is_empty() || self.title != other.title {
            return false;
        }
        let lengths = match (self.duration, other.duration) {
            (Some(a), Some(b)) => Some((a - b).abs() <= LENGTH_TOLERANCE),
            _ => None,
        };
        if lengths == Some(false) {
            return false;
        }
        if self.artists.is_empty() || other.artists.is_empty() {
            return lengths == Some(true);
        }
        self.artists.iter().any(|a| other.artists.contains(a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(title: &str, artists: &[&str], uploader: Option<&str>) -> SourceNames {
        SourceNames {
            title: title.into(),
            track: None,
            artists: artists.iter().map(|s| s.to_string()).collect(),
            uploader: uploader.map(str::to_string),
        }
    }

    fn names(title: &str, artists: &[&str]) -> Names {
        Names {
            title: title.into(),
            artists: artists.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn video_words_go_versions_stay() {
        for (input, out) in [
            ("Song (Official Video)", "Song"),
            ("Song (Official Music Video) [HD]", "Song"),
            ("Song [Official Audio]", "Song"),
            ("Song (Lyrics)", "Song"),
            ("Song (Lyric Video)", "Song"),
            ("Song (Official Visualizer)", "Song"),
            ("Song (Audio)", "Song"),
            ("Song (HQ)", "Song"),
            ("Song [M/V]", "Song"),
            ("Song | Official Video", "Song"),
            ("Song (Remix)", "Song (Remix)"),
            ("Song (Live)", "Song (Live)"),
            ("Song (Sped Up)", "Song (Sped Up)"),
            ("Song (Official Remix)", "Song (Official Remix)"),
            ("Song (Acoustic) [Official Video]", "Song (Acoustic)"),
            ("Music", "Music"),
            ("Song (Music)", "Song (Music)"),
        ] {
            assert_eq!(strip_video_words(input), out, "{input}");
        }
        // Cleaning twice changes nothing more.
        assert_eq!(strip_video_words("Song (Remix)"), "Song (Remix)");
    }

    #[test]
    fn artist_dash_title_splits_when_the_uploader_is_the_artist() {
        let c = clean(&src(
            "Kendrick Lamar - Not Like Us (Official Video)",
            &[],
            Some("KendrickLamarVEVO"),
        ));
        assert_eq!(c.names, names("Not Like Us", &["Kendrick Lamar"]));
        assert_eq!(c.suggestion, None);

        let c = clean(&src("Artist - Song", &[], Some("Artist - Topic")));
        assert_eq!(c.names, names("Song", &["Artist"]));
    }

    #[test]
    fn artist_dash_title_splits_when_the_site_names_the_artist() {
        let c = clean(&src(
            "Daft Punk - One More Time",
            &["Daft Punk"],
            Some("Some Channel"),
        ));
        assert_eq!(c.names, names("One More Time", &["Daft Punk"]));
    }

    #[test]
    fn repost_is_a_suggestion_not_a_change() {
        // A SoundCloud repost takes the uploader as the artist.
        let c = clean(&src(
            "bleood (m4ri) - enamored with dread (prod. damian1k)",
            &[],
            Some("alpines 3"),
        ));
        assert_eq!(
            c.names,
            names(
                "bleood (m4ri) - enamored with dread (prod. damian1k)",
                &["alpines 3"]
            )
        );
        assert_eq!(
            c.suggestion,
            Some(names(
                "enamored with dread (prod. damian1k)",
                &["bleood (m4ri)"]
            ))
        );
    }

    #[test]
    fn features_stay_in_the_title_and_join_the_artists() {
        let c = clean(&src("Song (feat. Guest)", &["Main"], None));
        assert_eq!(c.names, names("Song (feat. Guest)", &["Main", "Guest"]));
        // Already listed by the site.
        let c = clean(&src("Song (feat. Guest)", &["Main", "Guest"], None));
        assert_eq!(c.names, names("Song (feat. Guest)", &["Main", "Guest"]));
        // "A feat. B - Song" moves the feature into the title.
        let c = clean(&src("Main ft. Guest - Song", &[], Some("Main")));
        assert_eq!(c.names, names("Song (feat. Guest)", &["Main", "Guest"]));
        // A list of features stays one name rather than being split blindly.
        let c = clean(&src("Song (feat. A & B)", &["Main"], None));
        assert_eq!(c.names, names("Song (feat. A & B)", &["Main", "A & B"]));
        let c = clean(&src("Song (feat. A & B)", &["Main", "A", "B"], None));
        assert_eq!(c.names.artists, vec!["Main", "A", "B"]);
    }

    #[test]
    fn repeated_artists_drop_and_names_never_split() {
        // `osquinn, quinn, quinn`.
        let c = clean(&src("Song", &["osquinn", "quinn", "quinn"], None));
        assert_eq!(c.names.artists, vec!["osquinn", "quinn"]);
        assert_eq!(c.names.artist().as_deref(), Some("osquinn, quinn"));
        assert_eq!(c.names.file_artist().as_deref(), Some("osquinn; quinn"));
        let c = clean(&src("Song", &["Tyler, the Creator"], None));
        assert_eq!(c.names.artists, vec!["Tyler, the Creator"]);
        let c = clean(&src("Song", &[], Some("Simon & Garfunkel")));
        assert_eq!(c.names.artists, vec!["Simon & Garfunkel"]);
    }

    #[test]
    fn site_track_title_is_trusted() {
        let c = clean(&SourceNames {
            title: "Other - Something (Official Video)".into(),
            track: Some("Real Title".into()),
            artists: vec!["Real Artist".into()],
            uploader: Some("Channel".into()),
        });
        assert_eq!(c.names, names("Real Title", &["Real Artist"]));
        assert_eq!(c.suggestion, None);
    }

    #[test]
    fn already_clean_names_stay_as_they_are() {
        let c = clean(&src("Song", &["Artist"], Some("Artist")));
        assert_eq!(c.names, names("Song", &["Artist"]));
        assert_eq!(c.suggestion, None);
    }

    #[test]
    fn fold_handles_full_width_and_punctuation() {
        assert_eq!(fold("What？ Don’t Stop：Now"), "what dont stop now");
        assert_eq!(compact("Simon & Garfunkel"), "simonandgarfunkel");
    }

    #[test]
    fn matching_ignores_video_words_and_credits_but_not_versions() {
        let local = MatchKey::new("Not Like Us", Some("Kendrick Lamar"), Some(274.0));
        let video = MatchKey::new(
            "Kendrick Lamar - Not Like Us (Official Video)",
            Some("KendrickLamarVEVO"),
            Some(275.5),
        );
        assert!(local.same_song(&video));
        let feat = MatchKey::new("Song (feat. Guest)", Some("Main; Guest"), Some(200.0));
        let plain = MatchKey::new("Song", Some("Main"), Some(201.0));
        assert!(feat.same_song(&plain));
        let prod = MatchKey::new("enamored with dread (prod. damian1k)", Some("bleood"), None);
        assert!(prod.same_song(&MatchKey::new("Enamored With Dread", Some("bleood"), None)));
        let remix = MatchKey::new("Song (Remix)", Some("Main"), Some(200.0));
        assert!(!remix.same_song(&plain));
        let long = MatchKey::new("Song", Some("Main"), Some(210.0));
        assert!(!long.same_song(&plain));
        let other = MatchKey::new("Song", Some("Someone Else"), Some(200.0));
        assert!(!other.same_song(&plain));
        // No artist on one side: lengths must agree.
        let nameless = MatchKey::new("Song", None, Some(200.5));
        assert!(nameless.same_song(&plain));
        assert!(!MatchKey::new("Song", None, None).same_song(&plain));
    }
}
