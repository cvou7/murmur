//! ListenBrainz's web API (https://listenbrainz.readthedocs.io): the few
//! calls Murmur makes, and reading what comes back. The user's user token
//! (from listenbrainz.org/settings) goes in an `Authorization` header, never
//! a URL.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::{json, Value};

pub const DEFAULT_BASE: &str = "https://api.listenbrainz.org";
/// Most listens one submit request carries.
pub const BATCH: usize = 50;
/// Most listens one history request asks for (the API's own maximum).
pub const PAGE: u32 = 1000;

#[derive(Debug, Clone, PartialEq)]
pub enum ApiError {
    /// Couldn't reach ListenBrainz, or it answered badly: try again later.
    Network(String),
    /// ListenBrainz said no, with its HTTP status.
    Api { status: u16, message: String },
}

impl ApiError {
    pub fn is_temporary(&self) -> bool {
        match self {
            ApiError::Network(_) => true,
            ApiError::Api { status, .. } => *status == 429 || *status >= 500,
        }
    }

    /// The token is wrong or was taken back.
    pub fn is_token_bad(&self) -> bool {
        matches!(self, ApiError::Api { status: 401, .. })
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Network(m) => write!(f, "couldn't reach ListenBrainz: {m}"),
            ApiError::Api { message, .. } => write!(f, "ListenBrainz says: {message}"),
        }
    }
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
}

impl Client {
    pub fn new(base: &str) -> Client {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("Murmur/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("an HTTP client");
        Client {
            http,
            base: base.trim_end_matches('/').to_string(),
        }
    }

    async fn send(
        &self,
        req: reqwest::RequestBuilder,
        token: Option<&str>,
    ) -> Result<Value, ApiError> {
        let req = match token {
            Some(t) => req.header("Authorization", format!("Token {t}")),
            None => req,
        };
        let resp = req
            .send()
            .await
            .map_err(|e| ApiError::Network(e.without_url().to_string()))?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let message = body
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("HTTP {status}"));
            return Err(ApiError::Api {
                status: status.as_u16(),
                message,
            });
        }
        Ok(body)
    }

    /// The user name a token belongs to, or an error if it isn't valid.
    pub async fn validate(&self, token: &str) -> Result<String, ApiError> {
        let body = self
            .send(
                self.http.get(format!("{}/1/validate-token", self.base)),
                Some(token),
            )
            .await?;
        match (
            body.get("valid").and_then(Value::as_bool),
            body.get("user_name").and_then(Value::as_str),
        ) {
            (Some(true), Some(u)) => Ok(u.to_string()),
            _ => Err(ApiError::Api {
                status: 401,
                message: "that token isn't valid".into(),
            }),
        }
    }

    pub async fn submit(
        &self,
        token: &str,
        listen_type: &str,
        payload: Vec<Value>,
    ) -> Result<(), ApiError> {
        let body = json!({ "listen_type": listen_type, "payload": payload });
        self.send(
            self.http
                .post(format!("{}/1/submit-listens", self.base))
                .json(&body),
            Some(token),
        )
        .await
        .map(|_| ())
    }

    /// Listens of `user`, newest first, between the two times (both optional, exclusive).
    pub async fn listens(
        &self,
        user: &str,
        min_ts: Option<i64>,
        max_ts: Option<i64>,
    ) -> Result<Value, ApiError> {
        let mut q = vec![("count".to_string(), PAGE.to_string())];
        if let Some(t) = min_ts {
            q.push(("min_ts".into(), t.to_string()));
        }
        if let Some(t) = max_ts {
            q.push(("max_ts".into(), t.to_string()));
        }
        let url = format!("{}/1/user/{}/listens", self.base, percent(user));
        self.send(self.http.get(url).query(&q), None).await
    }

    /// How often `user` has played each artist, all time: the artists they
    /// played most, at most 1000. ListenBrainz works these out about daily.
    pub async fn top_artists(&self, user: &str) -> Result<Value, ApiError> {
        let url = format!("{}/1/stats/user/{}/artists", self.base, percent(user));
        let q = [("range", "all_time"), ("count", "1000")];
        self.send(self.http.get(url).query(&q), None).await
    }

    /// How many people have played an artist.
    pub async fn popularity(&self, mbid: &str) -> Result<Value, ApiError> {
        let req = self
            .http
            .post(format!("{}/1/popularity/artist", self.base))
            .json(&json!({ "artist_mbids": [mbid] }));
        self.send(req, None).await
    }
}

