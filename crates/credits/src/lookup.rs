//! Asking YouTube Music and MusicBrainz who is credited on a song.
//!
//! A site's song only counts when it is the same recording: the same title
//! (ignoring case, punctuation, video words and "feat." parts, but not
//! versions such as "Remix"), at least one artist in common, and both lengths
//! known and within three seconds. Anything less is ignored: no guessing.

use std::time::Duration;

use murmur_core::names::{self, compact, title_key, LENGTH_TOLERANCE};
use serde_json::{json, Value};

use crate::parse::SiteCredits;

/// The song being checked, as Murmur has it.
#[derive(Debug, Clone)]
pub struct Song {
    pub title: String,
    pub artists: Vec<String>,
    pub duration: Option<f64>,
}

/// A song a site returned.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Found {
    pub title: String,
    /// Each artist by their current name, where the site says it.
    pub artists: Vec<String>,
    pub duration: Option<f64>,
    /// Other names of each artist (as credited, aliases), in the same order.
    pub aka: Vec<Vec<String>>,
    /// Each artist's MusicBrainz ID, when known, in the same order.
    pub ids: Vec<Option<String>>,
}

/// A site's song that is this song: its credits, and what's known about each
/// artist's other names.
#[derive(Debug, Clone, PartialEq)]
pub struct Matched {
    pub credits: SiteCredits,
    pub aka: Vec<Vec<String>>,
    pub ids: Vec<Option<String>>,
}

/// Whether a site's song is this song (see the module notes).
pub fn same_recording(song: &Song, found: &Found) -> bool {
    let key = title_key(&song.title);
    if key.is_empty() || key != title_key(&found.title) {
        return false;
    }
    match (song.duration, found.duration) {
        (Some(a), Some(b)) if (a - b).abs() <= LENGTH_TOLERANCE => {}
        _ => return false,
    }
    let mine: Vec<String> = song
        .artists
        .iter()
        .flat_map(|a| names::artist_keys(a))
        .collect();
    found
        .artists
        .iter()
        .chain(found.aka.iter().flatten())
        .any(|a| {
            mine.contains(&compact(a)) || names::artist_keys(a).iter().any(|k| mine.contains(k))
        })
}

/// The first site song that is this song, as credits.
pub fn pick(site: &'static str, song: &Song, found: &[Found]) -> Option<Matched> {
    let f = found
        .iter()
        .find(|f| !f.artists.is_empty() && same_recording(song, f))?;
    // Drop repeated artists, keeping their other names lined up.
    let (mut artists, mut aka, mut ids) = (Vec::new(), Vec::new(), Vec::new());
    for (i, a) in f.artists.iter().enumerate() {
        if artists.iter().any(|x: &String| compact(x) == compact(a)) {
            continue;
        }
        artists.push(a.clone());
        aka.push(f.aka.get(i).cloned().unwrap_or_default());
        ids.push(f.ids.get(i).cloned().flatten());
    }
    Some(Matched {
        credits: SiteCredits { site, artists },
        aka,
        ids,
    })
}

/// A MusicBrainz ID: 36 characters of hex digits and dashes. Anything else
/// is never put into a link.
fn is_mbid(id: &str) -> bool {
    id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

const MB_ARTIST: &str = "https://musicbrainz.org/ws/2/artist/";

/// Relations that tie two MusicBrainz artists as the same person or act
/// under another name ("is person", "performs as", renames).
fn same_act(kind: &str) -> bool {
    let k = kind.to_ascii_lowercase();
    k.contains("person") || k.contains("performs as") || k.contains("rename")
}

/// Every name an artist is known by on MusicBrainz: its name, its aliases,
/// and the names of artists it's tied to as the same person or act.
pub async fn musicbrainz_names(client: &reqwest::Client, id: &str) -> anyhow::Result<Vec<String>> {
    if !is_mbid(id) {
        anyhow::bail!("not a MusicBrainz ID");
    }
    let res = client
        .get(format!("{MB_ARTIST}{id}"))
        .query(&[("inc", "aliases+artist-rels"), ("fmt", "json")])
        .send()
        .await?;
    let status = res.status();
    if !status.is_success() {
        anyhow::bail!("MusicBrainz answered {status}");
    }
    Ok(parse_artist_names(&res.json().await?))
}

pub fn parse_artist_names(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(names::tidy);
    out.extend(s(v, "name"));
    for a in v
        .get("aliases")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        out.extend(s(a, "name"));
    }
    for r in v
        .get("relations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let kind = r.get("type").and_then(Value::as_str).unwrap_or("");
        if same_act(kind) {
            if let Some(a) = r.get("artist") {
                out.extend(s(a, "name"));
            }
        }
    }
    out.retain(|n| !n.is_empty());
    names::dedupe(out)
}

