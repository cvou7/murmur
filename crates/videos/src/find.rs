//! Which upload is a song's official music video.
//!
//! First the uploads YouTube Music itself calls official music videos, with
//! the song's title and one of its artists. When none of those will do,
//! YouTube's own search, where only an upload on the artist's official
//! channel counts. Anything less would be a guess, and a guess is never
//! offered.

use murmur_core::names::{fold, tidy, MatchKey, LENGTH_TOLERANCE};
use murmur_core::ytmusic::{find, first, id_ok, line, pages, runs, seconds, text};
use serde_json::Value;

/// A video may be this much shorter than its song (an early fade), or be a
/// radio edit of it, down to `EDIT` of its length...
const SHORTER: f64 = 20.0;
const EDIT: f64 = 0.7;
/// ...or this much longer (an intro, talking, an outro).
const LONGER: f64 = 360.0;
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

fn length_fits(song: &Song, video: Option<f64>) -> bool {
    match (song.duration, video) {
        (Some(s), Some(v)) => v >= (s - SHORTER).min(s * EDIT) && v <= s + LONGER,
        _ => true,
    }
}

fn fits(song: &Song, want: &MatchKey, u: &Upload) -> bool {
    let key = MatchKey::new(&u.title, Some(&u.artists.join(", ")), None);
    if not_a_video(&u.title)
        || (key.title != want.title && !names_the_song(&u.title, &u.artists, song))
    {
        return false;
    }
    if !want.artists.iter().any(|a| key.artists.contains(a)) {
        return false;
    }
    // Another of the same name has another page. So may the artist: many have
    // one for their songs and one for their channel.
    if !song.pages.is_empty() && !u.pages.iter().any(|p| song.pages.contains(p)) {
        let same = matches!((song.duration, u.duration), (Some(s), Some(v)) if (s - v).abs() <= LENGTH_TOLERANCE);
        if !same {
            return false;
        }
    }
    length_fits(song, u.duration)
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
    "festival",
    "fes",
    "tour",
    "concert",
    "performance",
    "session",
    "sessions",
    "acoustic",
    "glastonbury",
    "loop",
    "hour",
];

/// The same, in writing that doesn't put spaces between words.
const OTHER_ANYWHERE: &[&str] = &["ライブ", "カラオケ", "歌ってみた", "弾いてみた", "концерт"];

fn words(s: &str) -> Vec<String> {
    fold(s).split_whitespace().map(str::to_string).collect()
}

/// Each of the song's artists, as words.
fn artists_of(song: &Song) -> Vec<Vec<String>> {
    let all = song.artist.as_deref().unwrap_or("");
    let mut out: Vec<Vec<String>> = Vec::new();
    for one in all.split([';', ',']) {
        out.push(words(one));
        if one.contains(" & ") || one.contains(" x ") {
            out.extend(one.split(" & ").flat_map(|a| a.split(" x ")).map(words));
        }
    }
    out.retain(|a| !a.is_empty());
    out
}

/// Whether `name`'s words stand in a row in `said`.
fn holds(said: &[String], name: &[String]) -> bool {
    said.windows(name.len()).any(|w| w == name)
}

/// Words that may stand beside a song's name in its video's title.
const BESIDE: &[&str] = &[
    "official",
    "music",
    "video",
    "mv",
    "m",
    "v",
    "the",
    "hd",
    "hq",
    "4k",
    "remaster",
    "remastered",
    "clip",
    "клип",
    "official4k",
];

/// Words that start a credit: a bracket with one, or the rest of the line.
const CREDITS: &[&str] = &[
    "prod", "produced", "dir", "directed", "shot", "created", "edit by", "feat", "ft",
];

/// Cyrillic as it's written in Latin letters.
fn latin(s: &str) -> String {
    const LETTERS: &str = "абвгдежзийклмнопрстуфхцчшщъыьэюя";
    const AS: [&str; 32] = [
        "a", "b", "v", "g", "d", "e", "zh", "z", "i", "y", "k", "l", "m", "n", "o", "p", "r", "s",
        "t", "u", "f", "kh", "ts", "ch", "sh", "shch", "", "y", "", "e", "yu", "ya",
    ];
    s.to_lowercase()
        .chars()
        .map(|c| {
            let c = if c == 'ё' { 'е' } else { c };
            match LETTERS.chars().position(|l| l == c) {
                Some(i) => AS[i].to_string(),
                None => c.to_string(),
            }
        })
        .collect()
}