fn percent(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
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

/// One listen as ListenBrainz takes it. `playing_now` listens carry no time.
pub fn listen(s: &Scrobble, with_time: bool) -> Value {
    let mut meta = json!({ "artist_name": s.artist, "track_name": s.title });
    if let Some(a) = s.album.as_ref().filter(|a| !a.is_empty()) {
        meta["release_name"] = json!(a);
    }
    let mut info = json!({ "media_player": "Murmur", "submission_client": "Murmur" });
    if let Some(d) = s.duration.filter(|d| *d > 0) {
        info["duration_ms"] = json!(d * 1000);
    }
    meta["additional_info"] = info;
    if with_time {
        json!({ "listened_at": s.ts, "track_metadata": meta })
    } else {
        json!({ "track_metadata": meta })
    }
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

/// The listens of one page, and the oldest time on it (where the next page
/// starts).
pub fn read_listens(body: &Value) -> (Vec<HistoryItem>, Option<i64>) {
    let list = body
        .pointer("/payload/listens")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let text = |v: &Value, p: &str| {
        v.pointer(p)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let oldest = list
        .iter()
        .filter_map(|l| l.get("listened_at").and_then(Value::as_i64))
        .min();
    let items = list
        .iter()
        .filter_map(|l| {
            Some(HistoryItem {
                uts: l.get("listened_at")?.as_i64()?,
                artist: text(l, "/track_metadata/artist_name")?,
                title: text(l, "/track_metadata/track_name")?,
                album: text(l, "/track_metadata/release_name"),
                mbid: None,
            })
        })
        .collect();
    (items, oldest)
}

/// The user's plays per artist, by MusicBrainz ID, and when ListenBrainz
/// counted them. Artists it has no ID for are left out: a name isn't certain.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArtistPlays {
    pub plays: HashMap<String, u64>,
    pub as_of: Option<i64>,
}

pub fn read_top_artists(body: &Value) -> ArtistPlays {
    let mut out = ArtistPlays {
        as_of: body
            .pointer("/payload/last_updated")
            .and_then(Value::as_i64),
        ..Default::default()
    };
    for a in body
        .pointer("/payload/artists")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let (Some(id), Some(n)) = (
            a.get("artist_mbid").and_then(Value::as_str),
            a.get("listen_count").and_then(Value::as_u64),
        ) {
            *out.plays.entry(id.to_ascii_lowercase()).or_default() += n;
        }
    }
    out
}

/// The number of listeners, when ListenBrainz has one for this artist.
pub fn read_listeners(body: &Value, mbid: &str) -> Option<u64> {
    body.as_array()?
        .iter()
        .find(|a| a.get("artist_mbid").and_then(Value::as_str) == Some(mbid))?
        .get("total_user_count")?
        .as_u64()
        .filter(|n| *n > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listen_has_names_length_and_who_sent_it() {
        let s = Scrobble {
            ts: 5,
            artist: "A".into(),
            title: "T".into(),
            album: Some("Al".into()),
            duration: Some(200),
        };
        let v = listen(&s, true);
        assert_eq!(v["listened_at"], 5);
        assert_eq!(v["track_metadata"]["release_name"], "Al");
        assert_eq!(
            v["track_metadata"]["additional_info"]["duration_ms"],
            200_000
        );
        assert_eq!(
            v["track_metadata"]["additional_info"]["media_player"],
            "Murmur"
        );
        assert!(
            listen(&s, false).get("listened_at").is_none(),
            "playing now has no time"
        );
    }

    #[test]
    fn history_reads_names_and_finds_where_the_next_page_starts() {
        let body = json!({"payload": {"listens": [
            {"listened_at": 30, "track_metadata": {"artist_name": "A", "track_name": "X", "release_name": ""}},
            {"listened_at": 20, "track_metadata": {"artist_name": "B", "track_name": "Y", "release_name": "R"}},
            {"listened_at": 10, "track_metadata": {"artist_name": "", "track_name": "Z"}}
        ]}});
        let (items, oldest) = read_listens(&body);
        assert_eq!(items.len(), 2, "a listen with no artist can't be matched");
        assert_eq!(items[1].album.as_deref(), Some("R"));
        assert_eq!(oldest, Some(10));
    }

    #[test]
    fn user_names_are_escaped_in_the_address() {
        assert_eq!(percent("a b/c"), "a%20b%2Fc");
    }
}
