//! When an address yt-dlp found starts to work.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

/// The longest wait for a new address. Past this it's tried anyway.
pub const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// How long until the addresses in yt-dlp's answer work. YouTube makes new
/// ones wait as long as the advert that would have played first, and says so
/// in `available_at`, in seconds since 1970. yt-dlp's own download waits too.
pub fn opens_in(v: &Value) -> Duration {
    let listed = |k: &str| v.get(k).and_then(Value::as_array).into_iter().flatten();
    let at = listed("requested_downloads")
        .chain(listed("requested_formats"))
        .chain([v])
        .filter_map(|f| f.get("available_at").and_then(Value::as_u64))
        .max();
    let Some(at) = at else {
        return Duration::ZERO;
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Duration::from_secs(at)
        .saturating_sub(now)
        .min(LONGEST_WAIT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_new_address_is_waited_for() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let at = |at: u64| opens_in(&json!({ "requested_downloads": [{ "available_at": at }] }));
        assert!(at(now + 6) > Duration::from_secs(4));
        assert!(at(now + 6) <= Duration::from_secs(6));
        assert_eq!(at(now - 6), Duration::ZERO);
        assert_eq!(at(now + 3600), LONGEST_WAIT);
        // Picture and sound apart: the later of the two.
        let two =
            json!({ "requested_formats": [{ "available_at": now }, { "available_at": now + 9 }] });
        assert!(opens_in(&two) > Duration::from_secs(7));
        assert_eq!(opens_in(&json!({ "url": "x" })), Duration::ZERO);
    }
}