fn credit(words: &[String]) -> bool {
    words.first().is_some_and(|w| CREDITS.contains(&w.as_str()))
}

/// Takes out the bracketed parts that only say it's a video or who made it.
/// Others ("(Remix)", "(Live)") are part of the name and stay.
fn without_asides(title: &str) -> String {
    let mut out = String::new();
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[', '（', '［']) {
        let after = &rest[open..];
        let mut chars = after.char_indices();
        chars.next();
        let Some((close, c)) = chars.find(|(_, c)| [')', ']', '）', '］'].contains(c)) else {
            break;
        };
        let inside = words(&after[..close]);
        let aside = credit(&inside) || inside.iter().all(|w| BESIDE.contains(&w.as_str()));
        out.push_str(&rest[..open]);
        if aside {
            out.push(' ');
        } else {
            // Kept, and read with the words around it.
            out.push_str(&format!(" {} ", words(&after[..close]).join(" ")));
        }
        rest = &after[close + c.len_utf8()..];
    }
    out + rest
}

/// The parts of a title, each as words: "Artist - Title | Official Video".
fn parts(title: &str) -> Vec<Vec<String>> {
    without_asides(title)
        .split(|c: char| "-–—‐|:｜/「」『』【】《》\"“”♦•~".contains(c))
        .map(words)
        .filter(|p| !p.is_empty())
        .collect()
}

/// `name` out of `part`, wherever its words stand in a row.
fn take_out(part: &mut Vec<String>, name: &[String]) {
    if name.is_empty() {
        return;
    }
    let mut i = 0;
    while i + name.len() <= part.len() {
        if part[i..i + name.len()] == *name {
            part.drain(i..i + name.len());
        } else {
            i += 1;
        }
    }
}

/// What's left of a title once the artists, the video words and the credits
/// are gone: the name it gives the song.
fn said_name(title: &str, names: &[Vec<String>]) -> String {
    let mut left = Vec::new();
    for mut part in parts(title) {
        if let Some(i) = (1..part.len()).find(|&i| credit(&part[i..])) {
            part.truncate(i);
        }
        if credit(&part) {
            continue;
        }
        for name in names {
            take_out(&mut part, name);
        }
        if part.iter().all(|w| BESIDE.contains(&w.as_str())) {
            continue;
        }
        while part
            .last()
            .is_some_and(|w| ["official", "video", "mv"].contains(&w.as_str()))
        {
            part.pop();
        }
        left.extend(part);
    }
    latin(&left.concat())
}

/// The names a song may go by: as it is, and, when it's written two ways
/// ("うっせぇわ - Usseewa"), each of them.
fn own_names(title: &str) -> Vec<String> {
    let latin_only = |p: &[String]| p.concat().is_ascii();
    let split = parts(title);
    let mut names = vec![latin(&split.concat().concat())];
    if split.len() == 2 && latin_only(&split[0]) != latin_only(&split[1]) {
        names.extend(split.iter().map(|p| latin(&p.concat())));
    }
    // A subtitle in other letters ("Судно (Борис Рыжий)").
    if let Some((main, sub)) = title.split_once(['(', '（']) {
        let versions = ["remix", "live", "mix", "ver", "pt", "part", "edit"];
        if !sub.is_ascii() && !words(sub).iter().any(|w| versions.contains(&w.as_str())) {
            names.push(latin(&words(main).concat()));
        }
    }
    names.retain(|n| !n.is_empty());
    names
}

/// Whether a video's title names this song and nothing else.
pub fn names_the_song(title: &str, artists: &[String], song: &Song) -> bool {
    let mut names: Vec<Vec<String>> = artists.iter().map(|a| words(a)).collect();
    names.extend(artists_of(song));
    let own = own_names(&song.title);
    // With the artists left in as well, for a song named after its artist.
    own.contains(&said_name(title, &names)) || own.contains(&said_name(title, &[]))
}

