//! YouTube Music search.
//!
//! YouTube Music is searched through its own web search API (the request its
//! website makes), not through yt-dlp: yt-dlp's YouTube Music search returns
//! only each song's title and ID, with no artist, album or length, and
//! fetching those afterwards would mean one full yt-dlp run per result.
//! Searching needs no sign-in, key or token, and nothing here touches how
//! songs are played or downloaded: that stays with yt-dlp.
//!
//! The response is a deep tree of display "renderers". The parser looks for
//! every song row (`musicResponsiveListItemRenderer`) wherever it sits, so a
//! change in the containers around the rows doesn't break it. When the API
//! fails or its shape changes beyond that, the module falls back to yt-dlp's
//! titles-only search (see [`fallback_url`]).

use std::time::Duration;

use murmur_core::source_url;
use serde_json::{json, Value};

use crate::SearchResult;

const ENDPOINT: &str = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false";
const CLIENT_NAME: &str = "WEB_REMIX";
/// The website's client version. YouTube accepts older versions for a long
/// time; yt-dlp uses the same one.
const CLIENT_VERSION: &str = "1.20260707.12.00";
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";
pub const TIMEOUT: Duration = Duration::from_secs(15);

/// Which of YouTube Music's result filters to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    /// Songs from the catalog: the "Topic" audio versions.
    Songs,
    /// Videos: official videos, live versions, covers, uploads.
    Videos,
    /// Artists, for the artist pages.
    Artists,
    /// Albums, EPs and singles.
    Albums,
    /// Playlists people made.
    CommunityPlaylists,
    /// YouTube Music's own playlists.
    FeaturedPlaylists,
}

impl Filter {
    /// The filter's search parameter, as the website sends it.
    fn params(self) -> &'static str {
        match self {
            Filter::Songs => "EgWKAQIIAWoKEAoQAxAEEAkQBQ==",
            Filter::Videos => "EgWKAQIQAWoKEAoQAxAEEAkQBQ==",
            Filter::Artists => "EgWKAQIgAWoKEAoQAxAEEAkQBQ==",
            Filter::Albums => "EgWKAQIYAWoKEAoQAxAEEAkQBQ==",
            // Checked against the live site on Dec 12, 2026.
            Filter::CommunityPlaylists => "EgeKAQQoAEABagwQDhAKEAMQBBAJEAU=",
            Filter::FeaturedPlaylists => "EgeKAQQoADgBagwQDhAKEAMQBBAJEAU=",
        }
    }

    /// The section name in a YouTube Music search link, for yt-dlp.
    fn section(self) -> &'static str {
        match self {
            Filter::Songs => "songs",
            Filter::Videos => "videos",
            Filter::Artists => "artists",
            Filter::Albums => "albums",
            Filter::CommunityPlaylists => "community_playlists",
            Filter::FeaturedPlaylists => "featured_playlists",
        }
    }
}

pub fn request_body(query: &str, filter: Filter) -> Value {
    json!({
        "context": context(),
        "query": query,
        "params": filter.params(),
    })
}

pub fn context() -> Value {
    json!({
        "client": {
            "clientName": CLIENT_NAME,
            "clientVersion": CLIENT_VERSION,
            "hl": "en",
            "gl": "US",
        }
    })
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(TIMEOUT)
        .build()
        .expect("HTTP client builds")
}

/// Sends the search. Only the query (as JSON text) comes from the request.
pub async fn fetch(client: &reqwest::Client, query: &str, filter: Filter) -> anyhow::Result<Value> {
    post(client, ENDPOINT, &request_body(query, filter)).await
}

/// The next page of a search, by the token YouTube Music's last page gave.
/// The token was checked by [`crate::paging::valid_token`] when it was read.
pub async fn fetch_more(client: &reqwest::Client, token: &str) -> anyhow::Result<Value> {
    more(client, ENDPOINT, token).await
}

/// The next page of something the browse endpoint showed (a playlist's songs).
pub async fn browse_more(client: &reqwest::Client, token: &str) -> anyhow::Result<Value> {
    more(client, crate::ytbrowse::BROWSE, token).await
}

/// YouTube Music's website asks for a next page with the token in the link
/// and only the context in the body.
async fn more(client: &reqwest::Client, endpoint: &str, token: &str) -> anyhow::Result<Value> {
    if !crate::paging::valid_token(token) {
        anyhow::bail!("not a continuation token");
    }
    let url = format!("{endpoint}&ctoken={token}&continuation={token}&type=next");
    post(client, &url, &json!({ "context": context() })).await
}

