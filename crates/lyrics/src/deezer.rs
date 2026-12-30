//! Deezer's free public search, for the name a song was released under. No
//! key, no sign-in; its lyrics aren't used.

use std::time::Duration;

use murmur_core::names::tidy;
use serde_json::Value;

use crate::ytm::Release;

pub const DEFAULT_BASE: &str = "https://api.deezer.com";
const TIMEOUT: Duration = Duration::from_secs(15);

pub fn parse(v: &Value) -> Vec<Release> {
    let text = |v: &Value| v.as_str().map(tidy).filter(|t| !t.is_empty());
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(Release {
                video_id: None,
                title: text(&r["title"])?,
                artist: text(&r["artist"]["name"])?,
                album: text(&r["album"]["title"]),
                duration: r["duration"].as_f64().filter(|d| *d > 0.0),
            })
        })
        .collect()
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
}

impl Client {
    pub fn new(base: &str) -> Client {
        Client {
            http: reqwest::Client::builder()
                .user_agent(crate::lrclib::USER_AGENT)
                .timeout(TIMEOUT)
                .build()
                .expect("HTTP client builds"),
            base: base.trim_end_matches('/').to_string(),
        }
    }

    pub async fn search(&self, words: &str) -> anyhow::Result<Vec<Release>> {
        // Quotes would make it a strict search, which misses small artists.
        let words = words.replace('"', " ");
        let res = self
            .http
            .get(format!("{}/search", self.base))
            .query(&[("q", words.as_str()), ("limit", "15")])
            .send()
            .await?
            .error_for_status()?;
        Ok(parse(&res.json().await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_songs() {
        let v = serde_json::json!({"data": [
            {"title": "2010 Justin Bieber", "duration": 112, "artist": {"name": "Lucy Bedroque"}, "album": {"title": "Unmusique"}},
            {"title": "", "artist": {"name": "x"}}
        ]});
        let r = parse(&v);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].duration, Some(112.0));
        assert_eq!(r[0].artist, "Lucy Bedroque");
    }
}
