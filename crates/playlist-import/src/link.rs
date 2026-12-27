//! Which playlist links can be imported, and their one accepted form.
//!
//! A link is checked for its exact shape before anything is fetched, and
//! rebuilt from the parts that were checked: nothing else from the pasted
//! text ever reaches a site or yt-dlp. Tracking parameters (`si`, `utm_*`,
//! `pp`, `feature`) never survive.

use murmur_core::pages::{release_id, Site as PageSite};
use murmur_core::source_url::is_slug;
use serde::Serialize;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Site {
    Youtube,
    Soundcloud,
    Spotify,
    AppleMusic,
}

impl Site {
    pub fn label(self) -> &'static str {
        match self {
            Site::Youtube => "YouTube",
            Site::Soundcloud => "SoundCloud",
            Site::Spotify => "Spotify",
            Site::AppleMusic => "Apple Music",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Playlist,
    Album,
}

/// A checked playlist link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Link {
    pub site: Site,
    pub kind: Kind,
    /// The cleaned link, as shown and stored.
    pub url: String,
    /// What's fetched: the same link, or the public page that lists the
    /// songs (Spotify's embed page).
    #[serde(skip)]
    pub fetch: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    #[error("That isn't a link. Paste a playlist link from YouTube, SoundCloud, Spotify or Apple Music.")]
    Invalid,
    #[error("Only YouTube, YouTube Music, SoundCloud, Spotify and Apple Music playlist links can be imported.")]
    Site,
    #[error("{0}")]
    Shape(&'static str),
}

const YT_NOT_PLAYLIST: &str = "This YouTube link isn't a playlist. Open the playlist itself and copy its link (it has \"list=\" in it).";
const YT_MIX: &str = "YouTube mixes (\"Mix - …\", \"My Mix\") are made fresh each time you open them, so they can't be imported. Save the songs to a playlist on YouTube first.";
const YT_PRIVATE: &str = "Liked videos and Watch later are private to your YouTube account, so they can't be read. Copy the songs into a public or unlisted playlist first.";
const SC_NOT_SET: &str = "This SoundCloud link isn't a playlist or album. Open the playlist (a link with /sets/ in it) and copy its link.";
const SC_SHORT: &str = "Short SoundCloud links (on.soundcloud.com) can't be read directly. Open the link in your browser and copy the full soundcloud.com address.";
const SPOTIFY_SHAPE: &str =
    "This Spotify link isn't a playlist or album. Use Share › Copy link to playlist.";
const SPOTIFY_SHORT: &str = "Short Spotify links (spotify.link) can't be read directly. Open the link in your browser and copy the open.spotify.com address.";
const APPLE_SHAPE: &str =
    "This Apple Music link isn't a playlist or album. Use Share › Copy link on the playlist.";

/// Reads a pasted link.
pub fn parse(input: &str) -> Result<Link, LinkError> {
    let input = input.trim();
    if input.len() > 2048 || input.is_empty() {
        return Err(LinkError::Invalid);
    }
    if let Some(rest) = input.strip_prefix("spotify:") {
        return spotify_uri(rest);
    }
    let parsed = Url::parse(input)
        .or_else(|_| Url::parse(&format!("https://{input}")))
        .map_err(|_| LinkError::Invalid)?;
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return Err(LinkError::Invalid);
    }
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.port().is_some() {
        return Err(LinkError::Invalid);
    }
    let host = parsed
        .host_str()
        .ok_or(LinkError::Invalid)?
        .to_ascii_lowercase();
    let bare = host
        .strip_prefix("www.")
        .or_else(|| host.strip_prefix("m."))
        .unwrap_or(&host);
    let segs: Vec<String> = parsed
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).map(str::to_string).collect())
        .unwrap_or_default();
    let segs: Vec<&str> = segs.iter().map(String::as_str).collect();
    let query = |k: &str| {
        parsed
            .query_pairs()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.into_owned())
    };
    match bare {
        "youtube.com" | "music.youtube.com" | "youtu.be" => youtube(bare, &segs, query("list")),
        "soundcloud.com" => soundcloud(&segs),
        "on.soundcloud.com" => Err(LinkError::Shape(SC_SHORT)),
        "open.spotify.com" | "play.spotify.com" => spotify(&segs),
        "spotify.link" | "spotify.app.link" => Err(LinkError::Shape(SPOTIFY_SHORT)),
        "music.apple.com" | "itunes.apple.com" => apple(&segs),
        _ => Err(LinkError::Site),
    }
}