/// Sends a request to one of YouTube Music's web endpoints.
pub(crate) async fn post(
    client: &reqwest::Client,
    endpoint: &str,
    body: &Value,
) -> anyhow::Result<Value> {
    let res = client
        .post(endpoint)
        .header("Origin", "https://music.youtube.com")
        .header("X-YouTube-Client-Name", "67")
        .header("X-YouTube-Client-Version", CLIENT_VERSION)
        .json(body)
        .send()
        .await?;
    let status = res.status();
    if !status.is_success() {
        anyhow::bail!("YouTube Music answered {status}");
    }
    Ok(res.json().await?)
}

/// The YouTube Music search link yt-dlp reads for the titles-only fallback.
pub fn fallback_url(query: &str, filter: Filter) -> String {
    let mut u = url::Url::parse("https://music.youtube.com/search").expect("valid");
    u.query_pairs_mut().append_pair("q", query);
    u.set_fragment(Some(filter.section()));
    u.to_string()
}

/// Reads the song rows out of a search response, in order, at most `limit`.
pub fn parse(v: &Value, limit: usize) -> Vec<SearchResult> {
    let mut rows = Vec::new();
    collect_rows(v, &mut rows);
    let mut out: Vec<SearchResult> = Vec::new();
    for row in rows {
        if out.len() >= limit {
            break;
        }
        if let Some(r) = parse_row(row) {
            if !out.iter().any(|o| o.source_id == r.source_id) {
                out.push(r);
            }
        }
    }
    out
}

fn collect_rows<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(map) => {
            for (k, child) in map {
                if k == "musicResponsiveListItemRenderer" {
                    out.push(child);
                } else {
                    collect_rows(child, out);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|i| collect_rows(i, out)),
        _ => {}
    }
}

pub(crate) fn at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| match k.parse::<usize>() {
        Ok(i) => v.get(i),
        Err(_) => v.get(*k),
    })
}

pub(crate) fn str_at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    at(v, path).and_then(Value::as_str)
}

pub(crate) fn column_runs(row: &Value, i: usize) -> Vec<&Value> {
    at(
        row,
        &[
            "flexColumns",
            &i.to_string(),
            "musicResponsiveListItemFlexColumnRenderer",
            "text",
            "runs",
        ],
    )
    .and_then(Value::as_array)
    .map(|a| a.iter().collect())
    .unwrap_or_default()
}

pub(crate) fn run_text(r: &Value) -> &str {
    r.get("text").and_then(Value::as_str).unwrap_or("")
}

fn parse_row(row: &Value) -> Option<SearchResult> {
    let video_id = str_at(row, &["playlistItemData", "videoId"]).or_else(|| {
        str_at(
            row,
            &[
                "overlay",
                "musicItemThumbnailOverlayRenderer",
                "content",
                "musicPlayButtonRenderer",
                "playNavigationEndpoint",
                "watchEndpoint",
                "videoId",
            ],
        )
    })?;
    // Builds and checks the link the same way downloads and streams do.
    let clean = source_url::clean(&format!("https://music.youtube.com/watch?v={video_id}")).ok()?;
    let title: String = column_runs(row, 0).into_iter().map(run_text).collect();
    let title = title.trim().to_string();
    if title.is_empty() {
        return None;
    }

    // The second column (and a third, when present) is "Artist • Album •
    // 3:45" for songs and "Channel • 4M views • 5:18" for videos, split by
    // " • " separators. Each part is told apart by its link or its shape.
    let mut runs = column_runs(row, 1);
    let third = column_runs(row, 2);
    if !third.is_empty() {
        runs.push(&SEPARATOR);
        runs.extend(third);
    }
    let mut artist = None;
    let mut album = None;
    let mut duration = None;
    let mut artist_page = None;
    let mut artists = Vec::new();
    let mut release_page = None;
    for (i, part) in runs
        .split(|r| r.is_null() || run_text(r).trim() == "•")
        .enumerate()
    {
        let text: String = part.iter().map(|r| run_text(r)).collect();
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let page = part.iter().find_map(|r| {
            let b = at(r, &["navigationEndpoint", "browseEndpoint"])?;
            let id = b.get("browseId").and_then(Value::as_str).unwrap_or("");
            let page = str_at(
                b,
                &[
                    "browseEndpointContextSupportedConfigs",
                    "browseEndpointContextMusicConfig",
                    "pageType",
                ],
            )
            .unwrap_or("");
            Some(if page.ends_with("_ALBUM") || id.starts_with("MPRE") {
                Part::Album(crate::pages::release_id(crate::pages::Site::Youtube, id).ok())
            } else {
                Part::Artist(crate::pages::artist_id(crate::pages::Site::Youtube, id).ok())
            })
        });
        match page {
            Some(Part::Album(id)) => {
                if album.is_none() {
                    album = Some(text.to_string());
                    release_page = id.map(|id| crate::pages::ReleaseKey {
                        site: crate::pages::Site::Youtube,
                        id,
                    });
                }
            }
            Some(Part::Artist(id)) => {
                if artist.is_none() {
                    artists = credits(part);
                    artist_page = id.map(|id| crate::pages::ArtistKey {
                        site: crate::pages::Site::Youtube,
                        id,
                    });
                    artist = Some(text.to_string());
                }
            }
            None if parse_duration(text).is_some() => duration = parse_duration(text),
            None if is_count(text) || is_year(text) => {}
            None if i == 0 && TYPE_LABELS.contains(&text) => {}
            // Unlinked names are artists too (small artists often have no page).
            None => artist = artist.or(Some(text.to_string())),
        }
    }

    Some(SearchResult {
        url: clean.url,
        source_id: video_id.to_string(),
        title,
        artist,
        album,
        duration,
        cover_url: cover(row),
        artist_page,
        artists,
        release_page,
        ..Default::default()
    })
}

