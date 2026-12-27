//! Which artist and release IDs Murmur accepts, and the links they open.
//!
//! An artist or release is named by its site and the site's own ID:
//!
//! - YouTube Music artists by their channel ID (`UC` + 22 characters) and
//!   releases by their album ID (`MPREb_…`).
//! - SoundCloud artists by their profile name (`soundcloud.com/<name>`) and
//!   releases by `<name>/sets/<set>`.
//!
//! Shared by every module that names a page (search shows them, listen-later
//! saves them), so the same rules apply everywhere.

use serde::{Deserialize, Serialize};

use crate::source_url::{is_slug, SOUNDCLOUD_RESERVED};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Site {
    Youtube,
    Soundcloud,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    #[error("that isn't a YouTube Music artist ID")]
    YoutubeArtist,
    #[error("that isn't a YouTube Music album ID")]
    YoutubeRelease,
    #[error("that isn't a SoundCloud profile")]
    SoundcloudArtist,
    #[error("that isn't a SoundCloud album")]
    SoundcloudRelease,
    #[error("that isn't a YouTube playlist ID")]
    YoutubePlaylist,
    #[error("that isn't a SoundCloud playlist")]
    SoundcloudPlaylist,
}

fn id_chars(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Checks an artist ID and returns it in its one accepted form.
pub fn artist_id(site: Site, id: &str) -> Result<String, IdError> {
    match site {
        Site::Youtube => {
            // Artist links inside YouTube Music sometimes carry an "MPLA" prefix.
            let id = id.strip_prefix("MPLA").unwrap_or(id);
            if id.len() == 24 && id.starts_with("UC") && id_chars(id) {
                Ok(id.to_string())
            } else {
                Err(IdError::YoutubeArtist)
            }
        }
        Site::Soundcloud => {
            let id = id.to_ascii_lowercase();
            if id.len() <= 100 && is_slug(&id) && !SOUNDCLOUD_RESERVED.contains(&id.as_str()) {
                Ok(id)
            } else {
                Err(IdError::SoundcloudArtist)
            }
        }
    }
}

/// Checks a release ID and returns it in its one accepted form.
pub fn release_id(site: Site, id: &str) -> Result<String, IdError> {
    match site {
        Site::Youtube => {
            if id.starts_with("MPREb_") && (10..=60).contains(&id.len()) && id_chars(id) {
                Ok(id.to_string())
            } else {
                Err(IdError::YoutubeRelease)
            }
        }
        Site::Soundcloud => {
            let id = id.to_ascii_lowercase();
            let parts: Vec<&str> = id.split('/').collect();
            match parts.as_slice() {
                [user, "sets", set]
                    if artist_id(Site::Soundcloud, user).is_ok()
                        && set.len() <= 200
                        && is_slug(set) =>
                {
                    Ok(id.clone())
                }
                _ => Err(IdError::SoundcloudRelease),
            }
        }
    }
}

/// A SoundCloud song's own page, `<name>/<song>`: the one more shape a
/// release page may be named by (a single with no album). Not a set.
pub fn soundcloud_song_id(id: &str) -> Result<String, IdError> {
    let id = id.to_ascii_lowercase();
    match id.split('/').collect::<Vec<_>>().as_slice() {
        [user, track]
            if artist_id(Site::Soundcloud, user).is_ok()
                && track.len() <= 200
                && is_slug(track)
                && !crate::source_url::SOUNDCLOUD_TABS.contains(track) =>
        {
            Ok(id.clone())
        }
        _ => Err(IdError::SoundcloudRelease),
    }
}

/// Checks a community playlist ID and returns it in its one
/// accepted form: a YouTube playlist ID (`PL…`, YouTube Music's own `RDCLAK…`
/// mixes and the like; a `VL` browse prefix is dropped) or a SoundCloud
/// `<name>/sets/<set>`. YouTube's album playlists (`OLAK5uy_…`) are albums
/// and are refused here: they open as an album.
pub fn playlist_id(site: Site, id: &str) -> Result<String, IdError> {
    match site {
        Site::Youtube => {
            let id = id.strip_prefix("VL").unwrap_or(id);
            let ok = (12..=64).contains(&id.len())
                && id_chars(id)
                && ["PL", "RD", "FL", "UU"].iter().any(|p| id.starts_with(p));
            if ok {
                Ok(id.to_string())
            } else {
                Err(IdError::YoutubePlaylist)
            }
        }
        Site::Soundcloud => {
            release_id(Site::Soundcloud, id).map_err(|_| IdError::SoundcloudPlaylist)
        }
    }
}

pub fn playlist_link(site: Site, id: &str) -> String {
    match site {
        Site::Youtube => format!("https://music.youtube.com/playlist?list={id}"),
        Site::Soundcloud => format!("https://soundcloud.com/{id}"),
    }
}

pub fn artist_link(site: Site, id: &str) -> String {
    match site {
        Site::Youtube => format!("https://music.youtube.com/channel/{id}"),
        Site::Soundcloud => format!("https://soundcloud.com/{id}"),
    }
}

pub fn release_link(site: Site, id: &str) -> String {
    match site {
        Site::Youtube => format!("https://music.youtube.com/browse/{id}"),
        Site::Soundcloud => format!("https://soundcloud.com/{id}"),
    }
}

#[cfg(test)]
mod song_page_tests {
    use super::*;

    #[test]
    fn soundcloud_song_pages_are_releases_but_not_playlists() {
        assert_eq!(
            soundcloud_song_id("KennyMason/Ghost").unwrap(),
            "kennymason/ghost"
        );
        assert!(soundcloud_song_id("kennymason/albums").is_err());
        assert!(soundcloud_song_id("kennymason/sets/mix").is_err());
        assert!(release_id(Site::Soundcloud, "kennymason/ghost").is_err());
        assert!(playlist_id(Site::Soundcloud, "kennymason/ghost").is_err());
    }
}