const USER_AGENT: &str = concat!(
    "Murmur/",
    env!("CARGO_PKG_VERSION"),
    " (personal music player)"
);
const TIMEOUT: Duration = Duration::from_secs(15);

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(TIMEOUT)
        .build()
        .expect("HTTP client builds")
}

// --- MusicBrainz ---------------------------------------------------------

const MB_SEARCH: &str = "https://musicbrainz.org/ws/2/recording";

/// A Lucene phrase: quotes and backslashes escaped, nothing else special.
fn phrase(s: &str) -> String {
    let s: String = s
        .chars()
        .filter(|c| !c.is_control())
        .flat_map(|c| match c {
            '"' | '\\' => vec!['\\', c],
            c => vec![c],
        })
        .collect();
    format!("\"{s}\"")
}

/// MusicBrainz recordings named like the song, by its first artist.
pub async fn musicbrainz(client: &reqwest::Client, song: &Song) -> anyhow::Result<Vec<Found>> {
    let title = names::strip_video_words(&song.title);
    let title = strip_credits(&title);
    let Some(artist) = song.artists.first() else {
        return Ok(Vec::new());
    };
    let query = format!("recording:{} AND artist:{}", phrase(&title), phrase(artist));
    let res = client
        .get(MB_SEARCH)
        .query(&[("query", query.as_str()), ("fmt", "json"), ("limit", "10")])
        .send()
        .await?;
    let status = res.status();
    if !status.is_success() {
        anyhow::bail!("MusicBrainz answered {status}");
    }
    Ok(parse_musicbrainz(&res.json().await?))
}

pub fn parse_musicbrainz(v: &Value) -> Vec<Found> {
    let s = |v: &Value, k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(names::tidy)
            .filter(|n| !n.is_empty())
    };
    v.get("recordings")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    let title = r.get("title")?.as_str()?.to_string();
                    let mut f = Found {
                        title,
                        duration: r
                            .get("length")
                            .and_then(Value::as_f64)
                            .map(|ms| ms / 1000.0),
                        ..Default::default()
                    };
                    for c in r.get("artist-credit")?.as_array()? {
                        let artist = c.get("artist");
                        let credited = s(c, "name");
                        // The artist's own (current) name wins over how this
                        // song credited them.
                        let Some(name) = artist.and_then(|a| s(a, "name")).or(credited.clone())
                        else {
                            continue;
                        };
                        let mut aka: Vec<String> =
                            credited.into_iter().filter(|c| c != &name).collect();
                        if let Some(a) = artist {
                            for al in a
                                .get("aliases")
                                .and_then(Value::as_array)
                                .into_iter()
                                .flatten()
                            {
                                aka.extend(s(al, "name"));
                            }
                        }
                        f.artists.push(name);
                        f.aka.push(aka);
                        f.ids.push(artist.and_then(|a| s(a, "id")));
                    }
                    Some(f)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A title without its "(feat. …)" / "(prod. …)" parts, for searching.
fn strip_credits(title: &str) -> String {
    let mut t = title.to_string();
    for (inner, whole) in names::bracket_groups(title) {
        let lower = inner.to_ascii_lowercase();
        if names::FEATURE_WORDS
            .iter()
            .chain(["prod.", "prod", "with", "w/"].iter())
            .any(|w| {
                lower.starts_with(&format!("{w} ")) || (w.ends_with('/') && lower.starts_with(w))
            })
        {
            t = t.replacen(whole, " ", 1);
        }
    }
    let lower = t.to_ascii_lowercase();
    for w in [" feat. ", " ft. ", " featuring ", " w/ ", " prod. "] {
        if let Some(i) = lower.find(w) {
            t.truncate(i);
            break;
        }
    }
    names::tidy(&t)
}

// --- YouTube Music -------------------------------------------------------

const YTM_SEARCH: &str = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false";
const YTM_CLIENT_VERSION: &str = "1.20260707.12.00";
const YTM_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";
/// The "Songs" filter: catalog songs, which carry the full artist list.
const YTM_SONGS: &str = "EgWKAQIIAWoKEAoQAxAEEAkQBQ==";

/// YouTube Music catalog songs found by the song's title and first artist.
pub async fn youtube_music(client: &reqwest::Client, song: &Song) -> anyhow::Result<Vec<Found>> {
    let title = strip_credits(&names::strip_video_words(&song.title));
    let query = match song.artists.first() {
        Some(a) => format!("{title} {a}"),
        None => return Ok(Vec::new()),
    };
    let body = json!({
        "context": { "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": YTM_CLIENT_VERSION,
            "hl": "en",
            "gl": "US",
        }},
        "query": query,
        "params": YTM_SONGS,
    });
    let res = client
        .post(YTM_SEARCH)
        .header("User-Agent", YTM_USER_AGENT)
        .header("Origin", "https://music.youtube.com")
        .header("X-YouTube-Client-Name", "67")
        .header("X-YouTube-Client-Version", YTM_CLIENT_VERSION)
        .json(&body)
        .send()
        .await?;
    let status = res.status();
    if !status.is_success() {
        anyhow::bail!("YouTube Music answered {status}");
    }
    Ok(parse_youtube_music(&res.json().await?))
}