/// Whether a title says it's something other than the song's video.
fn something_else(title: &str, song: &Song) -> bool {
    let own = words(&song.title);
    words(title)
        .iter()
        .any(|w| OTHER.contains(&w.as_str()) && !own.contains(w))
        || OTHER_ANYWHERE
            .iter()
            .any(|w| title.to_lowercase().contains(w) && !song.title.to_lowercase().contains(w))
}

/// Whether the upload's real YouTube title and channel bear it out. YouTube
/// Music files some lyric videos and fans' uploads under the artist as
/// official videos, and drops "(Lyrics)" from their titles.
pub fn genuine(title: &str, channel: &str, song: &Song) -> bool {
    if something_else(title, song) {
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
    let said = words(title);
    let has = |w: &str| said.iter().any(|x| x == w);
    by_artist || (has("official") && (has("video") || has("mv")))
}

/// The mark YouTube puts by a channel's name.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Badge {
    /// The artist's official channel.
    Artist,
    /// A channel YouTube knows to be who it says, such as a label.
    Verified,
    None,
}

/// One upload in YouTube's own search.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub video_id: String,
    pub title: String,
    pub channel: String,
    pub badge: Badge,
    pub duration: Option<f64>,
}

/// The uploads in an answer of YouTube's own search.
pub fn web_uploads(v: &Value) -> Vec<Found> {
    let mut all = Vec::new();
    find(v, "videoRenderer", &mut all);
    all.into_iter()
        .filter_map(|r| {
            let id = r.get("videoId")?.as_str().filter(|i| id_ok(i))?;
            let joined = |k: &str| runs(r.get(k)).iter().map(text).collect::<String>();
            let badge = r
                .get("ownerBadges")
                .and_then(|b| first(b, "style"))
                .and_then(Value::as_str);
            Some(Found {
                video_id: id.to_string(),
                title: joined("title"),
                channel: joined("ownerText"),
                badge: match badge {
                    Some("BADGE_STYLE_TYPE_VERIFIED_ARTIST") => Badge::Artist,
                    Some("BADGE_STYLE_TYPE_VERIFIED") => Badge::Verified,
                    _ => Badge::None,
                },
                duration: r
                    .get("lengthText")
                    .and_then(|l| l.get("simpleText"))
                    .and_then(Value::as_str)
                    .and_then(seconds),
            })
        })
        .collect()
}

/// Whether the channel is one of the song's artists' own, by its name.
fn their_channel(channel: &str, song: &Song) -> bool {
    let channel = words(channel);
    artists_of(song).iter().any(|a| {
        let whole = a.concat();
        holds(&channel, a)
            || channel.concat() == whole
            || channel.concat() == format!("{whole}vevo")
    })
}

/// Whether a result of YouTube's own search is the song's video, going by
/// what it says of itself. `listed` is one YouTube Music calls an official
/// video of this song's artist: a label's channel is enough for it.
pub fn official_upload(f: &Found, song: &Song, listed: bool) -> bool {
    let named = || {
        let said = words(&f.title);
        artists_of(song).iter().any(|a| holds(&said, a))
    };
    let whose = match f.badge {
        Badge::Artist => their_channel(&f.channel, song),
        Badge::Verified => listed && named() && !f.channel.to_lowercase().contains("lyric"),
        Badge::None => false,
    };
    // The channel's own spelling of the artist may stand in the title.
    let mut names = vec![f.channel.clone()];
    names.extend(f.channel.split_whitespace().map(str::to_string));
    whose
        && !something_else(&f.title, song)
        && names_the_song(&f.title, &names, song)
        && length_fits(song, f.duration)
}

/// The most uploads suggested for the user to choose from.
const SUGGESTED: usize = 4;

