//! Cover art for the Discord card. Discord can only show a picture from a
//! web link, never a file on this PC, so a song gets, in order:
//!
//! 1. its saved web cover, else the stream's own thumbnail;
//! 2. the picture on the song's own YouTube or SoundCloud page, for a song
//!    that only has the link (a file copied into the library);
//! 3. an exact album-and-artist match from the Cover Art Archive (found
//!    through MusicBrainz), remembered so an album is looked up once;
//! 4. nothing: Discord's default icon. Never a guess.
//!
//! Only the song's link or the album and artist names leave this PC, never
//! files.

use std::time::Duration;

use murmur_core::listens::ListenSong;
use murmur_core::source_url::{self, Site};
use murmur_core::{names, settings, Database};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Discord refuses picture links longer than this.
const MAX_URL: usize = 256;
/// A "nothing found" answer is asked again after a week.
const RETRY_AFTER: i64 = 7 * 24 * 3600;
const USER_AGENT: &str = "Murmur/1.0 (desktop music player)";

#[derive(Serialize, Deserialize)]
struct Cached {
    url: Option<String>,
    at: i64,
}

fn web_link(u: &str) -> Option<String> {
    let u = u.trim();
    ((u.starts_with("https://") || u.starts_with("http://")) && u.len() <= MAX_URL)
        .then(|| u.to_string())
}

