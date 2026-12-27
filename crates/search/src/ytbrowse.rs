//! YouTube Music artist and album pages.
//!
//! Read from the same web API as search (see [`crate::ytmusic`]): the
//! `browse` endpoint with the artist's channel ID, the album's ID, or the
//! "more" link an artist page gives for its full list of albums or singles.
//! Like search, the parsers look for the display renderers wherever they sit
//! and skip anything they can't read, so a moved container doesn't break a
//! page; a missing section just stays empty.

use murmur_core::source_url;
use serde_json::{json, Value};

use crate::pages::{
    artist_id, artist_link, https_only, playlist_id, playlist_link, release_id, release_link,
    Artist, ArtistKey, ArtistRef, PlaylistRef, Release, ReleaseKey, ReleaseKind, ReleaseRef, Site,
    WebPlaylist,
};
use crate::paging::{valid_token, Next};
use crate::ytmusic::{at, column_runs, is_count, is_year, parse_duration, run_text, str_at};
use crate::SearchResult;

pub const BROWSE: &str = "https://music.youtube.com/youtubei/v1/browse?prettyPrint=false";

/// The site's own link for a full list of an artist's albums or singles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct More {
    pub browse_id: String,
    pub params: String,
}

impl More {
    /// Only links that look like the site's own discography links are followed.
    fn read(v: &Value) -> Option<More> {
        let b = at(v, &["navigationEndpoint", "browseEndpoint"])?;
        let browse_id = b.get("browseId")?.as_str()?;
        let params = b.get("params")?.as_str()?;
        let ok_id = browse_id.starts_with("MPAD")
            && browse_id.len() <= 64
            && browse_id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_');
        let ok_params = params.len() <= 300
            && params
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_=%".contains(&c));
        (ok_id && ok_params).then(|| More {
            browse_id: browse_id.to_string(),
            params: params.to_string(),
        })
    }
}

pub fn browse_body(browse_id: &str, params: Option<&str>) -> Value {
    let mut b = json!({ "context": crate::ytmusic::context(), "browseId": browse_id });
    if let Some(p) = params {
        b["params"] = json!(p);
    }
    b
}

/// Everything read from one artist page.
#[derive(Debug, Clone)]
pub struct ArtistPage {
    pub artist: Artist,
    pub albums: Vec<ReleaseRef>,
    pub singles: Vec<ReleaseRef>,
    pub albums_more: Option<More>,
    pub singles_more: Option<More>,
    pub related: Vec<ArtistRef>,
}

fn find_all<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(map) => {
            for (k, child) in map {
                if k == key {
                    out.push(child);
                } else {
                    find_all(child, key, out);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|i| find_all(i, key, out)),
        _ => {}
    }
}

fn find_first<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    let mut out = Vec::new();
    find_all(v, key, &mut out);
    out.into_iter().next()
}

fn runs_text(v: Option<&Value>) -> String {
    v.and_then(|v| v.get("runs"))
        .and_then(Value::as_array)
        .map(|runs| runs.iter().map(run_text).collect::<String>())
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn page_type(endpoint: &Value) -> &str {
    str_at(
        endpoint,
        &[
            "browseEndpointContextSupportedConfigs",
            "browseEndpointContextMusicConfig",
            "pageType",
        ],
    )
    .unwrap_or("")
}

fn thumbs(v: Option<&Value>) -> Vec<&Value> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default()
}

/// The largest picture, asked for at `size` when the site can resize it.
fn picture(list: &[&Value], size: u32) -> Option<String> {
    let url = list.last()?.get("url")?.as_str()?;
    let url = https_only(Some(url))?;
    if url.contains("googleusercontent.com") {
        if let Some(i) = url.rfind("=w") {
            let crop = if url[i..].contains("-p-") { "-p" } else { "" };
            return Some(format!("{}=w{size}-h{size}{crop}-l90-rj", &url[..i]));
        }
    }
    Some(url)
}

/// The wide header picture closest to 1440 pixels across.
fn banner(list: &[&Value]) -> Option<String> {
    list.iter()
        .filter_map(|t| {
            let url = https_only(t.get("url")?.as_str())?;
            let w = t.get("width").and_then(Value::as_u64).unwrap_or(0);
            Some((w.abs_diff(1440), url))
        })
        .min_by_key(|(d, _)| *d)
        .map(|(_, u)| u)
}

/// A square picture cut from an artist's wide header picture. YouTube
/// Music's own artist search shows the same cut (Google's image host crops
/// on request with `-p`). Only for Google's image host.
pub fn square_from_banner(banner: &str) -> Option<String> {
    let u = url::Url::parse(banner).ok()?;
    let host = u.host_str()?;
    if !(host == "googleusercontent.com" || host.ends_with(".googleusercontent.com")) {
        return None;
    }
    let i = banner.rfind('=')?;
    let base = &banner[..i];
    (!base.ends_with('/') && base.len() > "https://".len())
        .then(|| format!("{base}=w544-h544-p-l90-rj"))
}

fn two_row_thumbs(item: &Value) -> Vec<&Value> {
    thumbs(at(
        item,
        &[
            "thumbnailRenderer",
            "musicThumbnailRenderer",
            "thumbnail",
            "thumbnails",
        ],
    ))
}

