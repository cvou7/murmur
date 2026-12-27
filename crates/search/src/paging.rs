//! More results as you scroll.
//!
//! A search keeps what it has found so far and how to ask the site for the
//! next page: YouTube Music's continuation token (only ever one its own last
//! answer gave, never one from a request), or for yt-dlp's SoundCloud search,
//! how many it asked for (it can't skip ahead, so it's asked for more and the
//! new ones are kept).

use serde_json::Value;

/// Most results one list gathers, however far it's scrolled.
pub const MAX_ITEMS: usize = 500;
/// Longest continuation token accepted from YouTube Music.
const MAX_TOKEN: usize = 2048;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// YouTube Music's token for its next page.
    Token(String),
    /// yt-dlp was asked for this many.
    Count(usize),
    /// The site has no more.
    Done,
}

impl Next {
    pub fn has_more(&self) -> bool {
        !matches!(self, Next::Done)
    }
}

/// The token for the next page in a YouTube Music answer, if it has one.
/// Looked for wherever it sits: the older `nextContinuationData` and the
/// newer `continuationCommand` shapes.
pub fn continuation(v: &Value) -> Next {
    fn find(v: &Value) -> Option<&str> {
        match v {
            Value::Object(m) => {
                if let Some(t) = m
                    .get("nextContinuationData")
                    .and_then(|d| d.get("continuation"))
                    .and_then(Value::as_str)
                {
                    return Some(t);
                }
                if let Some(t) = m
                    .get("continuationCommand")
                    .and_then(|d| d.get("token"))
                    .and_then(Value::as_str)
                {
                    return Some(t);
                }
                m.values().find_map(find)
            }
            Value::Array(a) => a.iter().find_map(find),
            _ => None,
        }
    }
    match find(v) {
        Some(t) if valid_token(t) => Next::Token(t.to_string()),
        _ => Next::Done,
    }
}

/// A token is plain URL-safe base64 (sometimes percent-encoded).
pub fn valid_token(t: &str) -> bool {
    !t.is_empty()
        && t.len() <= MAX_TOKEN
        && t.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_=%".contains(&c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tokens_are_found_in_both_shapes_and_checked() {
        let old = json!({"a": [{"continuations": [{"nextContinuationData": {"continuation": "Eq0DEgx-_%3D"}}]}]});
        assert_eq!(continuation(&old), Next::Token("Eq0DEgx-_%3D".into()));
        let new = json!({"x": {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "abc"}}}}});
        assert_eq!(continuation(&new), Next::Token("abc".into()));
        let bad = json!({"nextContinuationData": {"continuation": "a b&c"}});
        assert_eq!(continuation(&bad), Next::Done);
        assert_eq!(continuation(&json!({})), Next::Done);
    }
}
