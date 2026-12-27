//! Artist and release pages: what they hold, and which IDs and links may
//! name one.
//!
//! An artist or release is named by its site and the site's own ID:
//!
//! - YouTube Music artists by their channel ID (`UC` + 22 characters) and
//!   releases by their album ID (`MPREb_…`).
//! - SoundCloud artists by their profile name (`soundcloud.com/<name>`) and
//!   releases by `<name>/sets/<set>`.
//!
//! These are the only values from a request that reach a site or yt-dlp, and
//! each is checked for its exact form here first.

pub use murmur_core::pages::{
    artist_id, artist_link, playlist_id, playlist_link, release_id, release_link,
    soundcloud_song_id, IdError, Site,
};
use murmur_core::source_url::SOUNDCLOUD_TABS;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::SearchResult;

/// Names an artist page.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ArtistKey {
    pub site: Site,
    pub id: String,
}

/// Names a release page.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ReleaseKey {
    pub site: Site,
    pub id: String,
}

/// One piece of a song's artist line ("JID", " & ", "Kenny Mason"), with the
/// artist's page when that piece is a linked name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Credit {
    pub text: String,
    pub page: Option<ArtistKey>,
}

/// An artist as a link or a card: search results, related artists.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ArtistRef {
    pub site: Site,
    pub id: String,
    pub name: String,
    /// Square picture, https only.
    pub image: Option<String>,
    /// "501K monthly audience", "29.9K followers".
    pub subtitle: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseKind {
    Album,
    Ep,
    Single,
}

impl ReleaseKind {
    /// Reads the site's label ("Album", "EP", "Single").
    pub fn from_label(s: &str) -> Option<ReleaseKind> {
        match s.trim().to_ascii_lowercase().as_str() {
            "album" => Some(ReleaseKind::Album),
            "ep" => Some(ReleaseKind::Ep),
            "single" => Some(ReleaseKind::Single),
            _ => None,
        }
    }
}

/// A release as a card on an artist page.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReleaseRef {
    pub site: Site,
    pub id: String,
    pub title: String,
    pub kind: ReleaseKind,
    pub year: Option<u16>,
    pub cover_url: Option<String>,
    /// Who it's by, where the card doesn't sit on the artist's own page
    /// (album search).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Artist {
    pub site: Site,
    pub id: String,
    pub name: String,
    /// Square picture, when the site has one.
    pub image: Option<String>,
    /// The wide header image, when the site has one.
    pub banner: Option<String>,
    pub audience: Option<String>,
    pub description: Option<String>,
    /// The artist's most played songs.
    pub popular: Vec<SearchResult>,
    pub videos: Vec<SearchResult>,
    /// The artist's page on the site, for "open on the site".
    pub link: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Discography {
    /// Newest first.
    pub releases: Vec<ReleaseRef>,
    /// Said when the list is less complete than usual.
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Release {
    pub site: Site,
    pub id: String,
    pub title: String,
    pub kind: Option<ReleaseKind>,
    pub year: Option<u16>,
    pub artist: Option<String>,
    pub artist_page: Option<ArtistKey>,
    pub cover_url: Option<String>,
    /// In album order, each with its `track_number`.
    pub tracks: Vec<SearchResult>,
    /// How many tracks the release has, which can be more than could be read.
    pub track_count: usize,
    pub link: String,
    /// What the site counts for a SoundCloud song's page ("12K plays · 340 likes").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stats: Option<String>,
    /// What the uploader wrote about a SoundCloud song, as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Some songs are still listed by their music video.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub videos_pending: bool,
}

/// A community playlist as a card.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaylistRef {
    pub site: Site,
    /// A YouTube playlist ID, or SoundCloud's `<name>/sets/<set>`.
    pub id: String,
    pub title: String,
    /// Who made it.
    pub owner: Option<String>,
    /// "2.6K views", "104 songs", as the site says.
    pub subtitle: Option<String>,
    pub cover_url: Option<String>,
    /// One of YouTube Music's own playlists.
    pub featured: bool,
}

/// A community playlist's page.
#[derive(Debug, Clone, Serialize)]
pub struct WebPlaylist {
    pub site: Site,
    pub id: String,
    pub title: String,
    pub owner: Option<String>,
    pub owner_page: Option<ArtistKey>,
    pub description: Option<String>,
    pub cover_url: Option<String>,
    /// The songs read so far (one page of them), in the playlist's order.
    pub tracks: Vec<SearchResult>,
    /// How many songs the site says it has.
    pub track_count: Option<usize>,
    /// Whether more songs follow (asked for with an offset).
    pub more: bool,
    pub link: String,
}

