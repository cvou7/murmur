//! Reading YouTube Music: the few questions modules ask it, and how its
//! answers are read. Used by Find duplicates (the song behind a saved music
//! video) and by the videos module (the music video of a song).
//!
//! These are the requests YouTube Music's own web page makes, without an
//! account. A module asks sparingly: asked too much, the site answers "No
//! results" for songs it has, then refuses.

use std::time::Duration;

use serde_json::{json, Value};

use crate::module::BoxFuture;
use crate::names::{self, tidy};

const BASE: &str = "https://music.youtube.com/youtubei/v1";
const CLIENT_VERSION: &str = "1.20260707.12.00";
const WEB_VERSION: &str = "2.20260707.00.00";
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";
const TIMEOUT: Duration = Duration::from_secs(15);

/// The Songs filter of the search.
pub const SONGS: &str = "EgWKAQIIAWoKEAoQAxAEEAkQBQ==";
/// The Videos filter of the search.
pub const VIDEOS: &str = "EgWKAQIQAWoKEAoQAxAEEAkQBQ==";

/// The questions asked of YouTube Music. Tests answer from fixtures.
pub trait Site: Send + Sync {
    /// The player's answer for one video.
    fn player(&self, video_id: String) -> BoxFuture<'_, anyhow::Result<Value>>;
    /// A search, with one of the filters above or none.
    fn search(
        &self,
        query: String,
        filter: Option<&'static str>,
    ) -> BoxFuture<'_, anyhow::Result<Value>>;
    /// YouTube's own search, which says whose channel each upload is on.
    /// Empty unless the site asked has one.
    fn web_search(&self, _query: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { Ok(Value::Null) })
    }
}

pub struct Live(reqwest::Client);

impl Live {
    pub fn new() -> anyhow::Result<Live> {
        Ok(Live(
            reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .timeout(TIMEOUT)
                .build()?,
        ))
    }

    async fn post(&self, endpoint: &str, mut body: Value) -> anyhow::Result<Value> {
        body["context"] = json!({ "client": {
            "clientName": "WEB_REMIX", "clientVersion": CLIENT_VERSION, "hl": "en", "gl": "US",
        }});
        let res = self
            .0
            .post(format!("{BASE}/{endpoint}?prettyPrint=false"))
            .header("Origin", "https://music.youtube.com")
            .header("X-YouTube-Client-Name", "67")
            .header("X-YouTube-Client-Version", CLIENT_VERSION)
            .json(&body)
            .send()
            .await?;
        if !res.status().is_success() {
            anyhow::bail!("YouTube Music answered {}", res.status());
        }
        Ok(res.json().await?)
    }
}

impl Site for Live {
    fn player(&self, id: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move {
            self.post(
                "next",
                // The song alone, without a radio: a radio's queue has the
                // video's title from YouTube, not YouTube Music's own.
                json!({ "videoId": id }),
            )
            .await
        })
    }

    fn search(
        &self,
        query: String,
        filter: Option<&'static str>,
    ) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move {
            let mut body = json!({ "query": query });
            if let Some(f) = filter {
                body["params"] = json!(f);
            }
            self.post("search", body).await
        })
    }

    fn web_search(&self, query: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move {
            let res = self
                .0
                .post("https://www.youtube.com/youtubei/v1/search?prettyPrint=false")
                .header("Origin", "https://www.youtube.com")
                .header("X-YouTube-Client-Name", "1")
                .header("X-YouTube-Client-Version", WEB_VERSION)
                .json(&json!({ "query": query, "context": { "client": {
                    "clientName": "WEB", "clientVersion": WEB_VERSION, "hl": "en", "gl": "US",
                }}}))
                .send()
                .await?;
            if !res.status().is_success() {
                anyhow::bail!("YouTube answered {}", res.status());
            }
            Ok(res.json().await?)
        })
    }
}

/// What the player says about one link.
#[derive(Debug, Clone, PartialEq)]
pub struct Playing {
    pub is_video: bool,
    pub title: String,
    pub artists: Vec<String>,
    /// The artists' pages.
    pub pages: Vec<String>,
    pub duration: Option<f64>,
}

pub fn id_ok(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

pub fn find<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                if k == key {
                    out.push(x);
                }
                find(x, key, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| find(x, key, out)),
        _ => {}
    }
}

pub fn first<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    let mut out = Vec::new();
    find(v, key, &mut out);
    out.into_iter().next()
}

