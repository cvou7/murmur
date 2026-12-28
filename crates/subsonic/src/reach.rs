//! What phone apps can reach in Murmur.
//!
//! This module holds the key that opens every one of the app's routes, and a
//! phone decides what it's asked to do. So each route it may call is named
//! here, and a call to any other never leaves the module: whatever a phone
//! sends, it can't get at files, downloads, settings or the player.

/// Whether a call this module makes is one phone apps need. A `#` stands for
/// a number.
pub fn allowed(method: &str, path: &str) -> bool {
    const ROUTES: &[(&str, &str)] = &[
        ("GET", "/api/artists/credits"),
        ("GET", "/api/autoplaylists"),
        ("GET", "/api/autoplaylists/#"),
        ("GET", "/api/autoplaylists/#/picture"),
        ("GET", "/api/library"),
        ("POST", "/api/library/scan"),
        ("GET", "/api/lyrics/song"),
        ("GET", "/api/playback/plays/counts"),
        ("POST", "/api/playback/plays/elsewhere"),
        ("GET", "/api/playlists"),
        ("POST", "/api/playlists"),
        ("GET", "/api/playlists/#"),
        ("PATCH", "/api/playlists/#"),
        ("DELETE", "/api/playlists/#"),
        ("GET", "/api/playlists/#/picture"),
        ("POST", "/api/playlists/#/tracks"),
        ("POST", "/api/playlists/#/entries/remove"),
        ("POST", "/api/playlists/#/entries/order"),
        ("GET", "/api/ratings"),
        ("POST", "/api/ratings"),
        // Where a song's cover may send on to.
        ("GET", "/api/search/cover"),
        ("GET", "/api/tracks/#/cover"),
    ];
    let path = path.split('?').next().unwrap_or("");
    ROUTES.iter().any(|(m, r)| *m == method && fits(r, path))
}

fn fits(route: &str, path: &str) -> bool {
    let (mut a, mut b) = (route.split('/'), path.split('/'));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some("#"), Some(n)) => {
                if n.is_empty() || !n.bytes().all(|c| c.is_ascii_digit()) {
                    return false;
                }
            }
            (Some(x), Some(y)) if x == y => {}
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_routes_phones_need() {
        for (m, p) in [
            ("GET", "/api/playlists/12"),
            ("GET", "/api/lyrics/song?track_id=3"),
            (
                "GET",
                "/api/search/cover?url=https%3A%2F%2Fsoundcloud.com%2Fa%2Fb",
            ),
        ] {
            assert!(allowed(m, p), "{m} {p}");
        }
        for (m, p) in [
            ("DELETE", "/api/tracks/1"),
            ("DELETE", "/api/playlists"),
            ("GET", "/api/playlists/"),
            ("GET", "/api/playlists/../tracks"),
            ("GET", "/api/playlists/1/export"),
            ("POST", "/api/downloads"),
            ("POST", "/api/playback/play"),
            ("PUT", "/api/subsonic/settings"),
            ("PUT", "/api/library/folders"),
            ("GET", "/api/search/cover/x"),
            ("GET", ""),
        ] {
            assert!(!allowed(m, p), "{m} {p}");
        }
    }
}