/// A page a pasted link opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Page {
    Artist {
        site: Site,
        id: String,
    },
    Release {
        site: Site,
        id: String,
    },
    /// A YouTube playlist, when the playlist importer doesn't take it.
    Playlist {
        site: Site,
        id: String,
    },
}

/// Reads a pasted YouTube Music / YouTube channel link or a SoundCloud profile
/// or album link. Anything else (songs included) is not a page.
pub fn page_for_link(input: &str) -> Option<Page> {
    let input = input.trim();
    let parsed = Url::parse(input)
        .or_else(|_| Url::parse(&format!("https://{input}")))
        .ok()?;
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.port().is_some() {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    let bare = host
        .strip_prefix("www.")
        .or_else(|| host.strip_prefix("m."))
        .unwrap_or(&host);
    let segments: Vec<&str> = parsed
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).collect())
        .unwrap_or_default();
    match bare {
        "music.youtube.com" | "youtube.com" => match segments.as_slice() {
            ["playlist"] => parsed
                .query_pairs()
                .find(|(k, _)| k == "list")
                .and_then(|(_, v)| playlist_id(Site::Youtube, &v).ok())
                .map(|id| Page::Playlist {
                    site: Site::Youtube,
                    id,
                }),
            ["browse", id] if id.starts_with("VL") => {
                playlist_id(Site::Youtube, id)
                    .ok()
                    .map(|id| Page::Playlist {
                        site: Site::Youtube,
                        id,
                    })
            }
            ["channel", id] => artist_id(Site::Youtube, id).ok().map(|id| Page::Artist {
                site: Site::Youtube,
                id,
            }),
            ["browse", id] if id.starts_with("MPRE") => {
                release_id(Site::Youtube, id).ok().map(|id| Page::Release {
                    site: Site::Youtube,
                    id,
                })
            }
            ["browse", id] => artist_id(Site::Youtube, id).ok().map(|id| Page::Artist {
                site: Site::Youtube,
                id,
            }),
            _ => None,
        },
        "soundcloud.com" => match segments.as_slice() {
            [user] => artist_id(Site::Soundcloud, user)
                .ok()
                .map(|id| Page::Artist {
                    site: Site::Soundcloud,
                    id,
                }),
            [user, "sets", set] => release_id(Site::Soundcloud, &format!("{user}/sets/{set}"))
                .ok()
                .map(|id| Page::Release {
                    site: Site::Soundcloud,
                    id,
                }),
            [user, tab] if SOUNDCLOUD_TABS.contains(&tab.to_ascii_lowercase().as_str()) => {
                artist_id(Site::Soundcloud, user)
                    .ok()
                    .map(|id| Page::Artist {
                        site: Site::Soundcloud,
                        id,
                    })
            }
            _ => None,
        },
        _ => None,
    }
}

/// Newest first; releases with no year go last. Ties keep the site's order.
pub fn newest_first(releases: &mut [ReleaseRef]) {
    releases.sort_by_key(|r| std::cmp::Reverse(r.year.unwrap_or(0)));
}