fn saved_cover(db: &Database, track_id: i64) -> Option<String> {
    db.conn()
        .query_row(
            "SELECT cover_url FROM tracks WHERE id = ?1",
            [track_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .ok()
        .flatten()
        .and_then(|u| web_link(&u))
}

fn cache_key(album: &str, artist: &str) -> String {
    format!("discord.art:{}|{}", names::fold(album), names::fold(artist))
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn client() -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(8))
        .build()
        .ok()
}

/// Where a public song page's picture is found.
#[derive(Debug, PartialEq)]
enum Page {
    /// The picture itself: YouTube's addresses are made from the video's ID.
    Picture(String),
    /// SoundCloud has to be asked (its public oEmbed), with this link.
    Ask(String),
}

fn page(url: &str) -> Option<Page> {
    // Only pages that may be linked: never a private SoundCloud share link.
    let link = crate::listen_link(url)?;
    let clean = source_url::clean(&link).ok()?;
    match clean.site {
        // `mqdefault` always exists and has no black bars.
        Site::Youtube | Site::YoutubeMusic => Some(Page::Picture(format!(
            "https://i.ytimg.com/vi/{}/mqdefault.jpg",
            clean.source_id?
        ))),
        Site::Soundcloud => Some(Page::Ask(link)),
    }
}

/// The picture for a public SoundCloud song. The embed service answers
/// first; it refuses songs whose uploader turned embedding off, and then the
/// picture the song's page offers to link previews is used.
async fn soundcloud_picture(link: &str) -> Option<String> {
    let client = client()?;
    let embed = client
        .get("https://soundcloud.com/oembed")
        .query(&[("format", "json"), ("url", link)])
        .send()
        .await
        .ok()?;
    if let Ok(embed) = embed.error_for_status() {
        let body: Value = embed.json().await.ok()?;
        if let Some(u) = body["thumbnail_url"].as_str().and_then(web_link) {
            return Some(u);
        }
    }
    let page = client
        .get(link)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .await
        .ok()?;
    preview_picture(&page)
}

/// The picture a SoundCloud page names for link previews (`og:image`), from
/// SoundCloud's own picture server only.
fn preview_picture(page: &str) -> Option<String> {
    let (_, rest) = page.split_once("<meta property=\"og:image\" content=\"")?;
    let url = web_link(rest.split_once('"')?.0)?;
    let host = url.strip_prefix("https://")?.split('/').next()?;
    host.ends_with(".sndcdn.com").then_some(url)
}

/// The release group in a MusicBrainz answer whose title and artist both
/// match exactly, if any.
pub(crate) fn exact_group(body: &Value, album: &str, artist: &str) -> Option<String> {
    let want_album = names::fold(album);
    let want_artists = names::artist_keys(artist);
    body["release-groups"].as_array()?.iter().find_map(|g| {
        let title = names::fold(g["title"].as_str()?);
        if title != want_album {
            return None;
        }
        let credit: String = g["artist-credit"]
            .as_array()?
            .iter()
            .filter_map(|c| c["name"].as_str())
            .collect::<Vec<_>>()
            .join(" & ");
        let have = names::artist_keys(&credit);
        let same = !have.is_empty()
            && have.len() == want_artists.len()
            && have.iter().all(|h| {
                want_artists
                    .iter()
                    .any(|w| names::fold(w) == names::fold(h))
            });
        same.then(|| g["id"].as_str().map(str::to_string)).flatten()
    })
}

async fn lookup(album: &str, artist: &str) -> Option<String> {
    let client = client()?;
    let q = format!(
        "releasegroup:\"{}\" AND artist:\"{}\"",
        album.replace('"', " "),
        artist.replace('"', " ")
    );
    let body: Value = client
        .get("https://musicbrainz.org/ws/2/release-group/")
        .query(&[("query", q.as_str()), ("fmt", "json"), ("limit", "5")])
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    let id = exact_group(&body, album, artist)?;
    // The archive answers with a redirect to the picture itself; Discord is
    // given that final link.
    let resp = client
        .get(format!(
            "https://coverartarchive.org/release-group/{id}/front-500"
        ))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    web_link(resp.url().as_str())
}

/// The picture link for a song, or none.
pub(crate) async fn find(db: &Database, song: &ListenSong) -> Option<String> {
    if let Some(u) = song.track_id.and_then(|id| saved_cover(db, id)) {
        return Some(u);
    }
    // A song streamed from search has no saved cover: the site's own
    // thumbnail for that very song is exact, so it is used.
    if let Some(u) = song.cover_url.as_deref().and_then(web_link) {
        return Some(u);
    }
    match song.url.as_deref().and_then(page) {
        Some(Page::Picture(u)) => return Some(u),
        Some(Page::Ask(link)) => {
            let key = format!("discord.art-link:{link}");
            // Only a picture that was found is kept: a refusal or a lost
            // connection is asked again the next time the song plays.
            if let Ok(Some(Cached { url: Some(u), .. })) = settings::get(&db.conn(), &key) {
                return Some(u);
            }
            if let Some(u) = soundcloud_picture(&link).await {
                let kept = Cached {
                    url: Some(u.clone()),
                    at: now(),
                };
                let _ = settings::set(&db.conn(), &key, &kept);
                return Some(u);
            }
        }
        None => {}
    }
    let album = song
        .album
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let artist = song
        .artist
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let key = cache_key(album, artist);
    if let Ok(Some(c)) = settings::get::<Cached>(&db.conn(), &key) {
        if c.url.is_some() || now() - c.at < RETRY_AFTER {
            return c.url;
        }
    }
    let url = lookup(album, artist).await;
    let _ = settings::set(
        &db.conn(),
        &key,
        &Cached {
            url: url.clone(),
            at: now(),
        },
    );
    url
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body() -> Value {
        json!({"release-groups": [
            {"id": "a1", "title": "Other Album", "artist-credit": [{"name": "Someone"}]},
            {"id": "b2", "title": "Dont Look Back!", "artist-credit": [{"name": "The Band"}]},
        ]})
    }

    #[test]
    fn only_an_exact_album_and_artist_counts() {
        assert_eq!(
            exact_group(&body(), "Don't Look Back", "The Band").as_deref(),
            Some("b2")
        );
        assert_eq!(
            exact_group(&body(), "Don't Look Back", "Another Band"),
            None
        );
        assert_eq!(exact_group(&body(), "Dont Look", "The Band"), None);
    }

    #[test]
    fn a_copied_files_link_gives_its_picture() {
        assert_eq!(
            page("https://music.youtube.com/watch?v=abcdefghijk"),
            Some(Page::Picture(
                "https://i.ytimg.com/vi/abcdefghijk/mqdefault.jpg".into()
            ))
        );
        assert_eq!(
            page("https://soundcloud.com/otuka/lights"),
            Some(Page::Ask("https://soundcloud.com/otuka/lights".into()))
        );
        assert_eq!(page("https://soundcloud.com/otuka/lights/s-AbC12"), None);
        assert_eq!(page("https://example.com/song"), None);
    }

    #[test]
    fn a_page_gives_its_preview_picture_from_soundcloud_only() {
        let page = |u: &str| format!("<head><meta property=\"og:image\" content=\"{u}\"></head>");
        let good = "https://i1.sndcdn.com/artworks-abc-t500x500.jpg";
        assert_eq!(preview_picture(&page(good)).as_deref(), Some(good));
        assert_eq!(preview_picture(&page("https://example.com/a.jpg")), None);
        assert_eq!(preview_picture("<head></head>"), None);
    }

    #[test]
    fn only_short_web_links_are_used() {
        assert!(web_link("https://x.test/a.jpg").is_some());
        assert!(web_link("C:\\art\\a.jpg").is_none());
        assert!(web_link(&format!("https://x.test/{}", "a".repeat(300))).is_none());
    }
}