/// An artist line's runs as credits, each linked name with its page. Empty
/// when there's at most one name, since `artist` and `artist_page` say it.
pub(crate) fn credits(runs: &[&Value]) -> Vec<crate::pages::Credit> {
    use crate::pages::{artist_id, ArtistKey, Credit, Site};
    let mut out: Vec<Credit> = runs
        .iter()
        .filter(|r| !run_text(r).is_empty())
        .map(|r| Credit {
            text: run_text(r).to_string(),
            page: at(r, &["navigationEndpoint", "browseEndpoint", "browseId"])
                .and_then(Value::as_str)
                .and_then(|id| artist_id(Site::Youtube, id).ok())
                .map(|id| ArtistKey {
                    site: Site::Youtube,
                    id,
                }),
        })
        .collect();
    if let Some(first) = out.first_mut() {
        first.text = first.text.trim_start().to_string();
    }
    if let Some(last) = out.last_mut() {
        last.text = last.text.trim_end().to_string();
    }
    out.retain(|c| !c.text.is_empty());
    if out.iter().filter(|c| c.page.is_some()).count() == 0 || out.len() < 2 {
        out.clear();
    }
    out
}

enum Part {
    Album(Option<String>),
    Artist(Option<String>),
}

/// Stands for a " • " between the second and third columns.
static SEPARATOR: Value = Value::Null;

/// Labels some rows start with ("Song • Artist • …").
const TYPE_LABELS: &[&str] = &["Song", "Video", "Single", "EP", "Album", "Episode"];

/// "3:45" or "1:02:03" in seconds.
pub fn parse_duration(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    if !(2..=3).contains(&parts.len())
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some(
        parts
            .iter()
            .fold(0.0, |acc, p| acc * 60.0 + p.parse::<f64>().unwrap_or(0.0)),
    )
}

/// "69M plays", "4M views", "381 plays".
pub(crate) fn is_count(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    ["plays", "play", "views", "view"]
        .iter()
        .any(|w| lower.ends_with(&format!(" {w}")))
        && lower.starts_with(|c: char| c.is_ascii_digit())
}

pub(crate) fn is_year(s: &str) -> bool {
    s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit())
}

/// The largest thumbnail, asked for at a size that suits a list row and the
/// now-playing panel.
pub(crate) fn cover(row: &Value) -> Option<String> {
    let thumbs = at(
        row,
        &[
            "thumbnail",
            "musicThumbnailRenderer",
            "thumbnail",
            "thumbnails",
        ],
    )?
    .as_array()?;
    let url = thumbs.last()?.get("url")?.as_str()?;
    if !url.starts_with("https://") {
        return None;
    }
    // Catalog covers are resizable: "...=w120-h120-l90-rj".
    if url.contains("googleusercontent.com") {
        if let Some(i) = url.rfind("=w") {
            return Some(format!("{}=w544-h544-l90-rj", &url[..i]));
        }
    }
    Some(url.to_string())
}