/// A picture link, kept only when it is https.
pub fn https_only(url: Option<&str>) -> Option<String> {
    url.filter(|u| u.starts_with("https://"))
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artist_ids() {
        assert_eq!(
            artist_id(Site::Youtube, "UCr_iyUANcn9OX_yy9piYoLw").unwrap(),
            "UCr_iyUANcn9OX_yy9piYoLw"
        );
        assert_eq!(
            artist_id(Site::Youtube, "MPLAUCr_iyUANcn9OX_yy9piYoLw").unwrap(),
            "UCr_iyUANcn9OX_yy9piYoLw"
        );
        for bad in [
            "UCshort",
            "XXr_iyUANcn9OX_yy9piYoLw",
            "UCr_iyUANcn9OX_yy9piYo/w",
            "--exec calc",
        ] {
            assert!(artist_id(Site::Youtube, bad).is_err(), "{bad}");
        }
        assert_eq!(
            artist_id(Site::Soundcloud, "KennyMason").unwrap(),
            "kennymason"
        );
        for bad in ["", "discover", "a/b", "--exec", "a b", "x?y"] {
            if bad == "--exec" {
                // Dashes are fine in a profile name; it only ever appears
                // inside a soundcloud.com link, never as an argument.
                assert!(artist_id(Site::Soundcloud, bad).is_ok());
                continue;
            }
            assert!(artist_id(Site::Soundcloud, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn release_ids() {
        assert!(release_id(Site::Youtube, "MPREb_E7NpKw54NIT").is_ok());
        assert!(release_id(Site::Youtube, "MPREb_x").is_err());
        assert!(release_id(Site::Youtube, "VLOLAK5uy_mk1BEhFnj4bSl").is_err());
        assert_eq!(
            release_id(Site::Soundcloud, "kennymason/sets/bulldawg-graveyard-shift").unwrap(),
            "kennymason/sets/bulldawg-graveyard-shift"
        );
        for bad in [
            "kennymason/bulldawg",
            "kennymason/sets/a/b",
            "discover/sets/x",
            "a/sets/",
        ] {
            assert!(release_id(Site::Soundcloud, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn pasted_links() {
        let yt = |id: &str| {
            Some(Page::Artist {
                site: Site::Youtube,
                id: id.into(),
            })
        };
        let sc = |id: &str| {
            Some(Page::Artist {
                site: Site::Soundcloud,
                id: id.into(),
            })
        };
        assert_eq!(
            page_for_link("https://music.youtube.com/channel/UCr_iyUANcn9OX_yy9piYoLw?si=x"),
            yt("UCr_iyUANcn9OX_yy9piYoLw")
        );
        assert_eq!(
            page_for_link("youtube.com/channel/UCr_iyUANcn9OX_yy9piYoLw"),
            yt("UCr_iyUANcn9OX_yy9piYoLw")
        );
        // Playlists; album playlists aren't playlists.
        assert_eq!(
            page_for_link(
                "https://music.youtube.com/playlist?list=PL6W8_Tj9ix7zLi-zY19nprluehUAZVtV9&si=x"
            ),
            Some(Page::Playlist {
                site: Site::Youtube,
                id: "PL6W8_Tj9ix7zLi-zY19nprluehUAZVtV9".into()
            })
        );
        assert_eq!(
            page_for_link(
                "https://music.youtube.com/browse/VLRDCLAK5uy_kVw6rKDpIywcT-mk6XP22eBttFGAvkTJU"
            ),
            Some(Page::Playlist {
                site: Site::Youtube,
                id: "RDCLAK5uy_kVw6rKDpIywcT-mk6XP22eBttFGAvkTJU".into()
            })
        );
        assert_eq!(
            page_for_link(
                "https://music.youtube.com/playlist?list=OLAK5uy_abcdefghijklmnopqrstuvwxyz12345"
            ),
            None
        );
        assert_eq!(
            page_for_link("https://music.youtube.com/browse/MPREb_E7NpKw54NIT"),
            Some(Page::Release {
                site: Site::Youtube,
                id: "MPREb_E7NpKw54NIT".into()
            })
        );
        assert_eq!(
            page_for_link("https://soundcloud.com/KennyMason?utm_source=x"),
            sc("kennymason")
        );
        assert_eq!(
            page_for_link("https://m.soundcloud.com/kennymason/popular-tracks"),
            sc("kennymason")
        );
        assert_eq!(
            page_for_link("https://soundcloud.com/kennymason/sets/bulldawg-1"),
            Some(Page::Release {
                site: Site::Soundcloud,
                id: "kennymason/sets/bulldawg-1".into()
            })
        );
        // Songs, other sites and odd forms are not pages.
        for no in [
            "https://soundcloud.com/kennymason/hit",
            "https://soundcloud.com/discover",
            "https://music.youtube.com/watch?v=LUjGtyYEi90",
            "https://example.com/channel/UCr_iyUANcn9OX_yy9piYoLw",
            "https://soundcloud.com:8080/kennymason",
            "radiohead",
        ] {
            assert_eq!(page_for_link(no), None, "{no}");
        }
    }

    #[test]
    fn newest_first_keeps_ties_in_order() {
        let r = |t: &str, y: Option<u16>| ReleaseRef {
            artist: None,
            site: Site::Youtube,
            id: t.into(),
            title: t.into(),
            kind: ReleaseKind::Album,
            year: y,
            cover_url: None,
        };
        let mut v = vec![
            r("a", Some(2019)),
            r("b", None),
            r("c", Some(2021)),
            r("d", Some(2019)),
        ];
        newest_first(&mut v);
        let order: Vec<&str> = v.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(order, ["c", "a", "d", "b"]);
    }
}
