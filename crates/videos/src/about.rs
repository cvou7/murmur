//! An upload's real title and channel, from YouTube's oEmbed address (the
//! one other sites use to show a link's preview).

use std::time::Duration;

use murmur_core::module::BoxFuture;
use serde_json::Value;

pub trait About: Send + Sync {
    /// `(title, channel)`; None when YouTube won't describe the upload.
    fn about(&self, video_id: String) -> BoxFuture<'_, anyhow::Result<Option<(String, String)>>>;
}

pub struct OEmbed(reqwest::Client);

impl OEmbed {
    pub fn new() -> anyhow::Result<OEmbed> {
        Ok(OEmbed(
            reqwest::Client::builder()
                .timeout(Duration::from_secs(15))
                .build()?,
        ))
    }
}

impl About for OEmbed {
    fn about(&self, id: String) -> BoxFuture<'_, anyhow::Result<Option<(String, String)>>> {
        Box::pin(async move {
            let res = self
                .0
                .get("https://www.youtube.com/oembed")
                .query(&[
                    ("format", "json"),
                    ("url", &format!("https://www.youtube.com/watch?v={id}")),
                ])
                .send()
                .await?;
            // Private, gone, or not to be shown elsewhere.
            if matches!(res.status().as_u16(), 400 | 401 | 403 | 404) {
                return Ok(None);
            }
            let v: Value = res.error_for_status()?.json().await?;
            let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
            Ok(s("title").zip(s("author_name")))
        })
    }
}