fn song_url(video_id: &str) -> Option<(String, String)> {
    let clean = source_url::clean(&format!("https://music.youtube.com/watch?v={video_id}")).ok()?;
    Some((clean.url, video_id.to_string()))
}

fn year_of(s: &str) -> Option<u16> {
    is_year(s).then(|| s.parse().ok()).flatten()
}

/// Artists from the "Artists" search filter.
pub fn parse_artist_search(v: &Value, limit: usize) -> Vec<ArtistRef> {
    let mut rows = Vec::new();
    find_all(v, "musicResponsiveListItemRenderer", &mut rows);
    let mut out: Vec<ArtistRef> = Vec::new();
    for row in rows {
        if out.len() >= limit {
            break;
        }
        let Some(b) = at(row, &["navigationEndpoint", "browseEndpoint"]) else {
            continue;
        };
        if page_type(b) != "MUSIC_PAGE_TYPE_ARTIST" {
            continue;
        }
        let Some(id) = b
            .get("browseId")
            .and_then(Value::as_str)
            .and_then(|id| artist_id(Site::Youtube, id).ok())
        else {
            continue;
        };
        if out.iter().any(|a| a.id == id) {
            continue;
        }
        let name: String = column_runs(row, 0).into_iter().map(run_text).collect();
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        // "Artist • 501K monthly audience": everything but the type label.
        let subtitle = column_runs(row, 1)
            .into_iter()
            .map(run_text)
            .collect::<String>()
            .split(" • ")
            .map(str::trim)
            .filter(|p| !p.is_empty() && *p != "Artist")
            .collect::<Vec<_>>()
            .join(" · ");
        out.push(ArtistRef {
            site: Site::Youtube,
            id,
            name: name.to_string(),
            image: picture(
                &thumbs(at(
                    row,
                    &[
                        "thumbnail",
                        "musicThumbnailRenderer",
                        "thumbnail",
                        "thumbnails",
                    ],
                )),
                226,
            ),
            subtitle: (!subtitle.is_empty()).then_some(subtitle),
        });
    }
    out
}

/// A song row on an artist page or an album: title, artists, album, plays and
/// length, each told apart by its link or its shape.
fn parse_track_row(row: &Value, cover: Option<&str>) -> Option<SearchResult> {
    if greyed_out(row) {
        return None;
    }
    parse_any_track_row(row, cover)
}

/// A row YouTube Music shows grayed out: the song was removed or can't be
/// played here.
fn greyed_out(row: &Value) -> bool {
    row.get("musicItemRendererDisplayPolicy")
        .and_then(Value::as_str)
        == Some("MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT")
}

/// A grayed-out playlist row, kept by name so the list can show it quietly
/// . It never plays; its link is its video's when the row still
/// names one, else empty (the UI gives it a key of its own).
fn parse_unavailable_row(row: &Value) -> Option<SearchResult> {
    if let Some(mut r) = parse_any_track_row(row, None) {
        r.unavailable = true;
        return Some(r);
    }
    let title: String = column_runs(row, 0).into_iter().map(run_text).collect();
    let title = title.trim().to_string();
    if title.is_empty() {
        return None;
    }
    let artist: String = column_runs(row, 1).into_iter().map(run_text).collect();
    let artist = artist.trim();
    Some(SearchResult {
        title,
        artist: (!artist.is_empty()).then(|| artist.to_string()),
        unavailable: true,
        ..Default::default()
    })
}

fn parse_any_track_row(row: &Value, cover: Option<&str>) -> Option<SearchResult> {
    let title_runs = column_runs(row, 0);
    let video_id = str_at(row, &["playlistItemData", "videoId"])
        .or_else(|| {
            title_runs
                .iter()
                .find_map(|r| str_at(r, &["navigationEndpoint", "watchEndpoint", "videoId"]))
        })
        .or_else(|| {
            str_at(
                row,
                &[
                    "overlay",
                    "musicItemThumbnailOverlayRenderer",
                    "content",
                    "musicPlayButtonRenderer",
                    "playNavigationEndpoint",
                    "watchEndpoint",
                    "videoId",
                ],
            )
        })?;
    let (url, source_id) = song_url(video_id)?;
    let title: String = title_runs.into_iter().map(run_text).collect();
    let title = title.trim().to_string();
    if title.is_empty() {
        return None;
    }

    let mut r = SearchResult {
        url,
        source_id,
        title,
        cover_url: cover
            .map(str::to_string)
            .or_else(|| crate::ytmusic::cover(row)),
        ..Default::default()
    };
    let columns = row
        .get("flexColumns")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    for i in 1..columns {
        let runs = column_runs(row, i);
        let text: String = runs.iter().map(|r| run_text(r)).collect();
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let linked = runs
            .iter()
            .find_map(|r| at(r, &["navigationEndpoint", "browseEndpoint"]));
        match linked {
            Some(b) if page_type(b).ends_with("_ALBUM") => {
                if r.album.is_none() {
                    r.album = Some(text.to_string());
                    r.release_page = b
                        .get("browseId")
                        .and_then(Value::as_str)
                        .and_then(|id| release_id(Site::Youtube, id).ok())
                        .map(|id| ReleaseKey {
                            site: Site::Youtube,
                            id,
                        });
                }
            }
            Some(_) => {
                if r.artist.is_none() {
                    r.artist = Some(text.to_string());
                    r.artists = crate::ytmusic::credits(&runs);
                    r.artist_page = runs.iter().find_map(|run| {
                        let b = at(run, &["navigationEndpoint", "browseEndpoint"])?;
                        let id = artist_id(Site::Youtube, b.get("browseId")?.as_str()?).ok()?;
                        Some(ArtistKey {
                            site: Site::Youtube,
                            id,
                        })
                    });
                }
            }
            None if is_count(text) => r.plays = Some(text.to_string()),
            None if parse_duration(text).is_some() => r.duration = parse_duration(text),
            None if r.artist.is_none() && i == 1 => r.artist = Some(text.to_string()),
            None => {}
        }
    }
    if let Some(d) = at(
        row,
        &[
            "fixedColumns",
            "0",
            "musicResponsiveListItemFixedColumnRenderer",
            "text",
        ],
    ) {
        let t = d
            .get("simpleText")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| runs_text(Some(d)));
        r.duration = parse_duration(&t).or(r.duration);
    }
    r.track_number = str_at(row, &["index", "runs", "0", "text"]).and_then(|n| n.parse().ok());
    Some(r)
}