/// Uploads worth showing the user when none can be shown to be official: they
/// say they're a video of this song by this artist. Official ones first.
pub fn suggested(uploads: Vec<Found>, song: &Song) -> Vec<Found> {
    let artists = artists_of(song);
    let mut out: Vec<Found> = uploads
        .into_iter()
        .filter(|f| {
            let said = words(&f.title);
            let video = ["video", "mv", "visualizer", "visualiser"]
                .iter()
                .any(|w| said.iter().any(|s| s == w));
            let theirs = artists.iter().any(|a| holds(&said, a)) || their_channel(&f.channel, song);
            // A visualizer says so and is still worth suggesting.
            let title = f.title.to_lowercase();
            let title = title
                .replace("visualizer", "video")
                .replace("visualiser", "video");
            (video || f.badge == Badge::Artist)
                && theirs
                && !something_else(&title, song)
                && names_the_song(&title, std::slice::from_ref(&f.channel), song)
                && length_fits(song, f.duration)
        })
        .collect();
    out.sort_by_key(|f| f.badge != Badge::Artist);
    out.truncate(SUGGESTED);
    out
}

/// The same for a visualizer: the artist's own channel, saying it's one.
pub fn official_visualizer(f: &Found, song: &Song) -> bool {
    let said = ["visualizer", "visualiser"];
    let lower = f.title.to_lowercase();
    if !said.iter().any(|w| lower.contains(w)) {
        return false;
    }
    let mut title = lower;
    for w in said {
        title = title.replace(w, "video");
    }
    official_upload(&Found { title, ..f.clone() }, song, false)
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
            row("iiiiiiiiiii", "Moon", OMV, "Otuka", "UCother", "3:40"),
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

    fn upload_of(title: &str, channel: &str, badge: Badge, len: f64) -> Found {
        Found {
            video_id: "aaaaaaaaaaa".into(),
            title: title.into(),
            channel: channel.into(),
            badge,
            duration: Some(len),
        }
    }

    fn named(title: &str, artist: &str, len: f64) -> Song {
        Song {
            title: title.into(),
            artist: Some(artist.into()),
            duration: Some(len),
            pages: Vec::new(),
        }
    }

    // Titles and channels as YouTube answered for real songs.
    #[test]
    fn the_artists_own_channel_has_videos_the_music_site_leaves_out() {
        for (title, artist, len, real, channel) in [
            (
                "Lemon",
                "Kenshi Yonezu",
                257.0,
                "米津玄師  Kenshi Yonezu  - Lemon",
                "Kenshi Yonezu  米津玄師",
            ),
            (
                "夜に駆ける",
                "YOASOBI",
                262.0,
                "YOASOBI「夜に駆ける」 Official Music Video",
                "YOASOBI",
            ),
            (
                "うっせぇわ - Usseewa",
                "Ado",
                207.0,
                "【Ado】うっせぇわ (Usseewa)",
                "Ado",
            ),
            (
                "jeans",
                "2hollis",
                182.0,
                "2hollis - jeans (official video)",
                "2hollis",
            ),
            (
                "patchmade",
                "xaviersobased",
                113.0,
                "xaviersobased - patchmade shot by @andivauss",
                "xaviersobased",
            ),
            (
                "Freestyle 2",
                "Ken Carson",
                139.0,
                "Ken Carson - Freestyle 2 (Official Music Video)",
                "KenCarsonVEVO",
            ),
            (
                "Судно",
                "Molchat Doma",
                142.0,
                "Molchat Doma - Sudno (dir. by @blood.doves)",
                "Molchat Doma",
            ),
            (
                "Судно (Борис Рыжий)",
                "Molchat Doma",
                142.0,
                "Molchat Doma - Sudno (dir. by @blood.doves)",
                "Molchat Doma",
            ),
            (
                "D.A.N.C.E.",
                "Justice",
                243.0,
                "Justice - D.A.N.C.E. (Official Video)",
                "Justice",
            ),
        ] {
            let f = upload_of(real, channel, Badge::Artist, len * 0.9);
            assert!(
                official_upload(&f, &named(title, artist, len), false),
                "{real}"
            );
        }
    }

    #[test]
    fn the_artists_channel_has_other_things_too() {
        let s = named("Lemon", "Kenshi Yonezu", 257.0);
        for real in [
            "Kenshi Yonezu - Lemon (Live)",
            "Kenshi Yonezu - Lemon (Official Audio)",
            "Kenshi Yonezu - Lemon (Lyric Video)",
            "Kenshi Yonezu - Lemon from 『ROCK IN JAPAN FESTIVAL 2022』",
            "Kenshi Yonezu - Lemon (Someone Remix)",
            "Kenshi Yonezu - Lemon Tree",
            "米津玄師 ライブ Lemon",
        ] {
            let f = upload_of(real, "Kenshi Yonezu", Badge::Artist, 257.0);
            assert!(!official_upload(&f, &s, false), "{real}");
        }
        // Someone else's channel, and one whose name merely holds the artist's.
        let other = upload_of("Kenshi Yonezu - Lemon", "A fan", Badge::Artist, 257.0);
        assert!(!official_upload(&other, &s, false));
        let held = upload_of("Che - Monster", "Cheese", Badge::Artist, 200.0);
        assert!(!official_upload(
            &held,
            &named("Monster", "Che", 200.0),
            false
        ));
        let unmarked = upload_of("Kenshi Yonezu - Lemon", "Kenshi Yonezu", Badge::None, 257.0);
        assert!(!official_upload(&unmarked, &s, false));
    }

    #[test]
    fn a_labels_channel_counts_for_a_listed_video() {
        let s = named("Дико, например", "PHARAOH", 168.0);
        let f = upload_of(
            "PHARAOH - ДИКО, НАПРИМЕР",
            "Dead Dynasty",
            Badge::Verified,
            205.0,
        );
        assert!(official_upload(&f, &s, true));
        assert!(!official_upload(&f, &s, false), "not listed as a video");
        let lyrics = Found {
            channel: "Amazing Lyrics".into(),
            ..f.clone()
        };
        assert!(!official_upload(&lyrics, &s, true));
    }

    #[test]
    fn a_visualizer_on_the_artists_channel_is_one() {
        let s = named("Peace in Pandemonium", "Lucy Bedroque", 173.0);
        let f = upload_of(
            "lucy bedroque - PEACE IN PANDEMONIUM (Official Visualizer)",
            "Lucy Bedroque",
            Badge::Artist,
            173.0,
        );
        assert!(!official_upload(&f, &s, false));
        assert!(official_visualizer(&f, &s));
        let video = upload_of(
            "lucy bedroque - PEACE IN PANDEMONIUM",
            "Lucy Bedroque",
            Badge::Artist,
            173.0,
        );
        assert!(!official_visualizer(&video, &s));
    }

    #[test]
    fn a_fan_channels_video_is_suggested_and_never_taken() {
        let s = named("get him gone", "diegointhedark", 132.0);
        let archive = |title: &str| upload_of(title, "🌸 Elegant Archives 🌸", Badge::None, 104.0);
        let video = archive("diegointhedark - get him gone (official music video)");
        assert!(!official_upload(&video, &s, true));
        let all = vec![
            archive("diegointhedark - get him gone [lyrics]"),
            archive("diegointhedark - get him gone"),
            archive("diegointhedark - girlfriend (official music video)"),
            archive("someone else - get him gone (official music video)"),
            video.clone(),
        ];
        assert_eq!(suggested(all, &s), [video]);
    }

    #[test]
    fn youtubes_own_search_is_read_with_its_marks() {
        let v = json!({ "c": [{ "videoRenderer": {
            "videoId": "aaaaaaaaaaa",
            "title": { "runs": [{ "text": "Moon" }] },
            "ownerText": { "runs": [{ "text": "Otuka" }] },
            "ownerBadges": [{ "metadataBadgeRenderer": { "style": "BADGE_STYLE_TYPE_VERIFIED_ARTIST" } }],
            "lengthText": { "simpleText": "3:20" },
        }}]});
        assert_eq!(
            web_uploads(&v),
            [upload_of("Moon", "Otuka", Badge::Artist, 200.0)]
        );
    }
}
