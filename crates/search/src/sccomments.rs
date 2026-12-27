//! The comments on a SoundCloud song's page: read only,
//! shown below the song on its page like SoundCloud shows them: who wrote
//! it, where in the song, and what.
//!
//! The song's page names the song (`sound.id`) and the key SoundCloud's own
//! site asks its API with (`apiClient`); the comments come from that API
//! the way the site loads them. Only the checked song page and numbers
//! read from it reach the request.

use serde::Serialize;
use serde_json::Value;

use crate::pages::ArtistKey;
use crate::scpages::{artist_key, hydrated, hydration};
use crate::{Search, SearchError};

/// Comments read per request.
const PAGE: usize = 50;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Comment {
    pub id: String,
    pub text: String,
    /// Seconds into the song the comment was left at, when it was left at one.
    pub at: Option<f64>,
    /// When it was written, as the site says ("2024-05-16T12:00:00Z").
    pub created: Option<String>,
    pub author: String,
    pub author_page: Option<ArtistKey>,
    pub avatar: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommentPage {
    pub comments: Vec<Comment>,
    /// How many comments the song has, when the page says.
    pub total: Option<u64>,
    /// Pass back as `offset` for the next page; absent at the end.
    pub next: Option<String>,
}

/// What a song's page says it takes to ask for its comments.
#[derive(Debug, Clone)]
pub struct Keys {
    pub track_id: u64,
    pub client_id: String,
    pub total: Option<u64>,
}

fn plain(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c))
}

/// The song's number and the site's key, from its page.
pub fn keys(html: &str) -> Option<Keys> {
    let h = hydration(html);
    let sound = hydrated(&h, "sound")?;
    let client_id = hydrated(&h, "apiClient")?
        .get("id")
        .and_then(Value::as_str)?
        .to_string();
    if !plain(&client_id, 64) {
        return None;
    }
    Some(Keys {
        track_id: sound.get("id").and_then(Value::as_u64)?,
        client_id,
        total: sound.get("comment_count").and_then(Value::as_u64),
    })
}

/// A page of the API's answer.
pub fn parse(v: &Value) -> (Vec<Comment>, Option<String>) {
    let s = |v: &Value, k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let comments = v
        .get("collection")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let text = s(c, "body")?;
            let user = c.get("user").cloned().unwrap_or(Value::Null);
            Some(Comment {
                id: c
                    .get("id")
                    .map(|i| i.to_string().trim_matches('"').to_string())?,
                text,
                at: c
                    .get("timestamp")
                    .and_then(Value::as_f64)
                    .map(|ms| ms / 1000.0),
                created: s(c, "created_at"),
                author: s(&user, "username").unwrap_or_else(|| "Someone".into()),
                author_page: s(&user, "permalink").and_then(|p| artist_key(&p)),
                avatar: crate::scpages::sized(s(&user, "avatar_url").as_deref(), "t120x120"),
            })
        })
        .collect();
    // "…?offset=1234&limit=50": the offset is all that's kept.
    let next = s(v, "next_href").and_then(|h| {
        let q = h.split_once('?')?.1;
        q.split('&')
            .find_map(|p| p.strip_prefix("offset="))
            .filter(|o| plain(o, 64))
            .map(str::to_string)
    });
    (comments, next)
}

impl Search {
    /// The comments on a SoundCloud song's page (`<name>/<song>`), a page
    /// at a time. `offset` is a previous page's `next`.
    pub async fn sc_comments(
        &self,
        id: &str,
        offset: Option<&str>,
    ) -> Result<CommentPage, SearchError> {
        let id = crate::pages::soundcloud_song_id(id)?;
        if offset.is_some_and(|o| !plain(o, 64)) {
            return Err(SearchError::Failed(
                "that isn't a place in the comments".into(),
            ));
        }
        // The key SoundCloud's site hands out can run out; one fresh read of
        // the song's page and one more try, before it's called a failure.
        let mut body = None;
        let mut used = None;
        for attempt in 0..2 {
            let k = match self.caches().comment_keys.get(&id).filter(|_| attempt == 0) {
                Some(k) => k,
                None => {
                    let html = self
                        .inner
                        .backend
                        .web_page(format!("https://soundcloud.com/{id}"))
                        .await
                        .map_err(|e| {
                            SearchError::Failed(format!("SoundCloud didn't load the song: {e:#}"))
                        })?;
                    let k = keys(&html).ok_or_else(|| {
                        SearchError::Failed(
                            "SoundCloud's page didn't say how to read its comments".into(),
                        )
                    })?;
                    self.caches().comment_keys.put(id.clone(), k.clone());
                    k
                }
            };
            let mut url = format!(
                "https://api-v2.soundcloud.com/tracks/{}/comments?client_id={}&limit={PAGE}&threaded=0",
                k.track_id, k.client_id
            );
            if let Some(o) = offset {
                url.push_str(&format!("&offset={o}"));
            }
            let got = self.inner.backend.web_page(url).await;
            used = Some(k);
            match got {
                Ok(b) => {
                    body = Some(b);
                    break;
                }
                Err(e) if attempt == 1 => {
                    return Err(SearchError::Failed(format!(
                        "SoundCloud didn't load the comments: {e:#}"
                    )))
                }
                Err(_) => {}
            }
        }
        let (Some(body), Some(keys)) = (body, used) else {
            return Err(SearchError::Failed(
                "SoundCloud didn't load the comments".into(),
            ));
        };
        let v: Value = serde_json::from_str(&body)
            .map_err(|_| SearchError::Failed("SoundCloud's comments weren't readable".into()))?;
        let (comments, next) = parse(&v);
        Ok(CommentPage {
            comments,
            total: keys.total,
            next,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_gives_the_song_and_the_key() {
        let html = r#"<script>window.__sc_hydration = [
          {"hydratable":"apiClient","data":{"id":"AbC123xyz","isExpiring":false}},
          {"hydratable":"sound","data":{"id":987654,"comment_count":42,"title":"x"}}];</script>"#;
        let k = keys(html).unwrap();
        assert_eq!(
            (k.track_id, k.client_id.as_str(), k.total),
            (987654, "AbC123xyz", Some(42))
        );
        assert!(keys(&html.replace("AbC123xyz", "a&b=c")).is_none());
    }

    #[test]
    fn comments_read_like_the_site_shows_them() {
        let v: Value = serde_json::from_str(
            r#"{"collection":[
              {"id":1,"body":" so good ","timestamp":62500,"created_at":"2024-05-16T12:00:00Z",
               "user":{"username":"fan","permalink":"Fan","avatar_url":"https://i1.sndcdn.com/avatars-x-large.jpg"}},
              {"id":2,"body":"hi","timestamp":null,"user":{"username":"b"}},
              {"id":3,"body":"  "}],
             "next_href":"https://api-v2.soundcloud.com/tracks/1/comments?offset=555&limit=50&threaded=0"}"#,
        )
        .unwrap();
        let (c, next) = parse(&v);
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].text.as_str(), c[0].at), ("so good", Some(62.5)));
        assert_eq!(c[0].author_page.as_ref().unwrap().id, "fan");
        assert!(c[0].avatar.as_ref().unwrap().contains("t120x120"));
        assert_eq!(c[1].at, None);
        assert_eq!(next.as_deref(), Some("555"));
    }
}
