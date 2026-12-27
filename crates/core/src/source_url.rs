//! Which song links Murmur accepts, and how they are cleaned.
//!
//! Shared by every module that takes a link (downloads, playback streams), so
//! the same rules apply everywhere.
//!
//! The query string is rebuilt from scratch, so tracking parameters (`si`,
//! `utm_*`, `feature`, `pp` and the rest) never survive. Only YouTube,
//! YouTube Music and SoundCloud links to a single song are accepted.

use serde::Serialize;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Site {
    Youtube,
    YoutubeMusic,
    Soundcloud,
}

impl Site {
    /// The archive source name. YouTube Music shares IDs with YouTube.
    pub fn source(self) -> &'static str {
        match self {
            Site::Youtube | Site::YoutubeMusic => "youtube",
            Site::Soundcloud => "soundcloud",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanUrl {
    pub site: Site,
    /// The cleaned URL, the only form ever passed to yt-dlp or stored.
    pub url: String,
    /// The source track ID when it can be read from the URL itself (YouTube).
    pub source_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UrlError {
    #[error("that isn't a valid URL")]
    Invalid,
    #[error("only http and https links are accepted")]
    Scheme,
    #[error("only YouTube, YouTube Music and SoundCloud links are supported (got {0})")]
    UnsupportedSite(String),
    #[error("{0}")]
    NotASong(&'static str),
}

const NOT_A_YOUTUBE_SONG: &str =
    "this YouTube link doesn't point to a single video or song; playlists, channels and search pages aren't supported";
const NOT_A_SOUNDCLOUD_SONG: &str =
    "this SoundCloud link doesn't point to a single track; sets, profiles and other pages aren't supported";

pub fn clean(input: &str) -> Result<CleanUrl, UrlError> {
    let input = input.trim();
    // Accept links pasted without a scheme, like "youtu.be/abc".
    let parsed = match Url::parse(input) {
        Ok(u) => u,
        Err(url::ParseError::RelativeUrlWithoutBase) => {
            Url::parse(&format!("https://{input}")).map_err(|_| UrlError::Invalid)?
        }
        Err(_) => return Err(UrlError::Invalid),
    };
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return Err(UrlError::Scheme);
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(UrlError::Invalid);
    }
    if parsed.port().is_some_and(|p| p != 443 && p != 80) {
        return Err(UrlError::Invalid);
    }
    let host = parsed
        .host_str()
        .ok_or(UrlError::Invalid)?
        .to_ascii_lowercase();
    let host = host.trim_end_matches('.');
    let bare = host
        .strip_prefix("www.")
        .or_else(|| host.strip_prefix("m."))
        .unwrap_or(host);
    let segments: Vec<&str> = parsed
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).collect())
        .unwrap_or_default();

    match bare {
        "youtube.com" => youtube(&parsed, &segments, Site::Youtube),
        "music.youtube.com" => youtube(&parsed, &segments, Site::YoutubeMusic),
        "youtu.be" => match segments.as_slice() {
            [id] => youtube_result(id, Site::Youtube),
            _ => Err(UrlError::NotASong(NOT_A_YOUTUBE_SONG)),
        },
        "soundcloud.com" => soundcloud(&segments),
        "on.soundcloud.com" => match segments.as_slice() {
            // Short share links. yt-dlp follows them; the ID is known after.
            [code] if is_slug(code) => Ok(CleanUrl {
                site: Site::Soundcloud,
                url: format!("https://on.soundcloud.com/{code}"),
                source_id: None,
            }),
            _ => Err(UrlError::NotASong(NOT_A_SOUNDCLOUD_SONG)),
        },
        other => Err(UrlError::UnsupportedSite(other.to_string())),
    }
}

fn youtube(u: &Url, segments: &[&str], site: Site) -> Result<CleanUrl, UrlError> {
    match segments {
        ["watch"] => {
            let v = u
                .query_pairs()
                .find(|(k, _)| k == "v")
                .map(|(_, v)| v.into_owned())
                .ok_or(UrlError::NotASong(NOT_A_YOUTUBE_SONG))?;
            youtube_result(&v, site)
        }
        ["shorts" | "live" | "embed" | "v", id] if site == Site::Youtube => {
            youtube_result(id, site)
        }
        _ => Err(UrlError::NotASong(NOT_A_YOUTUBE_SONG)),
    }
}

fn youtube_result(id: &str, site: Site) -> Result<CleanUrl, UrlError> {
    let valid = id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !valid {
        return Err(UrlError::NotASong(NOT_A_YOUTUBE_SONG));
    }
    let host = match site {
        Site::YoutubeMusic => "music.youtube.com",
        _ => "www.youtube.com",
    };
    Ok(CleanUrl {
        site,
        url: format!("https://{host}/watch?v={id}"),
        source_id: Some(id.to_string()),
    })
}

/// First path segments on soundcloud.com that are site pages, not profiles.
pub const SOUNDCLOUD_RESERVED: &[&str] = &[
    "discover",
    "search",
    "stream",
    "you",
    "charts",
    "upload",
    "settings",
    "messages",
    "notifications",
    "pages",
    "terms-of-use",
    "pro",
    "mobile",
    "jobs",
    "imprint",
    "people",
    "tags",
    "feed",
    "signin",
    "logout",
    "connect",
    "artists",
    "creators",
    "popular",
];
/// Second path segments that are profile tabs, not tracks.
pub const SOUNDCLOUD_TABS: &[&str] = &[
    "sets",
    "tracks",
    "likes",
    "reposts",
    "albums",
    "popular-tracks",
    "followers",
    "following",
    "comments",
    "spotlight",
    "toptracks",
];

fn soundcloud(segments: &[&str]) -> Result<CleanUrl, UrlError> {
    let (user, track, secret) = match segments {
        [user, track] => (*user, *track, None),
        // Private share links carry a secret token that is needed to play them.
        [user, track, secret] if secret.starts_with("s-") => (*user, *track, Some(*secret)),
        _ => return Err(UrlError::NotASong(NOT_A_SOUNDCLOUD_SONG)),
    };
    let user = user.to_ascii_lowercase();
    let track = track.to_ascii_lowercase();
    if !is_slug(&user)
        || !is_slug(&track)
        || SOUNDCLOUD_RESERVED.contains(&user.as_str())
        || SOUNDCLOUD_TABS.contains(&track.as_str())
        || secret.is_some_and(|s| !is_slug(s))
    {
        return Err(UrlError::NotASong(NOT_A_SOUNDCLOUD_SONG));
    }
    let mut url = format!("https://soundcloud.com/{user}/{track}");
    if let Some(s) = secret {
        url.push('/');
        url.push_str(s);
    }
    Ok(CleanUrl {
        site: Site::Soundcloud,
        url,
        source_id: None,
    })
}

pub fn is_slug(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(input: &str) -> CleanUrl {
        clean(input).unwrap_or_else(|e| panic!("{input}: {e}"))
    }

    #[test]
    fn youtube_forms_become_one_watch_url() {
        let want = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
        for input in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/watch?v=dQw4w9WgXcQ&si=abc123&feature=share",
            "http://m.youtube.com/watch?feature=youtu.be&v=dQw4w9WgXcQ&t=42",
            "https://youtu.be/dQw4w9WgXcQ?si=XYZtracking",
            "youtu.be/dQw4w9WgXcQ",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ?utm_source=x",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL123&index=4",
            "  https://WWW.YouTube.com/watch?v=dQw4w9WgXcQ#comments  ",
        ] {
            let c = ok(input);
            assert_eq!(c.url, want, "{input}");
            assert_eq!(c.site, Site::Youtube);
            assert_eq!(c.source_id.as_deref(), Some("dQw4w9WgXcQ"));
        }
    }

