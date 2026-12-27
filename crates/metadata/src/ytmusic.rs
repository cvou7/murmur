//! YouTube Music's catalog: songs an artist's distributor put there, often
//! the only place a small release is listed with its album (for example, a
//!  SoundCloud upload whose real release is on YouTube
//! Music). The public web search, no account; the few best rows are read
//! again with yt-dlp for their release date.

use murmur_core::names::{self, tidy};
use serde_json::{json, Value};

use crate::candidate::Candidate;

pub const SEARCH: &str = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false";
pub const CLIENT_VERSION: &str = "1.20260707.12.00";
pub const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";
/// The "Songs" filter: catalog songs (with album and full artist list).
const SONGS: &str = "EgWKAQIIAWoKEAoQAxAEEAkQBQ==";
/// Rows read.
const MAX_ROWS: usize = 10;
/// Rows read again for their release date (each is one yt-dlp run).
pub const MAX_PAGES: usize = 3;

/// The search request body for some words.
pub fn body(title: &str, artist: Option<&str>) -> Value {
    let query = match artist {
        Some(a) => format!("{title} {a}"),
        None => title.to_string(),
    };
    json!({
        "context": { "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": CLIENT_VERSION,
            "hl": "en",
            "gl": "US",
        }},
        "query": query,
        "params": SONGS,
    })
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

fn duration(s: &str) -> Option<f64> {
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

fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() < 80
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The row's cover at a useful size (YouTube Music links end in "=w60-h60…").
fn cover(row: &Value) -> Option<String> {
    let url = at(
        row,
        &[
            "thumbnail",
            "musicThumbnailRenderer",
            "thumbnail",
            "thumbnails",
        ],
    )
    .and_then(Value::as_array)
    .and_then(|a| a.last())
    .and_then(|t| t.get("url"))
    .and_then(Value::as_str)?;
    if !url.starts_with("https://") {
        return None;
    }
    Some(match url.rfind("=w") {
        Some(i) => format!("{}=w544-h544-l90-rj", &url[..i]),
        None => url.to_string(),
    })
}

/// Song rows: title, artists, album (with its page), length, cover. A row
/// whose artist list is cut short ("2 more") is skipped.
pub fn parse(v: &Value) -> Vec<Candidate> {
    let mut all = Vec::new();
    rows(v, &mut all);
    all.into_iter()
        .take(MAX_ROWS)
        .filter_map(|row| {
            let title = tidy(&runs(row, 0).into_iter().map(text).collect::<String>());
            let video = at(row, &["playlistItemData", "videoId"])
                .and_then(Value::as_str)
                .filter(|id| id_ok(id))?;
            if title.is_empty() {
                return None;
            }
            let line = runs(row, 1);
            let parts: Vec<&[&Value]> = line.split(|r| text(r).trim() == "•").collect();
            let (mut artists, mut album, mut album_id, mut length, mut cut) =
                (Vec::new(), None, None, None, false);
            for part in &parts {
                let joined: String = part.iter().map(|r| text(r)).collect();
                let joined = joined.trim();
                if let Some(d) = duration(joined) {
                    length = Some(d);
                    continue;
                }
                if let Some(r) = part.iter().find(|r| page_type(r).ends_with("_ALBUM")) {
                    album = Some(tidy(text(r))).filter(|a| !a.is_empty());
                    album_id = at(r, &["navigationEndpoint", "browseEndpoint", "browseId"])
                        .and_then(Value::as_str)
                        .filter(|id| id_ok(id))
                        .map(str::to_string);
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
                if !is_artists {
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
                    artists.push(tidy(t));
                }
            }
            if cut {
                return None;
            }
            let link = format!("https://music.youtube.com/watch?v={video}");
            Some(Candidate {
                id: format!("ytm:{video}"),
                source: "youtube_music".into(),
                source_label: "YouTube Music".into(),
                title,
                artists: names::dedupe(artists),
                release_site: album_id.as_ref().map(|_| "youtube".to_string()),
                release_id: album_id,
                album,
                duration: length,
                cover_url: cover(row),
                release_cover: true,
                link: Some(link),
                ..Default::default()
            })
        })
        .collect()
}

/// Fills a row's release date (and album, when the row had none) from its
/// page as yt-dlp reads it.
pub fn fill_from_page(c: &mut Candidate, page: &Candidate) {
    if page.released_note.is_none() {
        c.released = page.released.clone();
    }
    if c.album.is_none() {
        c.album = page.album.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(t: &str, page: Option<&str>, browse: Option<&str>) -> Value {
        match page {
            Some(p) => {
                json!({"text": t, "navigationEndpoint": {"browseEndpoint": {"browseId": browse.unwrap_or("x"),
                "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": p}}}}})
            }
            None => json!({"text": t}),
        }
    }

    fn row(video: &str, title: &str, line: Vec<Value>) -> Value {
        json!({"musicResponsiveListItemRenderer": {
        "playlistItemData": {"videoId": video},
        "thumbnail": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [{"url": "https://lh3.googleusercontent.com/abc=w60-h60-l90-rj"}]}}},
        "flexColumns": [
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": title}]}}},
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": line}}}
        ]}})
    }

    #[test]
    fn rows_give_title_artists_album_length_and_cover() {
        let v = json!({"contents": [
            row("abcdefghijk", "Mantras", vec![
                run("diegointhedark", Some("MUSIC_PAGE_TYPE_ARTIST"), None),
                run(" • ", None, None),
                run("Mantras", Some("MUSIC_PAGE_TYPE_ALBUM"), Some("MPREb_abc123")),
                run(" • ", None, None),
                run("2:41", None, None),
            ]),
            row("bad id!", "Nope", vec![]),
            row("zzzzzzzzzzz", "Cut", vec![run("A", Some("MUSIC_PAGE_TYPE_ARTIST"), None), run(", ", None, None), run("2 more", None, None)]),
        ]});
        let found = parse(&v);
        assert_eq!(found.len(), 1);
        let c = &found[0];
        assert_eq!(c.title, "Mantras");
        assert_eq!(c.artists, vec!["diegointhedark"]);
        assert_eq!(c.album.as_deref(), Some("Mantras"));
        assert_eq!(c.release_site.as_deref(), Some("youtube"));
        assert_eq!(c.release_id.as_deref(), Some("MPREb_abc123"));
        assert_eq!(c.duration, Some(161.0));
        assert_eq!(
            c.cover_url.as_deref(),
            Some("https://lh3.googleusercontent.com/abc=w544-h544-l90-rj")
        );
        assert_eq!(
            c.link.as_deref(),
            Some("https://music.youtube.com/watch?v=abcdefghijk")
        );
    }

    #[test]
    fn the_query_has_the_artist_when_known() {
        assert_eq!(
            body("mantras", Some("diegointhedark"))["query"],
            "mantras diegointhedark"
        );
        assert_eq!(body("mantras", None)["query"], "mantras");
    }
}