fn at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| match k.parse::<usize>() {
        Ok(i) => v.get(i),
        Err(_) => v.get(*k),
    })
}

fn runs(row: &Value, col: usize) -> Vec<&Value> {
    at(
        row,
        &[
            "flexColumns",
            &col.to_string(),
            "musicResponsiveListItemFlexColumnRenderer",
            "text",
            "runs",
        ],
    )
    .and_then(Value::as_array)
    .map(|a| a.iter().collect())
    .unwrap_or_default()
}

fn text(r: &Value) -> &str {
    r.get("text").and_then(Value::as_str).unwrap_or("")
}

fn page_type(r: &Value) -> &str {
    at(
        r,
        &[
            "navigationEndpoint",
            "browseEndpoint",
            "browseEndpointContextSupportedConfigs",
            "browseEndpointContextMusicConfig",
            "pageType",
        ],
    )
    .and_then(Value::as_str)
    .unwrap_or("")
}

fn rows<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(m) => {
            if let Some(r) = m.get("musicResponsiveListItemRenderer") {
                out.push(r);
                return;
            }
            m.values().for_each(|x| rows(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| rows(x, out)),
        _ => {}
    }
}

/// Song rows: the title, the artists (each its own run, joined by ", " and
/// " & " runs) and the length. A row whose artist list is cut short
/// ("2 more") is skipped, since it isn't the whole list.
pub fn parse_youtube_music(v: &Value) -> Vec<Found> {
    let mut all = Vec::new();
    rows(v, &mut all);
    all.into_iter()
        .take(10)
        .filter_map(|row| {
            let title: String = runs(row, 0).into_iter().map(text).collect();
            let title = names::tidy(&title);
            if title.is_empty() {
                return None;
            }
            let line = runs(row, 1);
            // The line is "Artist • Album • 3:45", sometimes led by "Song • ".
            let parts: Vec<&[&Value]> = line.split(|r| text(r).trim() == "•").collect();
            let mut artists = Vec::new();
            let mut duration = None;
            let mut cut = false;
            for part in &parts {
                let joined: String = part.iter().map(|r| text(r)).collect();
                let joined = joined.trim();
                if let Some(d) = parse_duration(joined) {
                    duration = Some(d);
                    continue;
                }
                if !artists.is_empty() {
                    continue;
                }
                let is_artists = part
                    .iter()
                    .any(|r| page_type(r) == "MUSIC_PAGE_TYPE_ARTIST")
                    || (part.iter().all(|r| page_type(r).is_empty())
                        && !matches!(joined, "Song" | "Video" | "Single" | "EP" | "Album"));
                if !is_artists || part.iter().any(|r| page_type(r).ends_with("_ALBUM")) {
                    continue;
                }
                for r in part.iter() {
                    let t = text(r).trim();
                    if matches!(t, "," | "&" | "and" | "x" | "") {
                        continue;
                    }
                    if t.ends_with(" more")
                        && t.split(' ')
                            .next()
                            .is_some_and(|n| n.parse::<u32>().is_ok())
                    {
                        cut = true;
                    }
                    artists.push(t.to_string());
                }
            }
            (!cut).then_some(Found {
                title,
                artists,
                duration,
                ..Default::default()
            })
        })
        .collect()
}