pub fn runs(v: Option<&Value>) -> &[Value] {
    v.and_then(|v| v.get("runs"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

pub fn text(r: &Value) -> &str {
    r.get("text").and_then(Value::as_str).unwrap_or("")
}

pub fn seconds(s: &str) -> Option<f64> {
    let parts: Vec<u32> = s
        .trim()
        .split(':')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    (2..=3)
        .contains(&parts.len())
        .then(|| parts.iter().fold(0.0, |t, p| t * 60.0 + f64::from(*p)))
}

/// Artists, album and length from a "Artist & Artist • Album • 3:12" line.
pub fn line(rs: &[Value]) -> (Vec<String>, Option<String>, Option<f64>) {
    let (mut artists, mut album, mut length) = (Vec::new(), None, None);
    for part in rs.split(|r| text(r).trim() == "•") {
        let joined: String = part.iter().map(text).collect();
        if let Some(d) = seconds(&joined) {
            length = Some(d);
            continue;
        }
        let kind = |r: &Value| {
            first(r, "pageType")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        if let Some(r) = part.iter().find(|r| kind(r).ends_with("_ALBUM")) {
            album = Some(tidy(text(r))).filter(|a| !a.is_empty());
        } else if artists.is_empty() && !matches!(joined.trim(), "Song" | "Video") {
            artists = part
                .iter()
                .map(|r| tidy(text(r)))
                .filter(|t| !matches!(t.as_str(), "" | "," | "&" | "x" | "and"))
                .collect();
        }
    }
    (names::dedupe(artists), album, length)
}

/// The artist pages a line links to.
pub fn pages(rs: &[Value]) -> Vec<String> {
    rs.iter()
        .filter(|r| {
            first(r, "pageType")
                .and_then(Value::as_str)
                .is_some_and(|k| k.ends_with("_ARTIST"))
        })
        .filter_map(|r| first(r, "browseId")?.as_str().map(str::to_string))
        .collect()
}

/// The picture at a useful size (YouTube Music links end in "=w60-h60…").
pub fn cover(v: &Value) -> Option<String> {
    let url = first(v, "thumbnails")?
        .as_array()?
        .last()?
        .get("url")?
        .as_str()
        .filter(|u| u.starts_with("https://"))?;
    Some(match url.rfind("=w") {
        Some(i) => format!("{}=w544-h544-l90-rj", &url[..i]),
        None => url.to_string(),
    })
}

pub fn link(id: &str) -> String {
    format!("https://music.youtube.com/watch?v={id}")
}

/// One entry of the player's queue.
pub struct Entry<'a> {
    pub id: &'a str,
    /// `MUSIC_VIDEO_TYPE_ATV` for a song; `…_OMV` and `…_UGC` for videos.
    pub kind: &'a str,
    pub v: &'a Value,
}

pub fn entry(v: &Value) -> Option<Entry<'_>> {
    let v = v.get("playlistPanelVideoRenderer")?;
    Some(Entry {
        id: v
            .get("videoId")
            .and_then(Value::as_str)
            .filter(|i| id_ok(i))?,
        kind: v
            .get("navigationEndpoint")
            .and_then(|n| first(n, "musicVideoType"))
            .and_then(Value::as_str)
            .unwrap_or(""),
        v,
    })
}

pub fn is_video(e: &Entry<'_>) -> bool {
    match e.kind {
        "MUSIC_VIDEO_TYPE_OMV" | "MUSIC_VIDEO_TYPE_UGC" => true,
        // Not said: a video's line has its views where a song's has its album.
        "" => runs(e.v.get("longBylineText"))
            .iter()
            .any(|r| text(r).ends_with(" views")),
        _ => false,
    }
}

/// What the player says about `video_id`. `None` when the answer doesn't
/// name it.
pub fn read_player(v: &Value, video_id: &str) -> Option<Playing> {
    let e = named(v, video_id)?;
    let by = runs(e.v.get("longBylineText"));
    Some(Playing {
        is_video: is_video(&e),
        title: tidy(&runs(e.v.get("title")).iter().map(text).collect::<String>()),
        artists: line(by).0,
        pages: pages(by),
        duration: runs(e.v.get("lengthText"))
            .first()
            .and_then(|r| seconds(text(r))),
    })
}

/// The player's entry for `video_id` among what it answered.
fn named<'a>(v: &'a Value, video_id: &str) -> Option<Entry<'a>> {
    let mut lists = Vec::new();
    find(v, "contents", &mut lists);
    lists
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(entry)
        .find(|e| e.id == video_id)
}

/// What kind of upload the player says `video_id` is, such as
/// `MUSIC_VIDEO_TYPE_OMV`; empty when it doesn't say.
pub fn kind_of<'a>(v: &'a Value, video_id: &str) -> Option<&'a str> {
    named(v, video_id).map(|e| e.kind)
}