/// An album, EP or single card.
fn parse_release_card(item: &Value, fallback: ReleaseKind) -> Option<ReleaseRef> {
    let title_runs = at(item, &["title", "runs"])?.as_array()?;
    let b = title_runs
        .iter()
        .find_map(|r| at(r, &["navigationEndpoint", "browseEndpoint"]))
        .or_else(|| at(item, &["navigationEndpoint", "browseEndpoint"]))?;
    let id = release_id(Site::Youtube, b.get("browseId")?.as_str()?).ok()?;
    let title: String = title_runs.iter().map(run_text).collect();
    // "Album • 2021", "Single • 2026" or just "2026".
    let parts: Vec<String> = runs_text(item.get("subtitle"))
        .split(" • ")
        .map(|p| p.trim().to_string())
        .collect();
    let kind = parts
        .iter()
        .find_map(|p| ReleaseKind::from_label(p))
        .unwrap_or(fallback);
    let year = parts.iter().find_map(|p| year_of(p));
    Some(ReleaseRef {
        site: Site::Youtube,
        id,
        title: title.trim().to_string(),
        kind,
        year,
        cover_url: picture(&two_row_thumbs(item), 544),
        artist: None,
    })
}

/// YouTube Music's album search: albums, EPs and singles, each with who
/// it's by ("Album • Kenny Mason • 2026").
pub fn parse_album_search(v: &Value, limit: usize) -> Vec<ReleaseRef> {
    let mut rows = Vec::new();
    find_all(v, "musicResponsiveListItemRenderer", &mut rows);
    let mut out: Vec<ReleaseRef> = Vec::new();
    for row in rows {
        if out.len() >= limit {
            break;
        }
        let Some(b) = at(row, &["navigationEndpoint", "browseEndpoint"]) else {
            continue;
        };
        if page_type(b) != "MUSIC_PAGE_TYPE_ALBUM" {
            continue;
        }
        let Some(id) = b
            .get("browseId")
            .and_then(Value::as_str)
            .and_then(|id| release_id(Site::Youtube, id).ok())
        else {
            continue;
        };
        if out.iter().any(|r| r.id == id) {
            continue;
        }
        let title: String = column_runs(row, 0).into_iter().map(run_text).collect();
        let title = title.trim();
        if title.is_empty() {
            continue;
        }
        let parts: Vec<String> = column_runs(row, 1)
            .into_iter()
            .map(run_text)
            .collect::<String>()
            .split(" • ")
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        let kind = parts.iter().find_map(|p| ReleaseKind::from_label(p));
        let year = parts.iter().find_map(|p| year_of(p));
        let artist = parts
            .iter()
            .find(|p| ReleaseKind::from_label(p).is_none() && year_of(p).is_none())
            .cloned();
        out.push(ReleaseRef {
            site: Site::Youtube,
            id,
            title: title.to_string(),
            kind: kind.unwrap_or(ReleaseKind::Album),
            year,
            cover_url: picture(
                &thumbs(at(
                    row,
                    &[
                        "thumbnail",
                        "musicThumbnailRenderer",
                        "thumbnail",
                        "thumbnails",
                    ],
                )),
                544,
            ),
            artist,
        });
    }
    out
}

/// A picture from a list, the one closest to `size` pixels across.
fn closest(list: &[&Value], size: u64) -> Option<String> {
    list.iter()
        .filter_map(|t| {
            let url = https_only(t.get("url")?.as_str())?;
            let w = t.get("width").and_then(Value::as_u64).unwrap_or(0);
            Some((w.abs_diff(size), url))
        })
        .min_by_key(|(d, _)| *d)
        .map(|(_, u)| u)
}