fn parse_duration(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    if !(2..=3).contains(&parts.len())
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    Some(
        parts
            .iter()
            .fold(0.0, |acc, p| acc * 60.0 + p.parse::<f64>().unwrap_or(0.0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, artists: &[&str], d: f64) -> Song {
        Song {
            title: title.into(),
            artists: artists.iter().map(|s| s.to_string()).collect(),
            duration: Some(d),
        }
    }

    fn found(title: &str, artists: &[&str], d: Option<f64>) -> Found {
        Found {
            title: title.into(),
            artists: artists.iter().map(|s| s.to_string()).collect(),
            duration: d,
            ..Default::default()
        }
    }

    #[test]
    fn only_the_same_recording_counts() {
        let s = song("Song (feat. B)", &["A", "B"], 200.0);
        assert!(same_recording(
            &s,
            &found("Song", &["A", "B", "C"], Some(201.5))
        ));
        assert!(same_recording(
            &s,
            &found("Song (feat. B)", &["A"], Some(200.0))
        ));
        assert!(!same_recording(
            &s,
            &found("Song (Remix)", &["A"], Some(200.0))
        ));
        assert!(!same_recording(&s, &found("Song", &["A"], Some(210.0))));
        assert!(!same_recording(&s, &found("Song", &["A"], None)));
        assert!(!same_recording(&s, &found("Song", &["Z"], Some(200.0))));
        assert!(!same_recording(
            &song("Song", &["A"], 200.0),
            &found("Other", &["A"], Some(200.0))
        ));
    }

    #[test]
    fn musicbrainz_credits_are_read_as_credited() {
        let v = serde_json::json!({ "recordings": [{
            "title": "Song",
            "length": 200500,
            "artist-credit": [
                { "name": "A", "joinphrase": " feat. ", "artist": { "name": "A" } },
                { "name": "Simon & Garfunkel", "artist": { "name": "Simon & Garfunkel" } }
            ]
        }]});
        let f = parse_musicbrainz(&v);
        assert_eq!(f[0].artists, vec!["A", "Simon & Garfunkel"]);
        assert_eq!(f[0].duration, Some(200.5));
    }

    #[test]
    fn musicbrainz_uses_the_current_name_and_keeps_the_credited_one() {
        let v = serde_json::json!({ "recordings": [{
            "title": "Song", "length": 200000,
            "artist-credit": [
                { "name": "xaev", "artist": { "id": "11111111-1111-1111-1111-111111111111", "name": "xaev" } },
                { "name": "trustt", "artist": { "id": "22222222-2222-2222-2222-222222222222", "name": "alyx trick",
                  "aliases": [{ "name": "trusst" }] } }
            ]
        }]});
        let f = &parse_musicbrainz(&v)[0];
        assert_eq!(f.artists, vec!["xaev", "alyx trick"]);
        assert_eq!(f.aka[1], vec!["trustt", "trusst"]);
        assert_eq!(
            f.ids[1].as_deref(),
            Some("22222222-2222-2222-2222-222222222222")
        );
    }

    #[test]
    fn artist_names_include_aliases_and_the_same_act() {
        let v = serde_json::json!({
            "name": "trustt",
            "aliases": [{ "name": "trust" }],
            "relations": [
                { "type": "is person", "artist": { "name": "alyx trick" } },
                { "type": "member of band", "artist": { "name": "Some Band" } }
            ]
        });
        assert_eq!(
            parse_artist_names(&v),
            vec!["trustt", "trust", "alyx trick"]
        );
        assert!(!is_mbid("../x"));
        assert!(is_mbid("22222222-2222-2222-2222-222222222222"));
    }

    #[test]
    fn another_name_counts_as_the_same_artist_when_matching() {
        let mut f = found("Song", &["xaev", "trustt"], Some(200.0));
        f.aka = vec![vec![], vec![]];
        let s = song("Song", &["xaev", "alyx trick"], 200.0);
        let m = pick("MusicBrainz", &s, &[f]).unwrap();
        assert_eq!(m.credits.artists, vec!["xaev", "trustt"]);
        assert_eq!(m.aka.len(), 2);
    }

    fn run(t: &str, page: Option<&str>) -> Value {
        match page {
            Some(p) => serde_json::json!({ "text": t, "navigationEndpoint": { "browseEndpoint": {
                "browseId": "UC1",
                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": p } }
            }}}),
            None => serde_json::json!({ "text": t }),
        }
    }

    fn row(title: &str, line: Vec<Value>) -> Value {
        serde_json::json!({ "musicResponsiveListItemRenderer": { "flexColumns": [
            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": title }] } } },
            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": line } } }
        ]}})
    }

    #[test]
    fn youtube_music_rows_list_each_artist() {
        let a = "MUSIC_PAGE_TYPE_ARTIST";
        let v = serde_json::json!({ "contents": [
            row("Song", vec![
                run("Song", None), run(" • ", None),
                run("A", Some(a)), run(", ", None), run("B", Some(a)), run(" & ", None), run("C & D", Some(a)),
                run(" • ", None), run("Album", Some("MUSIC_PAGE_TYPE_ALBUM")), run(" • ", None), run("3:20", None),
            ]),
            row("Other", vec![run("A", Some(a)), run(", ", None), run("2 more", None), run(" • ", None), run("3:20", None)]),
        ]});
        let f = parse_youtube_music(&v);
        assert_eq!(f, vec![found("Song", &["A", "B", "C & D"], Some(200.0))]);
    }

    #[test]
    fn search_titles_drop_credits() {
        assert_eq!(strip_credits("Song (feat. B) (Remix)"), "Song (Remix)");
        assert_eq!(strip_credits("Song w/ B"), "Song");
        assert_eq!(strip_credits("Song (w/B)"), "Song");
    }
}
