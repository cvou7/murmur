//! Last.fm's web API (https://www.last.fm/api): signing, the few calls
//! Murmur makes, and reading what comes back.

use std::time::Duration;

use serde_json::Value;

pub const DEFAULT_BASE: &str = "https://ws.audioscrobbler.com/2.0/";
/// Where the user approves Murmur, in the browser.
pub const AUTH_URL: &str = "https://www.last.fm/api/auth/";
/// Most scrobbles one request carries.
pub const BATCH: usize = 50;
/// Last.fm ignores scrobbles older than this.
pub const MAX_AGE_SECS: i64 = 14 * 24 * 3600;

#[derive(Debug, Clone, PartialEq)]
pub enum ApiError {
    /// Couldn't reach Last.fm, or it answered badly. Worth trying again later.
    Network(String),
    /// Last.fm said no, with its error code (https://www.last.fm/api/errorcodes).
    Api { code: i64, message: String },
}

impl ApiError {
    /// Trying again later can help (Last.fm busy, rate limited, offline).
    pub fn is_temporary(&self) -> bool {
        match self {
            ApiError::Network(_) => true,
            ApiError::Api { code, .. } => matches!(code, 8 | 11 | 16 | 29),
        }
    }

    /// The saved session is no longer good: connect again.
    pub fn is_session_gone(&self) -> bool {
        matches!(self, ApiError::Api { code: 9, .. })
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Network(m) => write!(f, "couldn't reach Last.fm: {m}"),
            ApiError::Api { message, .. } => write!(f, "Last.fm says: {message}"),
        }
    }
}

/// The request signature: every parameter but `format`, sorted by name,
/// each name followed by its value, then the shared secret, as an MD5 hash.
pub fn sign(params: &[(String, String)], secret: &str) -> String {
    let mut p: Vec<&(String, String)> = params
        .iter()
        .filter(|(k, _)| k != "format" && k != "callback")
        .collect();
    p.sort_by(|a, b| a.0.cmp(&b.0));
    let mut s = String::new();
    for (k, v) in p {
        s.push_str(k);
        s.push_str(v);
    }
    s.push_str(secret);
    format!("{:x}", md5::compute(s.as_bytes()))
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
}

impl Client {
    pub fn new(base: &str) -> Client {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(25))
            .user_agent(concat!("Murmur/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("an HTTP client");
        Client {
            http,
            base: base.to_string(),
        }
    }

    /// One call. Calls that change something (and `auth.getSession`) are
    /// signed and sent as a form body, so keys never end up in a URL.
    pub async fn call(
        &self,
        method: &str,
        api_key: &str,
        secret: Option<&str>,
        mut params: Vec<(String, String)>,
        write: bool,
    ) -> Result<Value, ApiError> {
        params.push(("method".into(), method.into()));
        params.push(("api_key".into(), api_key.into()));
        if let Some(secret) = secret {
            let sig = sign(&params, secret);
            params.push(("api_sig".into(), sig));
        }
        params.push(("format".into(), "json".into()));
        let req = if write {
            self.http.post(&self.base).form(&params)
        } else {
            self.http.get(&self.base).query(&params)
        };
        let resp = req
            .send()
            .await
            .map_err(|e| ApiError::Network(e.without_url().to_string()))?;
        let status = resp.status();
        let body: Value = resp.json().await.map_err(|_| {
            ApiError::Network(format!("an answer Murmur can't read (HTTP {status})"))
        })?;
        if let Some(code) = body.get("error").and_then(Value::as_i64) {
            return Err(ApiError::Api {
                code,
                message: body
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("an error")
                    .to_string(),
            });
        }
        if !status.is_success() {
            return Err(ApiError::Network(format!("HTTP {status}")));
        }
        Ok(body)
    }
}

/// A song to send.
#[derive(Debug, Clone, PartialEq)]
pub struct Scrobble {
    pub ts: i64,
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
    pub duration: Option<i64>,
}

fn song_params(s: &Scrobble, i: Option<usize>) -> Vec<(String, String)> {
    let k = |n: &str| match i {
        Some(i) => format!("{n}[{i}]"),
        None => n.to_string(),
    };
    let mut p = vec![
        (k("artist"), s.artist.clone()),
        (k("track"), s.title.clone()),
    ];
    if let Some(a) = s.album.as_ref().filter(|a| !a.is_empty()) {
        p.push((k("album"), a.clone()));
    }
    if let Some(d) = s.duration.filter(|d| *d > 0) {
        p.push((k("duration"), d.to_string()));
    }
    p
}

pub fn now_playing_params(s: &Scrobble, session: &str) -> Vec<(String, String)> {
    let mut p = song_params(s, None);
    p.push(("sk".into(), session.into()));
    p
}

pub fn scrobble_params(batch: &[Scrobble], session: &str) -> Vec<(String, String)> {
    let mut p = Vec::new();
    for (i, s) in batch.iter().enumerate() {
        p.extend(song_params(s, Some(i)));
        p.push((format!("timestamp[{i}]"), s.ts.to_string()));
    }
    p.push(("sk".into(), session.into()));
    p
}

/// What Last.fm made of each scrobble of a batch, in order: `None` when it
/// took it, or its reason for ignoring it.
pub fn read_scrobbles(body: &Value, sent: usize) -> Vec<Option<String>> {
    let list = match body.pointer("/scrobbles/scrobble") {
        Some(Value::Array(a)) => a.clone(),
        // One scrobble comes back as an object, not a list of one.
        Some(o @ Value::Object(_)) => vec![o.clone()],
        _ => Vec::new(),
    };
    (0..sent)
        .map(|i| {
            let item = list.get(i)?;
            let code = item
                .pointer("/ignoredMessage/code")
                .and_then(|c| {
                    c.as_str()
                        .map(str::to_string)
                        .or_else(|| c.as_i64().map(|n| n.to_string()))
                })
                .unwrap_or_else(|| "0".into());
            if code == "0" {
                return None;
            }
            let text = item
                .pointer("/ignoredMessage/#text")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty());
            Some(match text {
                Some(t) => t.to_string(),
                None => "Last.fm ignored it".to_string(),
            })
        })
        .collect()
}