/// Community and YouTube Music's own playlists from the playlist search
/// filters: "Owner • 2.6K views", or "YouTube Music • 104 songs"
/// for its own.
pub fn parse_playlist_search(v: &Value) -> Vec<PlaylistRef> {
    let mut rows = Vec::new();
    find_all(v, "musicResponsiveListItemRenderer", &mut rows);
    let mut out: Vec<PlaylistRef> = Vec::new();
    for row in rows {
        let Some(b) = at(row, &["navigationEndpoint", "browseEndpoint"]) else {
            continue;
        };
        if page_type(b) != "MUSIC_PAGE_TYPE_PLAYLIST" {
            continue;
        }
        let Some(id) = b
            .get("browseId")
            .and_then(Value::as_str)
            .and_then(|id| playlist_id(Site::Youtube, id).ok())
        else {
            continue;
        };
        if out.iter().any(|r| r.id == id) {
            continue;
        }
        let title: String = column_runs(row, 0).into_iter().map(run_text).collect();
        let title = title.trim();
        if title.is_empty() {
            continue;
        }
        let parts: Vec<String> = column_runs(row, 1)
            .into_iter()
            .map(run_text)
            .collect::<String>()
            .split(" • ")
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty() && p != "Playlist")
            .collect();
        let owner = parts.first().cloned();
        let featured = owner.as_deref() == Some("YouTube Music") && id.starts_with("RDCLAK");
        out.push(PlaylistRef {
            site: Site::Youtube,
            id,
            title: title.to_string(),
            subtitle: parts
                .get(1..)
                .map(|p| p.join(" · "))
                .filter(|s| !s.is_empty()),
            owner,
            cover_url: closest(
                &thumbs(at(
                    row,
                    &[
                        "thumbnail",
                        "musicThumbnailRenderer",
                        "thumbnail",
                        "thumbnails",
                    ],
                )),
                576,
            ),
            featured,
        });
    }
    out
}

/// The token for a playlist's next songs: the one at the end of its song
/// shelf (or of the songs a continuation added), never the one for the
/// suggestions under it.
pub fn playlist_continuation(v: &Value) -> Next {
    let songs = find_first(v, "musicPlaylistShelfRenderer")
        .and_then(|s| s.get("contents"))
        .or_else(|| {
            find_first(v, "appendContinuationItemsAction").and_then(|a| a.get("continuationItems"))
        });
    let token = songs
        .and_then(Value::as_array)
        .and_then(|items| items.last())
        .and_then(|last| {
            str_at(
                last,
                &[
                    "continuationItemRenderer",
                    "continuationEndpoint",
                    "continuationCommand",
                    "token",
                ],
            )
        });
    match token {
        Some(t) if valid_token(t) => Next::Token(t.to_string()),
        _ => Next::Done,
    }
}

/// The songs on a playlist page, or on one of its continuation pages.
pub fn parse_playlist_songs(v: &Value) -> Vec<SearchResult> {
    let items = find_first(v, "musicPlaylistShelfRenderer")
        .and_then(|s| s.get("contents"))
        .or_else(|| {
            find_first(v, "appendContinuationItemsAction").and_then(|a| a.get("continuationItems"))
        });
    items
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|i| i.get("musicResponsiveListItemRenderer"))
        .filter_map(|row| {
            if greyed_out(row) {
                parse_unavailable_row(row)
            } else {
                parse_track_row(row, None)
            }
        })
        .map(|mut t| {
            // A playlist's position isn't a track number.
            t.track_number = None;
            t
        })
        .collect()
}

/// A community playlist's page: its header and first songs.
pub fn parse_playlist(v: &Value, id: &str) -> Option<WebPlaylist> {
    let h = find_first(v, "musicResponsiveHeaderRenderer")?;
    let title = runs_text(h.get("title"));
    if title.is_empty() {
        return None;
    }
    // The maker's name: the strapline (YouTube Music's own lists) or the
    // avatar row (people's playlists).
    let owner = Some(runs_text(h.get("straplineTextOne")))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let mut texts = Vec::new();
            find_all(h.get("facepile")?, "content", &mut texts);
            texts
                .into_iter()
                .find_map(|t| t.as_str())
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_string)
        });
    let description = at(
        h,
        &[
            "description",
            "musicDescriptionShelfRenderer",
            "description",
        ],
    )
    .map(|d| runs_text(Some(d)))
    .filter(|d| !d.is_empty());
    // "8.5K views • 96 tracks • 3 hours, 7 minutes".
    let track_count = runs_text(h.get("secondSubtitle"))
        .split(" • ")
        .find_map(|p| {
            let (n, word) = p.trim().split_once(' ')?;
            matches!(
                word,
                "tracks" | "track" | "songs" | "song" | "videos" | "video"
            )
            .then(|| n.replace(',', "").parse::<usize>().ok())
            .flatten()
        });
    let cover_url = closest(
        &thumbs(at(
            h,
            &[
                "thumbnail",
                "musicThumbnailRenderer",
                "thumbnail",
                "thumbnails",
            ],
        )),
        576,
    );
    Some(WebPlaylist {
        site: Site::Youtube,
        id: id.to_string(),
        title,
        owner,
        owner_page: None,
        description,
        cover_url,
        tracks: parse_playlist_songs(v),
        track_count,
        more: false,
        link: playlist_link(Site::Youtube, id),
    })
}