    #[test]
    fn youtube_music_keeps_its_host_and_shares_the_source() {
        let c = ok("https://music.youtube.com/watch?v=dQw4w9WgXcQ&si=tracking&list=RDAMVM");
        assert_eq!(c.url, "https://music.youtube.com/watch?v=dQw4w9WgXcQ");
        assert_eq!(c.site, Site::YoutubeMusic);
        assert_eq!(c.site.source(), "youtube");
        assert_eq!(c.source_id.as_deref(), Some("dQw4w9WgXcQ"));
    }

    #[test]
    fn soundcloud_tracking_is_stripped() {
        let c = ok("https://soundcloud.com/Some-Artist/a-track?si=0123abc&utm_source=clipboard&utm_medium=text&utm_campaign=social_sharing");
        assert_eq!(c.url, "https://soundcloud.com/some-artist/a-track");
        assert_eq!(c.site.source(), "soundcloud");
        assert_eq!(
            ok("https://m.soundcloud.com/some-artist/a-track").url,
            c.url
        );
        assert_eq!(
            ok("https://www.soundcloud.com/some-artist/a-track/").url,
            c.url
        );
    }

    #[test]
    fn soundcloud_private_and_short_links() {
        assert_eq!(
            ok("https://soundcloud.com/artist/track/s-AbC123?si=x").url,
            "https://soundcloud.com/artist/track/s-AbC123"
        );
        assert_eq!(
            ok("https://on.soundcloud.com/aBcD1234?x=1").url,
            "https://on.soundcloud.com/aBcD1234"
        );
    }

    #[test]
    fn other_sites_are_rejected() {
        for input in [
            "https://example.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com.evil.example/watch?v=dQw4w9WgXcQ",
            "https://notyoutube.com/watch?v=dQw4w9WgXcQ",
            "https://bandcamp.com/track/x",
            "https://127.0.0.1/watch?v=dQw4w9WgXcQ",
        ] {
            assert!(
                matches!(clean(input), Err(UrlError::UnsupportedSite(_))),
                "{input}"
            );
        }
    }

    #[test]
    fn non_song_pages_and_odd_urls_are_rejected() {
        for input in [
            "https://www.youtube.com/playlist?list=PL123",
            "https://www.youtube.com/@channel",
            "https://www.youtube.com/watch?v=short",
            "https://www.youtube.com/watch?v=dQw4w9WgXc%3B",
            "https://www.youtube.com/results?search_query=x",
            "https://music.youtube.com/browse/MPREb_123",
            "https://soundcloud.com/artist",
            "https://soundcloud.com/artist/sets/an-album",
            "https://soundcloud.com/artist/likes",
            "https://soundcloud.com/discover/sets/x",
            "https://soundcloud.com/search/sounds",
        ] {
            assert!(
                matches!(clean(input), Err(UrlError::NotASong(_))),
                "{input}"
            );
        }
        assert_eq!(
            clean("ftp://youtube.com/watch?v=dQw4w9WgXcQ"),
            Err(UrlError::Scheme)
        );
        assert_eq!(clean("file:///C:/Windows/system32"), Err(UrlError::Scheme));
        assert_eq!(
            clean("https://user:pw@youtube.com/watch?v=dQw4w9WgXcQ"),
            Err(UrlError::Invalid)
        );
        assert_eq!(
            clean("https://youtube.com:8080/watch?v=dQw4w9WgXcQ"),
            Err(UrlError::Invalid)
        );
        assert_eq!(clean(""), Err(UrlError::Invalid));
        assert_eq!(clean("--exec calc.exe"), Err(UrlError::Invalid));
    }
}