/// One entry of the user's listening history.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryItem {
    pub uts: i64,
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
    pub mbid: Option<String>,
}

/// One page of `user.getRecentTracks`: the plays on it (not the song playing
/// right now) and how many pages there are.
pub fn read_history(body: &Value) -> (Vec<HistoryItem>, u32) {
    let pages = body
        .pointer("/recenttracks/@attr/totalPages")
        .and_then(|v| {
            v.as_str()
                .and_then(|s| s.parse().ok())
                .or_else(|| v.as_u64())
        })
        .unwrap_or(1) as u32;
    let list = match body.pointer("/recenttracks/track") {
        Some(Value::Array(a)) => a.clone(),
        Some(o @ Value::Object(_)) => vec![o.clone()],
        _ => Vec::new(),
    };
    let text = |v: &Value, p: &str| {
        v.pointer(p)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let items = list
        .iter()
        .filter_map(|t| {
            let uts: i64 = t.pointer("/date/uts")?.as_str()?.parse().ok()?;
            Some(HistoryItem {
                uts,
                artist: text(t, "/artist/#text").or_else(|| text(t, "/artist/name"))?,
                title: text(t, "/name")?,
                album: text(t, "/album/#text"),
                mbid: text(t, "/mbid"),
            })
        })
        .collect();
    (items, pages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn p(k: &str, v: &str) -> (String, String) {
        (k.to_string(), v.to_string())
    }

    #[test]
    fn the_signature_follows_lastfms_recipe() {
        // Sorted by name, names glued to values, secret last, `format` left out.
        let params = vec![
            p("method", "auth.getSession"),
            p("api_key", "abc"),
            p("token", "t"),
            p("format", "json"),
        ];
        let want = format!(
            "{:x}",
            md5::compute(b"api_keyabcmethodauth.getSessiontokentSECRET")
        );
        assert_eq!(sign(&params, "SECRET"), want);
    }

    #[test]
    fn batch_keys_are_numbered_and_sorted_with_their_brackets() {
        let s = Scrobble {
            ts: 5,
            artist: "A".into(),
            title: "T".into(),
            album: Some("Al".into()),
            duration: Some(200),
        };
        let batch = scrobble_params(&[s.clone(), s], "SK");
        let keys: Vec<&str> = batch.iter().map(|(k, _)| k.as_str()).collect();
        assert!(
            keys.contains(&"artist[1]") && keys.contains(&"timestamp[0]") && keys.contains(&"sk")
        );
        let mut empty_album = Scrobble {
            ts: 1,
            artist: "A".into(),
            title: "T".into(),
            album: Some(String::new()),
            duration: Some(0),
        };
        assert_eq!(
            song_params(&empty_album, None).len(),
            2,
            "empty album and no length aren't sent"
        );
        empty_album.album = None;
        assert_eq!(song_params(&empty_album, None).len(), 2);
    }

    #[test]
    fn scrobble_answers_with_one_or_many_items() {
        let many = json!({"scrobbles": {"scrobble": [
            {"ignoredMessage": {"code": "0", "#text": ""}},
            {"ignoredMessage": {"code": "1", "#text": "Artist was ignored"}}
        ]}});
        assert_eq!(
            read_scrobbles(&many, 2),
            vec![None, Some("Artist was ignored".to_string())]
        );
        let one =
            json!({"scrobbles": {"scrobble": {"ignoredMessage": {"code": "0", "#text": ""}}}});
        assert_eq!(read_scrobbles(&one, 1), vec![None]);
    }

    #[test]
    fn history_skips_the_song_playing_now_and_reads_one_track_pages() {
        let body = json!({"recenttracks": {"@attr": {"totalPages": "3"}, "track": [
            {"name": "Now", "artist": {"#text": "A"}, "@attr": {"nowplaying": "true"}},
            {"name": "Song", "artist": {"#text": "A"}, "album": {"#text": ""}, "mbid": "", "date": {"uts": "1700000000"}}
        ]}});
        let (items, pages) = read_history(&body);
        assert_eq!(pages, 3);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].uts, 1_700_000_000);
        assert_eq!(items[0].album, None);
        let single = json!({"recenttracks": {"track": {"name": "S", "artist": {"#text": "A"}, "date": {"uts": "5"}}}});
        assert_eq!(read_history(&single).0.len(), 1);
    }
}