fn parse_video_card(item: &Value) -> Option<SearchResult> {
    let video_id = str_at(item, &["navigationEndpoint", "watchEndpoint", "videoId"])?;
    let (url, source_id) = song_url(video_id)?;
    let subtitle = at(item, &["subtitle", "runs"])
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let artist_run = subtitle
        .iter()
        .find(|r| at(r, &["navigationEndpoint", "browseEndpoint"]).is_some());
    let plays = subtitle
        .iter()
        .map(run_text)
        .find(|t| is_count(t))
        .map(str::to_string);
    Some(SearchResult {
        url,
        source_id,
        title: runs_text(item.get("title")),
        artist: artist_run.map(|r| run_text(r).to_string()),
        artist_page: artist_run.and_then(|r| {
            let id = str_at(r, &["navigationEndpoint", "browseEndpoint", "browseId"])?;
            Some(ArtistKey {
                site: Site::Youtube,
                id: artist_id(Site::Youtube, id).ok()?,
            })
        }),
        cover_url: two_row_thumbs(item)
            .last()
            .and_then(|t| https_only(t.get("url").and_then(Value::as_str))),
        plays,
        ..Default::default()
    })
}

fn parse_artist_card(item: &Value) -> Option<ArtistRef> {
    let b = at(item, &["navigationEndpoint", "browseEndpoint"])?;
    let id = artist_id(Site::Youtube, b.get("browseId")?.as_str()?).ok()?;
    let name = runs_text(item.get("title"));
    if name.is_empty() {
        return None;
    }
    let subtitle = runs_text(item.get("subtitle"));
    Some(ArtistRef {
        site: Site::Youtube,
        id,
        name,
        image: picture(&two_row_thumbs(item), 226),
        subtitle: (!subtitle.is_empty()).then_some(subtitle),
    })
}

fn carousel_items(c: &Value) -> Vec<&Value> {
    c.get("contents")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|i| i.get("musicTwoRowItemRenderer"))
        .collect()
}

pub fn parse_artist(v: &Value, id: &str) -> Option<ArtistPage> {
    let header = v.get("header")?;
    let (h, image, banner_url) = if let Some(h) = header.get("musicImmersiveHeaderRenderer") {
        let t = thumbs(at(
            h,
            &[
                "thumbnail",
                "musicThumbnailRenderer",
                "thumbnail",
                "thumbnails",
            ],
        ));
        (h, None, banner(&t))
    } else {
        let h = header.get("musicVisualHeaderRenderer")?;
        let fg = thumbs(at(
            h,
            &[
                "foregroundThumbnail",
                "musicThumbnailRenderer",
                "thumbnail",
                "thumbnails",
            ],
        ));
        let bg = thumbs(at(
            h,
            &[
                "thumbnail",
                "musicThumbnailRenderer",
                "thumbnail",
                "thumbnails",
            ],
        ));
        (h, picture(&fg, 544), banner(&bg))
    };
    let name = runs_text(h.get("title"));
    if name.is_empty() {
        return None;
    }
    let audience = Some(runs_text(h.get("monthlyListenerCount")))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let subs = runs_text(at(
                h,
                &[
                    "subscriptionButton",
                    "subscribeButtonRenderer",
                    "subscriberCountText",
                ],
            ));
            (!subs.is_empty()).then(|| format!("{subs} subscribers"))
        });
    let sections = v.get("contents")?;
    let description = Some(runs_text(h.get("description")))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let shelf = find_first(sections, "musicDescriptionShelfRenderer")?;
            Some(runs_text(shelf.get("description"))).filter(|s| !s.is_empty())
        });

    let popular: Vec<SearchResult> = find_first(sections, "musicShelfRenderer")
        .and_then(|s| s.get("contents"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| r.get("musicResponsiveListItemRenderer"))
        .filter_map(|r| parse_track_row(r, None))
        .collect();

    let mut page = ArtistPage {
        artist: Artist {
            site: Site::Youtube,
            id: id.to_string(),
            name,
            image,
            banner: banner_url,
            audience,
            description,
            popular,
            videos: Vec::new(),
            link: artist_link(Site::Youtube, id),
        },
        albums: Vec::new(),
        singles: Vec::new(),
        albums_more: None,
        singles_more: None,
        related: Vec::new(),
    };

    let mut carousels = Vec::new();
    find_all(sections, "musicCarouselShelfRenderer", &mut carousels);
    for c in carousels {
        let title_run = at(
            c,
            &[
                "header",
                "musicCarouselShelfBasicHeaderRenderer",
                "title",
                "runs",
                "0",
            ],
        );
        let title = title_run
            .map(run_text)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let more = title_run.and_then(More::read);
        let items = carousel_items(c);
        match title.as_str() {
            "albums" => {
                page.albums = items
                    .iter()
                    .filter_map(|i| parse_release_card(i, ReleaseKind::Album))
                    .collect();
                page.albums_more = more;
            }
            t if t.starts_with("singles") => {
                page.singles = items
                    .iter()
                    .filter_map(|i| parse_release_card(i, ReleaseKind::Single))
                    .collect();
                page.singles_more = more;
            }
            "videos" => {
                page.artist.videos = items.iter().filter_map(|i| parse_video_card(i)).collect();
            }
            t if t.contains("also like") || t == "related" || t == "similar artists" => {
                page.related = items
                    .iter()
                    .filter_map(|i| parse_artist_card(i))
                    .filter(|a| a.id != id)
                    .collect();
            }
            _ => {}
        }
    }
    Some(page)
}

