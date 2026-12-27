//! Which upload on YouTube Music is a song's official music video.
//!
//! Only an upload YouTube Music itself calls an official music video counts,
//! with the song's title and one of its artists, and by the song's own artist
//! page when the song's link names one. Anything less would be a guess, and a
//! guess is never offered.

use murmur_core::names::{tidy, MatchKey};
use murmur_core::ytmusic::{find, first, id_ok, line, pages, runs, text};
use serde_json::Value;

/// A video may be this much shorter than its song (an early fade)...
const SHORTER: f64 = 20.0;
/// ...or this much longer (an intro, talking, an outro).
const LONGER: f64 = 240.0;
const OFFICIAL: &str = "MUSIC_VIDEO_TYPE_OMV";

/// The song a video is wanted for.
#[derive(Debug, Clone, Default)]
pub struct Song {
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    /// Its artist pages on YouTube Music, when its link says.
    pub pages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct Upload {
    video_id: String,
    title: String,
    artists: Vec<String>,
    pages: Vec<String>,
    duration: Option<f64>,
    views: f64,
}

/// "1.8B views" as a number; 0 when there is none.
fn views(rs: &[Value]) -> f64 {
    let Some(n) = rs.iter().find_map(|r| text(r).strip_suffix(" views")) else {
        return 0.0;
    };
    let (n, scale) = match n.chars().last() {
        Some('K') => (&n[..n.len() - 1], 1e3),
        Some('M') => (&n[..n.len() - 1], 1e6),
        Some('B') => (&n[..n.len() - 1], 1e9),
        _ => (n, 1.0),
    };
    n.replace(',', "").parse::<f64>().map_or(0.0, |v| v * scale)
}

fn official(v: &Value) -> bool {
    first(v, "musicVideoType").and_then(Value::as_str) == Some(OFFICIAL)
}

fn upload(id: &str, title: &[Value], by: &[Value]) -> Upload {
    let (artists, _, duration) = line(by);
    Upload {
        video_id: id.to_string(),
        title: tidy(&title.iter().map(text).collect::<String>()),
        artists,
        pages: pages(by),
        duration,
        views: views(by),
    }
}

/// The official music videos in a search's answer: the top result's card
/// and the rows below it.
fn uploads(v: &Value) -> Vec<Upload> {
    let mut out = Vec::new();
    let mut cards = Vec::new();
    find(v, "musicCardShelfRenderer", &mut cards);
    for card in cards {
        let Some(title) = card.get("title") else {
            continue;
        };
        let id = first(title, "videoId").and_then(Value::as_str);
        if let Some(id) = id.filter(|i| id_ok(i) && official(title)) {
            out.push(upload(id, runs(Some(title)), runs(card.get("subtitle"))));
        }
    }
    let mut rows = Vec::new();
    find(v, "musicResponsiveListItemRenderer", &mut rows);
    for row in rows {
        let column = |i: usize| {
            runs(
                row.get("flexColumns")
                    .and_then(|c| c.get(i))
                    .and_then(|c| c.get("musicResponsiveListItemFlexColumnRenderer"))
                    .and_then(|c| c.get("text")),
            )
        };
        let id = row
            .get("playlistItemData")
            .and_then(|d| d.get("videoId"))
            .and_then(Value::as_str);
        if let Some(id) = id.filter(|i| id_ok(i) && official(row)) {
            out.push(upload(id, column(0), column(1)));
        }
    }
    out
}

/// Whether the search answered at all. Asked too much, the site says "No
/// results" for songs it has: that is no answer, not "no video".
pub fn answered(v: &Value) -> bool {
    first(v, "musicResponsiveListItemRenderer").is_some()
        || first(v, "musicCardShelfRenderer").is_some()
}

/// A still picture or words over one, though filed as a video.
fn not_a_video(title: &str) -> bool {
    let t = title.to_lowercase();
    ["audio", "lyric", "visualizer", "visualiser"]
        .iter()
        .any(|w| t.contains(w))
}

fn fits(song: &Song, want: &MatchKey, u: &Upload) -> bool {
    let key = MatchKey::new(&u.title, Some(&u.artists.join(", ")), None);
    if key.title != want.title || not_a_video(&u.title) {
        return false;
    }
    if !want.artists.iter().any(|a| key.artists.contains(a)) {
        return false;
    }
    if !song.pages.is_empty() && !u.pages.iter().any(|p| song.pages.contains(p)) {
        return false;
    }
    match (song.duration, u.duration) {
        (Some(s), Some(v)) => v >= s - SHORTER && v <= s + LONGER,
        _ => true,
    }
}

/// The uploads in a search's results that may be the song's video, the
/// likeliest first: one that calls itself a video, then the most watched.
/// Each is still checked against its real title (see [`genuine`]).
pub fn candidates(v: &Value, song: &Song) -> Vec<String> {
    let want = MatchKey::new(&song.title, song.artist.as_deref(), None);
    if want.title.is_empty() || want.artists.is_empty() {
        return Vec::new();
    }
    let named = |u: &Upload| u.title.to_lowercase().contains("video");
    let mut all: Vec<Upload> = uploads(v)
        .into_iter()
        .filter(|u| fits(song, &want, u))
        .collect();
    all.sort_by(|a, b| named(b).cmp(&named(a)).then(b.views.total_cmp(&a.views)));
    let mut ids: Vec<String> = Vec::new();
    for u in all {
        if !ids.contains(&u.video_id) {
            ids.push(u.video_id);
        }
    }
    ids
}

/// Words in a real title that say the upload is something else than the
/// song's video, unless the song's own title has them.
const OTHER: &[&str] = &[
    "lyric",
    "lyrics",
    "audio",
    "visualizer",
    "visualiser",
    "live",
    "cover",
    "remix",
    "instrumental",
    "karaoke",
    "slowed",
    "sped",
    "reaction",
    "teaser",
    "trailer",
    "behind",
];

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether the upload's real YouTube title and channel bear it out. YouTube
/// Music files some lyric videos and fans' uploads under the artist as
/// official videos, and drops "(Lyrics)" from their titles.
pub fn genuine(title: &str, channel: &str, song: &Song) -> bool {
    let own = words(&song.title);
    let said = words(title);
    if said
        .iter()
        .any(|w| OTHER.contains(&w.as_str()) && !own.contains(w))
    {
        return false;
    }
    // The artist's own channel ("MGMTVEVO")...
    let squash = |s: &str| words(s).concat();
    let channel = squash(channel);
    let want = MatchKey::new(&song.title, song.artist.as_deref(), None);
    let by_artist = want
        .artists
        .iter()
        .map(|a| squash(a))
        .any(|a| !a.is_empty() && channel.contains(&a));
    // ...or a label's, saying it's the official video.
    let has = |w: &str| said.iter().any(|x| x == w);
    by_artist || (has("official") && (has("video") || has("mv")))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    fn artist(name: &str, page: &str) -> Value {
        json!({ "text": name, "navigationEndpoint": { "browseEndpoint": {
            "browseId": page, "pageType": "MUSIC_PAGE_TYPE_ARTIST" } } })
    }

    fn watch(id: &str, kind: &str) -> Value {
        json!({ "watchEndpoint": { "videoId": id, "watchEndpointMusicSupportedConfigs": {
            "watchEndpointMusicConfig": { "musicVideoType": kind } } } })
    }

    /// A row as the search answers it.
    pub(crate) fn row(id: &str, title: &str, kind: &str, by: &str, page: &str, len: &str) -> Value {
        let column = |runs: Value| json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": runs } } });
        json!({ "musicResponsiveListItemRenderer": {
            "playlistItemData": { "videoId": id },
            "overlay": { "navigationEndpoint": watch(id, kind) },
            "flexColumns": [
                column(json!([{ "text": title }])),
                column(json!([{ "text": "Video" }, { "text": " • " }, artist(by, page),
                    { "text": " • " }, { "text": "5M views" }, { "text": " • " }, { "text": len }])),
            ],
        }})
    }

    fn song() -> Song {
        Song {
            title: "Moon".into(),
            artist: Some("Otuka".into()),
            duration: Some(200.0),
            pages: vec!["UCotuka".into()],
        }
    }

    fn found(rows: Vec<Value>) -> Option<String> {
        candidates(&json!({ "contents": rows }), &song())
            .into_iter()
            .next()
    }

    const OMV: &str = "MUSIC_VIDEO_TYPE_OMV";

    #[test]
    fn only_the_official_video_of_that_song_counts() {
        let ok = |id: &str, title: &str| row(id, title, OMV, "Otuka", "UCotuka", "3:40");
        assert_eq!(
            found(vec![ok("aaaaaaaaaaa", "Moon (Official Video)")]).as_deref(),
            Some("aaaaaaaaaaa")
        );
        for wrong in [
            // Someone's own upload.
            row(
                "b",
                "Moon",
                "MUSIC_VIDEO_TYPE_UGC",
                "Otuka",
                "UCotuka",
                "3:20",
            ),
            row(
                "bbbbbbbbbbb",
                "Moon",
                "MUSIC_VIDEO_TYPE_UGC",
                "Otuka",
                "UCotuka",
                "3:20",
            ),
            // The song itself.
            row(
                "ccccccccccc",
                "Moon",
                "MUSIC_VIDEO_TYPE_ATV",
                "Otuka",
                "UCotuka",
                "3:20",
            ),
            // Not a video to watch.
            ok("ddddddddddd", "Moon (Official Audio)"),
            ok("eeeeeeeeeee", "Moon (Lyric Video)"),
            // Another version, or another song.
            ok("fffffffffff", "Moon (Live)"),
            ok("ggggggggggg", "Sun"),
            // Another artist, or another of the same name.
            row("hhhhhhhhhhh", "Moon", OMV, "Someone", "UCsomeone", "3:20"),
            row("iiiiiiiiiii", "Moon", OMV, "Otuka", "UCother", "3:20"),
            // Far too long to be this song.
            row("jjjjjjjjjjj", "Moon", OMV, "Otuka", "UCotuka", "12:00"),
        ] {
            assert_eq!(found(vec![wrong.clone()]), None, "{wrong}");
        }
    }

    #[test]
    fn a_song_with_no_artist_page_goes_by_the_name() {
        let v =
            json!({ "contents": [row("aaaaaaaaaaa", "Moon", OMV, "Otuka", "UCother", "3:20")] });
        let mut s = song();
        s.pages.clear();
        assert_eq!(
            candidates(&v, &s).first().map(String::as_str),
            Some("aaaaaaaaaaa")
        );
        s.artist = None;
        assert!(candidates(&v, &s).is_empty(), "no artist, no match");
    }

    #[test]
    fn the_top_results_card_is_read_and_a_video_by_name_goes_first() {
        let card = json!({ "musicCardShelfRenderer": {
            "title": { "runs": [{ "text": "Moon (Official Video)",
                "navigationEndpoint": watch("kkkkkkkkkkk", OMV) }] },
            "subtitle": { "runs": [{ "text": "Video" }, { "text": " • " }, artist("Otuka", "UCotuka"),
                { "text": " • " }, { "text": "1K views" }, { "text": " • " }, { "text": "3:30" }] },
        }});
        let v = json!({ "contents": [card, row("aaaaaaaaaaa", "Moon", OMV, "Otuka", "UCotuka", "3:20")] });
        assert!(answered(&v));
        assert_eq!(candidates(&v, &song()), ["kkkkkkkkkkk", "aaaaaaaaaaa"]);
        assert!(!answered(&json!({ "contents": [] })));
    }

    #[test]
    fn the_real_title_has_the_last_word() {
        let s = song();
        // As YouTube answers for real uploads.
        assert!(genuine("Otuka - Moon (Official Video)", "OtukaVEVO", &s));
        assert!(genuine("Moon", "Otuka", &s));
        assert!(genuine("Moon [Official Music Video]", "Some Label", &s));
        for (title, channel) in [
            ("Otuka - Moon (Official Lyric Video)", "Otuka"),
            ("Otuka - Moon (Lyrics)", "7clouds"),
            ("Otuka - Moon", "A fan"),
            ("Otuka - Moon (Official Audio)", "Otuka"),
            ("Otuka - Moon (Live)", "Otuka"),
        ] {
            assert!(!genuine(title, channel, &s), "{title}");
        }
        // A word of the song's own name is no mark against it.
        let s = Song {
            title: "Live Wire".into(),
            ..s
        };
        assert!(genuine("Otuka - Live Wire (Official Video)", "Otuka", &s));
    }
}