/// Titles-only results from yt-dlp's flat YouTube Music search.
pub fn parse_fallback(v: &Value, limit: usize) -> Vec<SearchResult> {
    let entries = v.get("entries").and_then(Value::as_array);
    let mut out = Vec::new();
    for e in entries.into_iter().flatten() {
        if out.len() >= limit {
            break;
        }
        let Some(id) = e.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Ok(clean) = source_url::clean(&format!("https://music.youtube.com/watch?v={id}"))
        else {
            continue;
        };
        let title = e
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or("Untitled");
        out.push(SearchResult {
            url: clean.url,
            source_id: id.to_string(),
            title: title.to_string(),
            artist: None,
            album: None,
            duration: e.get("duration").and_then(Value::as_f64),
            cover_url: Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")),
            ..Default::default()
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn songs_have_artist_album_and_length() {
        let r = parse(&fixture("ytmusic_songs.json"), 20);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].title, "Weird Fishes / Arpeggi");
        assert_eq!(r[0].artist.as_deref(), Some("Radiohead"));
        assert_eq!(r[0].album.as_deref(), Some("In Rainbows"));
        assert_eq!(
            r[0].release_page.as_ref().map(|k| k.id.as_str()),
            Some("MPREb_R6C9lU4QEg2")
        );
        // One linked name: `artist` and `artist_page` already say it.
        assert!(r[0].artists.is_empty());
        assert_eq!(r[0].duration, Some(319.0));
        assert_eq!(r[0].url, "https://music.youtube.com/watch?v=LUjGtyYEi90");
        assert_eq!(r[0].source_id, "LUjGtyYEi90");
        assert!(r[0]
            .cover_url
            .as_deref()
            .unwrap()
            .ends_with("=w544-h544-l90-rj"));
        // An artist with no page of their own is still the artist.
        assert_eq!(r[1].artist.as_deref(), Some("herr"));
        assert_eq!(r[1].album.as_deref(), Some("Weird Fishes"));
        assert_eq!(r[1].duration, Some(330.0));
        assert_eq!(parse(&fixture("ytmusic_songs.json"), 2).len(), 2);
    }

    #[test]
    fn videos_have_channel_and_length_but_no_album() {
        let r = parse(&fixture("ytmusic_videos.json"), 20);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].title, "Radiohead - Weird Fishes / Arpeggi");
        assert_eq!(r[0].artist.as_deref(), Some("noah2413"));
        assert_eq!(r[0].album, None);
        assert_eq!(r[0].duration, Some(318.0));
        assert!(r[0]
            .cover_url
            .as_deref()
            .unwrap()
            .starts_with("https://i.ytimg.com/"));
        assert_eq!(r[1].artist.as_deref(), Some("Radiohead"));
        assert_eq!(r[2].artist.as_deref(), Some("CITLALLI JARAMAR"));
    }

    #[test]
    fn type_labels_and_counts_are_not_artists() {
        let row = json!({
            "playlistItemData": {"videoId": "AAAAAAAAAAA"},
            "flexColumns": [
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "T"}]}}},
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [
                    {"text": "Song"}, {"text": " • "}, {"text": "A1"}, {"text": " & "}, {"text": "A2"},
                    {"text": " • "}, {"text": "2019"}, {"text": " • "}, {"text": "1:02:03"}
                ]}}}
            ]
        });
        let r = parse(
            &json!({"contents": [{"musicResponsiveListItemRenderer": row}]}),
            5,
        );
        assert_eq!(r[0].artist.as_deref(), Some("A1 & A2"));
        assert_eq!(r[0].duration, Some(3723.0));
        assert_eq!(r[0].cover_url, None);
    }

    #[test]
    fn rows_without_a_valid_video_are_skipped() {
        let rows = json!([
            {"musicResponsiveListItemRenderer": {"flexColumns": []}},
            {"musicResponsiveListItemRenderer": {"playlistItemData": {"videoId": "bad id"}}},
        ]);
        assert!(parse(&rows, 5).is_empty());
        assert!(parse(&json!({"error": {"code": 400}}), 5).is_empty());
    }

    #[test]
    fn fallback_reads_titles_and_builds_a_safe_link() {
        let r = parse_fallback(&fixture("ytmusic_flat.json"), 20);
        assert_eq!(r.len(), 2, "the entry with a bad id is skipped");
        assert_eq!(r[0].title, "Weird Fishes / Arpeggi");
        assert_eq!(r[0].artist, None);
        assert_eq!(
            r[0].cover_url.as_deref(),
            Some("https://i.ytimg.com/vi/LUjGtyYEi90/hqdefault.jpg")
        );
        let u = fallback_url("ac/dc & friends #1", Filter::Songs);
        assert_eq!(
            u,
            "https://music.youtube.com/search?q=ac%2Fdc+%26+friends+%231#songs"
        );
        assert!(fallback_url("x", Filter::Videos).ends_with("#videos"));
    }

    #[test]
    fn the_query_is_sent_as_data() {
        let b = request_body("\"; drop", Filter::Songs);
        assert_eq!(b["query"], "\"; drop");
        assert_eq!(b["context"]["client"]["clientName"], "WEB_REMIX");
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("5:19"), Some(319.0));
        assert_eq!(parse_duration("0:05"), Some(5.0));
        assert_eq!(parse_duration("5"), None);
        assert_eq!(parse_duration("1:2:3:4"), None);
        assert_eq!(parse_duration("a:bc"), None);
    }
}