/// The full list behind an artist's "Albums" or "Singles & EPs" link.
pub fn parse_discography(v: &Value, fallback: ReleaseKind) -> Vec<ReleaseRef> {
    let mut items = Vec::new();
    find_all(v, "musicTwoRowItemRenderer", &mut items);
    let mut out: Vec<ReleaseRef> = Vec::new();
    for i in items {
        if let Some(r) = parse_release_card(i, fallback) {
            if !out.iter().any(|o| o.id == r.id) {
                out.push(r);
            }
        }
    }
    out
}

/// The tracks an album page lists by their music video rather than their
/// song: YouTube Music does this for songs that have a video.
pub fn music_video_ids(v: &Value) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    fn walk(v: &Value, out: &mut std::collections::HashSet<String>) {
        match v {
            Value::Object(o) => {
                if let Some(item) = o.get("musicResponsiveListItemRenderer") {
                    let id = str_at(item, &["playlistItemData", "videoId"]);
                    let text = item.to_string();
                    if let Some(id) = id {
                        if text.contains("MUSIC_VIDEO_TYPE_OMV")
                            || text.contains("MUSIC_VIDEO_TYPE_UGC")
                        {
                            out.insert(id.to_string());
                        }
                    }
                    return;
                }
                o.values().for_each(|x| walk(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    walk(v, &mut out);
    out
}

pub fn parse_release(v: &Value, id: &str) -> Option<Release> {
    let h = find_first(v, "musicResponsiveHeaderRenderer")?;
    let title = runs_text(h.get("title"));
    if title.is_empty() {
        return None;
    }
    let parts: Vec<String> = runs_text(h.get("subtitle"))
        .split(" • ")
        .map(|p| p.trim().to_string())
        .collect();
    let kind = parts.iter().find_map(|p| ReleaseKind::from_label(p));
    let year = parts.iter().find_map(|p| year_of(p));
    let artist = Some(runs_text(h.get("straplineTextOne"))).filter(|s| !s.is_empty());
    let artist_page = at(h, &["straplineTextOne", "runs"])
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find_map(|r| {
            let b = at(r, &["navigationEndpoint", "browseEndpoint"])?;
            let id = artist_id(Site::Youtube, b.get("browseId")?.as_str()?).ok()?;
            Some(ArtistKey {
                site: Site::Youtube,
                id,
            })
        });
    let cover_url = picture(
        &thumbs(at(
            h,
            &[
                "thumbnail",
                "musicThumbnailRenderer",
                "thumbnail",
                "thumbnails",
            ],
        )),
        544,
    );

    let shelf = v
        .get("contents")
        .and_then(|c| c.get("twoColumnBrowseResultsRenderer"))
        .and_then(|c| c.get("secondaryContents"))
        .and_then(|c| find_first(c, "musicShelfRenderer"))
        .or_else(|| find_first(v, "musicShelfRenderer"));
    let rows: Vec<&Value> = shelf
        .and_then(|s| s.get("contents"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| r.get("musicResponsiveListItemRenderer"))
        .collect();
    let mut tracks = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        if let Some(mut t) = parse_track_row(row, cover_url.as_deref()) {
            t.album = Some(title.clone());
            if t.artist.is_none() {
                t.artist = artist.clone();
                t.artist_page = artist_page.clone();
            }
            t.track_number = t.track_number.or(Some(i as u32 + 1));
            tracks.push(t);
        }
    }
    // "34 songs • 2 hours, 5 minutes".
    let count = runs_text(h.get("secondSubtitle"))
        .split_whitespace()
        .next()
        .and_then(|n| n.replace(',', "").parse::<usize>().ok())
        .unwrap_or(rows.len());
    Some(Release {
        videos_pending: false,
        site: Site::Youtube,
        id: id.to_string(),
        title,
        kind,
        year,
        artist,
        artist_page,
        cover_url,
        track_count: count.max(tracks.len()),
        tracks,
        link: release_link(Site::Youtube, id),
        stats: None,
        description: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// Every playlist row object in a page, to change one for a test.
    fn rows(v: &mut Value) -> Vec<&mut Value> {
        let mut out = Vec::new();
        fn walk<'a>(v: &'a mut Value, out: &mut Vec<&'a mut Value>) {
            match v {
                Value::Object(m) => {
                    if m.contains_key("musicResponsiveListItemRenderer") {
                        out.push(m.get_mut("musicResponsiveListItemRenderer").unwrap());
                        return;
                    }
                    for x in m.values_mut() {
                        walk(x, out);
                    }
                }
                Value::Array(a) => {
                    for x in a {
                        walk(x, out);
                    }
                }
                _ => {}
            }
        }
        walk(v, &mut out);
        out
    }

    #[test]
    fn grayed_out_playlist_songs_are_kept_as_unavailable() {
        let mut v = fixture("ytm_playlist.json");
        let all = parse_playlist_songs(&v);
        assert!(all.len() >= 2);
        {
            let mut rs = rows(&mut v);
            rs[0]["musicItemRendererDisplayPolicy"] =
                json!("MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT");
            // A removed song whose row no longer names its video.
            rs[1]["musicItemRendererDisplayPolicy"] =
                json!("MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT");
            if let Some(m) = rs[1].as_object_mut() {
                m.remove("playlistItemData");
                m.remove("overlay");
            }
            strip_watch(rs[1]);
        }
        let got = parse_playlist_songs(&v);
        assert_eq!(got.len(), all.len(), "grayed rows stay in their places");
        assert!(got[0].unavailable && got[1].unavailable && !got[2].unavailable);
        assert_eq!(got[0].title, all[0].title);
        assert_eq!(got[0].url, all[0].url);
        assert_eq!(got[1].title, all[1].title);
        assert_eq!(got[1].url, "");
        // Albums and artist pages still leave grayed rows out.
        let mut row = rows(&mut v)[0].clone();
        row["musicItemRendererDisplayPolicy"] =
            json!("MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT");
        assert!(parse_track_row(&row, None).is_none());
    }

    fn strip_watch(v: &mut Value) {
        match v {
            Value::Object(m) => {
                m.remove("watchEndpoint");
                for x in m.values_mut() {
                    strip_watch(x);
                }
            }
            Value::Array(a) => a.iter_mut().for_each(strip_watch),
            _ => {}
        }
    }

    #[test]
    fn artist_search() {
        let r = parse_artist_search(&fixture("ytm_search_artists.json"), 10);
        assert!(!r.is_empty());
        assert_eq!(r[0].name, "Kenny Mason");
        assert_eq!(r[0].id, "UCWHyQ2-tYWMrWCZH_fpRjDA");
        assert_eq!(r[0].subtitle.as_deref(), Some("501K monthly audience"));
        assert!(r[0]
            .image
            .as_deref()
            .unwrap()
            .contains("=w226-h226-p-l90-rj"));
        assert!(r.iter().all(|a| a.id.starts_with("UC")));
    }

    #[test]
    fn artist_page() {
        let p = parse_artist(&fixture("ytm_artist.json"), "UCWHyQ2-tYWMrWCZH_fpRjDA").unwrap();
        let a = &p.artist;
        assert_eq!(a.name, "Kenny Mason");
        assert_eq!(a.audience.as_deref(), Some("501K monthly audience"));
        assert!(a.banner.as_deref().unwrap().contains("w1440-h600"));
        assert!(a
            .description
            .as_deref()
            .unwrap()
            .starts_with("Edwin Kenneth Green Jr."));
        assert_eq!(a.popular.len(), 5);
        let top = &a.popular[0];
        assert_eq!(top.title, "Dance Now");
        assert_eq!(top.source_id, "xQZXmIwd_T8");
        assert_eq!(top.url, "https://music.youtube.com/watch?v=xQZXmIwd_T8");
        assert_eq!(top.artist.as_deref(), Some("JID & Kenny Mason"));
        assert_eq!(
            top.album.as_deref(),
            Some("The Forever Story (Extended Version)")
        );
        assert_eq!(top.plays.as_deref(), Some("59M plays"));
        // The title opens the album, and each credited artist their own page.
        assert_eq!(
            top.release_page.as_ref().map(|k| k.id.as_str()),
            Some("MPREb_m6zbpBPg3Es")
        );
        let credits: Vec<_> = top
            .artists
            .iter()
            .map(|c| (c.text.as_str(), c.page.as_ref().map(|k| k.id.as_str())))
            .collect();
        assert_eq!(
            credits,
            [
                ("JID", Some("UCRlGNubLJBgW9VRCuiUnuYw")),
                (" & ", None),
                ("Kenny Mason", Some("UCWHyQ2-tYWMrWCZH_fpRjDA")),
            ]
        );
        assert_eq!(
            top.artist_page.as_ref().unwrap().id,
            "UCRlGNubLJBgW9VRCuiUnuYw"
        );
        assert!(top
            .cover_url
            .as_deref()
            .unwrap()
            .ends_with("=w544-h544-l90-rj"));

        assert_eq!(p.albums.len(), 8);
        assert_eq!(p.albums[0].title, "BULLDAWG: GRAVEYARD SHIFT");
        assert_eq!(p.albums[0].kind, ReleaseKind::Album);
        assert_eq!(p.albums[0].year, Some(2026));
        assert!(p.albums_more.is_none(), "all albums fit on the page");
        assert_eq!(p.singles[0].kind, ReleaseKind::Single);
        let more = p.singles_more.as_ref().unwrap();
        assert_eq!(more.browse_id, "MPADUCWHyQ2-tYWMrWCZH_fpRjDA");
        assert_eq!(more.params, "ggMIegYIAhoCAQI%3D");

        assert!(!a.videos.is_empty());
        assert_eq!(a.videos[0].title, "MESMERIZED (feat. nomi.)");
        assert_eq!(a.videos[0].plays.as_deref(), Some("16K views"));
        assert_eq!(p.related.len(), 10);
        assert_eq!(p.related[0].name, "Trevor Spitta");
        assert_eq!(p.related[0].subtitle.as_deref(), Some("17.3K subscribers"));
    }

    #[test]
    fn discography_list() {
        let r = parse_discography(&fixture("ytm_discography.json"), ReleaseKind::Album);
        assert_eq!(r.len(), 15);
        assert_eq!(r[0].title, "KID A MNESIA");
        assert_eq!(r[0].id, "MPREb_E7NpKw54NIT");
        assert_eq!(r[0].year, Some(2021));
        assert_eq!(r[0].kind, ReleaseKind::Album);
    }

    #[test]
    fn album_page() {
        let a = parse_release(&fixture("ytm_album.json"), "MPREb_E7NpKw54NIT").unwrap();
        assert_eq!(a.title, "KID A MNESIA");
        assert_eq!(a.kind, Some(ReleaseKind::Album));
        assert_eq!(a.year, Some(2021));
        assert_eq!(a.artist.as_deref(), Some("Radiohead"));
        assert_eq!(
            a.artist_page.as_ref().unwrap().id,
            "UCr_iyUANcn9OX_yy9piYoLw"
        );
        assert_eq!(a.track_count, 34);
        assert_eq!(a.tracks.len(), 34);
        let t = &a.tracks[0];
        assert_eq!(t.title, "Everything In Its Right Place");
        assert_eq!(t.track_number, Some(1));
        assert_eq!(t.duration, Some(252.0));
        assert_eq!(t.artist.as_deref(), Some("Radiohead"), "the album's artist");
        assert_eq!(t.album.as_deref(), Some("KID A MNESIA"));
        assert_eq!(t.plays.as_deref(), Some("66M plays"));
        assert_eq!(t.cover_url, a.cover_url);
        assert_eq!(a.tracks[33].track_number, Some(34));
    }

    #[test]
    fn single_page() {
        let a = parse_release(&fixture("ytm_single.json"), "MPREb_i9VZdpk3p8K").unwrap();
        assert_eq!(a.kind, Some(ReleaseKind::Single));
        assert_eq!(a.tracks.len(), 1);
        assert_eq!(a.tracks[0].duration, Some(320.0));
    }

    #[test]
    fn only_discography_links_are_followed() {
        let ok = json!({"navigationEndpoint": {"browseEndpoint": {"browseId": "MPADUCx", "params": "ggMIegYIAhoCAQI%3D"}}});
        assert!(More::read(&ok).is_some());
        let bad =
            json!({"navigationEndpoint": {"browseEndpoint": {"browseId": "VLPLx", "params": "a"}}});
        assert!(More::read(&bad).is_none());
        let bad = json!({"navigationEndpoint": {"browseEndpoint": {"browseId": "MPADx", "params": "a b"}}});
        assert!(More::read(&bad).is_none());
    }

    #[test]
    fn album_search_reads_kind_artist_and_year() {
        let r = parse_album_search(&fixture("ytm_search_albums.json"), 10);
        assert_eq!(r.len(), 3, "artists and repeats are left out");
        assert_eq!(r[0].id, "MPREb_KoDnqehgld3");
        assert_eq!(r[0].title, "BULLDAWG");
        assert_eq!(r[0].kind, ReleaseKind::Album);
        assert_eq!(r[0].year, Some(2026));
        assert_eq!(r[0].artist.as_deref(), Some("Kenny Mason"));
        assert!(r[0].cover_url.is_some());
        assert_eq!(r[1].kind, ReleaseKind::Single);
        assert_eq!(r[2].kind, ReleaseKind::Ep);
        assert_eq!(r[2].year, None);
        assert_eq!(
            parse_album_search(&fixture("ytm_search_albums.json"), 1).len(),
            1
        );
    }
}

#[cfg(test)]
mod square_tests {
    use super::square_from_banner;

    #[test]
    fn crops_google_banners_only() {
        assert_eq!(
            square_from_banner("https://yt3.googleusercontent.com/WH-abc=w1440-h600-p-l90-rj")
                .as_deref(),
            Some("https://yt3.googleusercontent.com/WH-abc=w544-h544-p-l90-rj")
        );
        assert_eq!(square_from_banner("https://example.com/a=w1440"), None);
        assert_eq!(
            square_from_banner("https://yt3.googleusercontent.com/nothing"),
            None
        );
    }
}

#[cfg(test)]
mod video_tests {
    use super::*;

    #[test]
    fn an_album_page_marks_its_music_videos() {
        let v = json!({"contents": [
            {"musicResponsiveListItemRenderer": {"playlistItemData": {"videoId": "tbu9RtakIWo"},
                "x": {"musicVideoType": "MUSIC_VIDEO_TYPE_OMV"}}},
            {"musicResponsiveListItemRenderer": {"playlistItemData": {"videoId": "BnPSlU0EimI"},
                "x": {"musicVideoType": "MUSIC_VIDEO_TYPE_ATV"}}}
        ]});
        let ids = music_video_ids(&v);
        assert!(ids.contains("tbu9RtakIWo"));
        assert!(!ids.contains("BnPSlU0EimI"));
    }
}