fn id_chars(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn youtube(host: &str, segs: &[&str], list: Option<String>) -> Result<Link, LinkError> {
    // An album page on YouTube Music.
    if host == "music.youtube.com" {
        if let ["browse", id] = segs {
            if let Some(list) = id.strip_prefix("VL") {
                return youtube_list(list);
            }
            if let Ok(id) = release_id(PageSite::Youtube, id) {
                let url = format!("https://music.youtube.com/browse/{id}");
                return Ok(Link {
                    site: Site::Youtube,
                    kind: Kind::Album,
                    fetch: url.clone(),
                    url,
                });
            }
        }
    }
    match list {
        Some(l) => youtube_list(&l),
        None => Err(LinkError::Shape(YT_NOT_PLAYLIST)),
    }
}

fn youtube_list(list: &str) -> Result<Link, LinkError> {
    if list == "LL" || list == "WL" || list == "LM" {
        return Err(LinkError::Shape(YT_PRIVATE));
    }
    if list.starts_with("RD") {
        return Err(LinkError::Shape(YT_MIX));
    }
    if !(10..=80).contains(&list.len()) || !id_chars(list) {
        return Err(LinkError::Shape(YT_NOT_PLAYLIST));
    }
    let kind = if list.starts_with("OLAK5uy_") {
        Kind::Album
    } else {
        Kind::Playlist
    };
    let url = format!("https://www.youtube.com/playlist?list={list}");
    Ok(Link {
        site: Site::Youtube,
        kind,
        fetch: url.clone(),
        url,
    })
}

fn soundcloud(segs: &[&str]) -> Result<Link, LinkError> {
    let (user, set, secret) = match segs {
        [user, "sets", set] => (*user, *set, None),
        [user, "sets", set, secret] if secret.starts_with("s-") => (*user, *set, Some(*secret)),
        _ => return Err(LinkError::Shape(SC_NOT_SET)),
    };
    let id = release_id(PageSite::Soundcloud, &format!("{user}/sets/{set}"))
        .map_err(|_| LinkError::Shape(SC_NOT_SET))?;
    if secret.is_some_and(|s| !is_slug(s) || s.len() > 64) {
        return Err(LinkError::Shape(SC_NOT_SET));
    }
    let mut url = format!("https://soundcloud.com/{id}");
    if let Some(s) = secret {
        url.push('/');
        url.push_str(s);
    }
    Ok(Link {
        site: Site::Soundcloud,
        kind: Kind::Playlist,
        fetch: url.clone(),
        url,
    })
}

fn spotify_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn spotify_link(kind: &str, id: &str) -> Result<Link, LinkError> {
    let kind = match kind {
        "playlist" => Kind::Playlist,
        "album" => Kind::Album,
        _ => return Err(LinkError::Shape(SPOTIFY_SHAPE)),
    };
    if !spotify_id(id) {
        return Err(LinkError::Shape(SPOTIFY_SHAPE));
    }
    let k = if kind == Kind::Album {
        "album"
    } else {
        "playlist"
    };
    Ok(Link {
        site: Site::Spotify,
        kind,
        url: format!("https://open.spotify.com/{k}/{id}"),
        fetch: format!("https://open.spotify.com/embed/{k}/{id}"),
    })
}

fn spotify(segs: &[&str]) -> Result<Link, LinkError> {
    let segs = match segs.first() {
        Some(s) if s.starts_with("intl-") => &segs[1..],
        _ => segs,
    };
    let segs = match segs.first() {
        Some(&"embed") => &segs[1..],
        _ => segs,
    };
    match segs {
        [kind, id] => spotify_link(kind, id),
        // Old form: /user/<name>/playlist/<id>.
        ["user", _, "playlist", id] => spotify_link("playlist", id),
        _ => Err(LinkError::Shape(SPOTIFY_SHAPE)),
    }
}

fn spotify_uri(rest: &str) -> Result<Link, LinkError> {
    let parts: Vec<&str> = rest.split(':').collect();
    match parts.as_slice() {
        [kind, id] => spotify_link(kind, id),
        ["user", _, "playlist", id] => spotify_link("playlist", id),
        _ => Err(LinkError::Shape(SPOTIFY_SHAPE)),
    }
}

fn apple(segs: &[&str]) -> Result<Link, LinkError> {
    // /<country>/<kind>/<name>/<id>, the name sometimes left out.
    let (country, kind, slug, id) = match segs {
        [c, k, slug, id] => (*c, *k, Some(*slug), *id),
        [c, k, id] => (*c, *k, None, *id),
        _ => return Err(LinkError::Shape(APPLE_SHAPE)),
    };
    let country = country.to_ascii_lowercase();
    if country.len() != 2 || !country.bytes().all(|b| b.is_ascii_lowercase()) {
        return Err(LinkError::Shape(APPLE_SHAPE));
    }
    let kind = match kind {
        "playlist" => {
            let ok = id.len() <= 64
                && id.strip_prefix("pl.").is_some_and(|r| {
                    !r.is_empty() && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                });
            if !ok {
                return Err(LinkError::Shape(APPLE_SHAPE));
            }
            Kind::Playlist
        }
        "album" => {
            if id.is_empty() || id.len() > 20 || !id.bytes().all(|b| b.is_ascii_digit()) {
                return Err(LinkError::Shape(APPLE_SHAPE));
            }
            Kind::Album
        }
        _ => return Err(LinkError::Shape(APPLE_SHAPE)),
    };
    // The name part is only for people; keep it when it's plain.
    let slug = slug
        .filter(|s| {
            s.len() <= 200
                && s.bytes().all(|b| {
                    b.is_ascii_alphanumeric() || b == b'-' || b == b'%' || b == b'_' || b == b'.'
                })
        })
        .unwrap_or("_");
    let k = if kind == Kind::Album {
        "album"
    } else {
        "playlist"
    };
    let url = format!("https://music.apple.com/{country}/{k}/{slug}/{id}");
    Ok(Link {
        site: Site::AppleMusic,
        kind,
        fetch: url.clone(),
        url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> Link {
        parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    #[test]
    fn youtube_links() {
        let want = "https://www.youtube.com/playlist?list=PLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG";
        for s in [
            "https://www.youtube.com/playlist?list=PLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG",
            "https://music.youtube.com/playlist?list=PLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG&si=abc",
            "youtube.com/watch?v=dQw4w9WgXcQ&list=PLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG&index=3",
            "https://music.youtube.com/browse/VLPLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG",
        ] {
            let l = ok(s);
            assert_eq!(l.url, want, "{s}");
            assert_eq!(l.site, Site::Youtube);
            assert_eq!(l.kind, Kind::Playlist);
        }
        assert_eq!(
            ok("https://music.youtube.com/playlist?list=OLAK5uy_kqvVuY5Fxo_x5xF_1n6OUsDylG8mN3tIk")
                .kind,
            Kind::Album
        );
        assert_eq!(
            ok("https://music.youtube.com/browse/MPREb_abcdefghijk").kind,
            Kind::Album
        );
        for (bad, why) in [
            (
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
                YT_NOT_PLAYLIST,
            ),
            (
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=RDdQw4w9WgXcQ",
                YT_MIX,
            ),
            ("https://www.youtube.com/playlist?list=LL", YT_PRIVATE),
            (
                "https://www.youtube.com/playlist?list=PL;rm -rf",
                YT_NOT_PLAYLIST,
            ),
        ] {
            assert_eq!(parse(bad), Err(LinkError::Shape(why)), "{bad}");
        }
    }

    #[test]
    fn soundcloud_links() {
        assert_eq!(
            ok("https://soundcloud.com/XSpaceKidX/sets/underground-rap-radio?si=1&utm_source=x")
                .url,
            "https://soundcloud.com/xspacekidx/sets/underground-rap-radio"
        );
        assert_eq!(
            ok("https://soundcloud.com/a-b/sets/my-set/s-AbC123").url,
            "https://soundcloud.com/a-b/sets/my-set/s-AbC123"
        );
        assert_eq!(
            parse("https://soundcloud.com/a-b/song"),
            Err(LinkError::Shape(SC_NOT_SET))
        );
        assert_eq!(
            parse("https://on.soundcloud.com/xyz"),
            Err(LinkError::Shape(SC_SHORT))
        );
        assert!(parse("https://soundcloud.com/a/sets/a%3Bb").is_err());
    }

    #[test]
    fn spotify_links() {
        let l = ok("https://open.spotify.com/playlist/37i9dQZF1DX0XUsuxWHRQd?si=abc123");
        assert_eq!(
            l.url,
            "https://open.spotify.com/playlist/37i9dQZF1DX0XUsuxWHRQd"
        );
        assert_eq!(
            l.fetch,
            "https://open.spotify.com/embed/playlist/37i9dQZF1DX0XUsuxWHRQd"
        );
        assert_eq!(
            ok("https://open.spotify.com/intl-de/album/4eLPsYPBmXABThSJ821sqY").kind,
            Kind::Album
        );
        assert_eq!(ok("spotify:playlist:37i9dQZF1DX0XUsuxWHRQd").url, l.url);
        assert_eq!(
            ok("https://open.spotify.com/embed/playlist/37i9dQZF1DX0XUsuxWHRQd").url,
            l.url
        );
        assert!(parse("https://open.spotify.com/track/4eLPsYPBmXABThSJ821sqY").is_err());
        assert!(parse("https://open.spotify.com/playlist/short").is_err());
        assert_eq!(
            parse("https://spotify.link/abc"),
            Err(LinkError::Shape(SPOTIFY_SHORT))
        );
    }

    #[test]
    fn apple_links() {
        let l = ok("https://music.apple.com/us/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb?ls");
        assert_eq!(
            l.url,
            "https://music.apple.com/us/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb"
        );
        assert_eq!(
            ok("https://music.apple.com/GB/album/damn/1440881047?i=1440881051").kind,
            Kind::Album
        );
        assert_eq!(
            ok("https://music.apple.com/us/playlist/pl.u-abc123").url,
            "https://music.apple.com/us/playlist/_/pl.u-abc123"
        );
        assert!(parse("https://music.apple.com/us/artist/x/123").is_err());
        assert!(parse("https://music.apple.com/usa/playlist/x/pl.abc").is_err());
    }

    #[test]
    fn other_sites_are_refused() {
        assert_eq!(
            parse("https://example.com/playlist?list=PLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG"),
            Err(LinkError::Site)
        );
        assert_eq!(
            parse("ftp://open.spotify.com/playlist/37i9dQZF1DX0XUsuxWHRQd"),
            Err(LinkError::Invalid)
        );
        assert_eq!(
            parse("https://user:pw@open.spotify.com/playlist/37i9dQZF1DX0XUsuxWHRQd"),
            Err(LinkError::Invalid)
        );
    }
}
