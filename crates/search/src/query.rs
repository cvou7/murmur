//! What a search query may be.
//!
//! The query is the only value from a request that reaches yt-dlp or a site,
//! so it's normalized here first: control characters go, whitespace is
//! collapsed, and the length is capped.

/// Longest query accepted, in characters.
pub const MAX_LEN: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueryError {
    #[error("type something to search for")]
    Empty,
    #[error("searches are limited to {MAX_LEN} characters")]
    TooLong,
}

pub fn normalize(raw: &str) -> Result<String, QueryError> {
    let q = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if q.is_empty() {
        return Err(QueryError::Empty);
    }
    if q.chars().count() > MAX_LEN {
        return Err(QueryError::TooLong);
    }
    Ok(q)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_and_control_characters_are_cleaned() {
        assert_eq!(
            normalize("  radiohead \t weird\nfishes ").unwrap(),
            "radiohead weird fishes"
        );
        assert_eq!(normalize("a\u{0}b").unwrap(), "a b");
        assert_eq!(normalize(" \n "), Err(QueryError::Empty));
        assert_eq!(normalize(&"x".repeat(MAX_LEN)).unwrap().len(), MAX_LEN);
        assert_eq!(
            normalize(&"x".repeat(MAX_LEN + 1)),
            Err(QueryError::TooLong)
        );
        // Japanese counts by character, not byte.
        assert!(normalize(&"音".repeat(MAX_LEN)).is_ok());
    }
}
