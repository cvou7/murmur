//! SoundCloud artist and album pages.
//!
//! Read from SoundCloud's public web pages, the same HTML any browser or
//! search engine gets, plus yt-dlp's flat listings:
//!
//! - The profile (name, picture, banner, followers, description) is in the
//!   page's own startup data (`window.__sc_hydration`).
//! - Track and album lists are in the page's plain-HTML version (the
//!   `<noscript>` part written for search engines): title, link, artist,
//!   date and length. It holds the first ten uploads, the popular tracks, an
//!   account's albums, an album's first tracks and the recommended tracks.
//! - The full list of an account's uploads comes from yt-dlp's flat listing,
//!   which has IDs, titles and links but no lengths. An album page lists all
//!   its track IDs but only the first few in full; the rest are matched to
//!   the account's uploads by ID.
//!
//! yt-dlp stays the only thing that talks to SoundCloud's API, and nothing
//! here gets around anything: these are the pages SoundCloud serves to anyone.

use murmur_core::source_url;
use serde_json::Value;

use crate::pages::{artist_id, https_only, release_id, ArtistKey, ArtistRef, ReleaseKind, Site};
use crate::SearchResult;

/// The value SoundCloud puts in `window.__sc_hydration`.
pub fn hydration(html: &str) -> Vec<Value> {
    let Some(i) = html.find("window.__sc_hydration") else {
        return Vec::new();
    };
    let rest = &html[i..];
    let Some(eq) = rest.find('=') else {
        return Vec::new();
    };
    let json = rest[eq + 1..].trim_start();
    serde_json::Deserializer::from_str(json)
        .into_iter::<Value>()
        .next()
        .and_then(Result::ok)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

pub fn hydrated<'a>(items: &'a [Value], kind: &str) -> Option<&'a Value> {
    items
        .iter()
        .find(|x| x.get("hydratable").and_then(Value::as_str) == Some(kind))
        .and_then(|x| x.get("data"))
}

/// SoundCloud pictures come in fixed sizes named in the link.
pub fn sized(url: Option<&str>, size: &str) -> Option<String> {
    let url = https_only(url)?;
    Some(url.replacen("-large.", &format!("-{size}."), 1))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub banner: Option<String>,
    pub followers: Option<u64>,
    pub description: Option<String>,
}

pub fn profile(html: &str) -> Option<Profile> {
    let h = hydration(html);
    let u = hydrated(&h, "user")?;
    let s = |k: &str| {
        u.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let id = artist_id(Site::Soundcloud, s("permalink")?).ok()?;
    Some(Profile {
        name: s("username").unwrap_or(&id).to_string(),
        id,
        avatar: sized(s("avatar_url"), "t500x500"),
        banner: u
            .get("visuals")
            .and_then(|v| v.get("visuals"))
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(|v| https_only(v.get("visual_url").and_then(Value::as_str))),
        followers: u.get("followers_count").and_then(Value::as_u64),
        description: s("description").map(str::to_string),
    })
}

impl Profile {
    pub fn followers_text(&self) -> Option<String> {
        self.followers
            .map(|n| format!("{} followers", short_count(n)))
    }

    pub fn as_ref(&self) -> ArtistRef {
        ArtistRef {
            site: Site::Soundcloud,
            id: self.id.clone(),
            name: self.name.clone(),
            image: self.avatar.clone(),
            subtitle: self.followers_text(),
        }
    }
}

/// 29908 → "29.9K", the way the sites write counts.
pub fn short_count(n: u64) -> String {
    let (v, unit) = match n {
        0..=999 => return n.to_string(),
        1_000..=999_999 => (n as f64 / 1e3, "K"),
        1_000_000..=999_999_999 => (n as f64 / 1e6, "M"),
        _ => (n as f64 / 1e9, "B"),
    };
    let s = if v < 100.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.0}")
    };
    format!("{}{unit}", s.trim_end_matches(".0"))
}

/// One entry of a plain-HTML list: a track or an album.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// "/kennymason/hit" or "/kennymason/sets/bulldawg".
    pub path: String,
    pub title: String,
    pub by_name: Option<String>,
    pub by_path: Option<String>,
    pub year: Option<u16>,
    /// `YYYY-MM-DD` the entry was published.
    pub date: Option<String>,
    pub duration: Option<f64>,
}

/// The entries of the page's plain-HTML version, in page order.
pub fn entries(html: &str) -> Vec<Entry> {
    // The first <noscript> is the "JavaScript is disabled" notice.
    let Some(start) = html.match_indices("<noscript").nth(1).map(|(i, _)| i) else {
        return Vec::new();
    };
    let end = html[start..]
        .find("</noscript>")
        .map(|e| start + e)
        .unwrap_or(html.len());
    let body = &html[start..end];
    let mut out = Vec::new();
    for chunk in body.split("<article").skip(1) {
        // Only list entries have a linked name in an <h2>; the page's own
        // header uses <h1>, comments use a plain <h2>.
        let Some(h2) = chunk.find("<h2 itemprop=\"name\">") else {
            continue;
        };
        let chunk = &chunk[h2..];
        let Some((path, title)) = link_after(chunk, "<a itemprop=\"url\" href=\"") else {
            continue;
        };
        let by = chunk
            .find("by <a href=\"")
            .and_then(|i| link_after(&chunk[i..], "<a href=\""));
        let published = between(chunk, "<time pubdate>", "</time>");
        let date = published
            .and_then(|d| d.get(..10))
            .filter(|d| d.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
            .map(str::to_string);
        let year = published
            .and_then(|d| d.get(..4))
            .and_then(|y| y.parse().ok());
        let duration =
            between(chunk, "itemprop=\"duration\" content=\"", "\"").and_then(iso_duration);
        out.push(Entry {
            path,
            title,
            by_name: by.as_ref().map(|b| b.1.clone()),
            by_path: by.map(|b| b.0),
            year,
            date,
            duration,
        });
    }
    out
}

/// Sets from SoundCloud's search page (`/search/sets?q=`): its plain-HTML
/// version lists each result as a link. Release ID ("name/sets/album") and
/// title, in the page's order, each once.
pub fn search_sets(html: &str) -> Vec<(String, String)> {
    let start = html
        .match_indices("<noscript")
        .nth(1)
        .map(|(i, _)| i)
        .unwrap_or(0);
    let end = html[start..]
        .find("</noscript>")
        .map(|e| start + e)
        .unwrap_or(html.len());
    let body = &html[start..end];
    let mut out: Vec<(String, String)> = Vec::new();
    let mut rest = body;
    while let Some(i) = rest.find("<a href=\"") {
        let chunk = &rest[i..];
        rest = &rest[i + 1..];
        let Some((path, title)) = link_after(chunk, "<a href=\"") else {
            continue;
        };
        let url = format!("https://soundcloud.com{path}");
        let Some(crate::pages::Page::Release { id, .. }) = crate::pages::page_for_link(&url) else {
            continue;
        };
        if !out.iter().any(|(r, _)| *r == id) {
            out.push((id, title));
        }
    }
    out
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let i = s.find(start)? + start.len();
    let j = s[i..].find(end)?;
    Some(&s[i..i + j])
}

/// The link and text of the first `<a …>` starting at `opener`.
fn link_after(s: &str, opener: &str) -> Option<(String, String)> {
    let i = s.find(opener)? + opener.len();
    let rest = &s[i..];
    let q = rest.find('"')?;
    let href = decode(&rest[..q]);
    let gt = rest.find('>')?;
    let close = rest[gt..].find("</a>")?;
    let text = decode(rest[gt + 1..gt + close].trim());
    (href.starts_with('/') && !text.is_empty()).then_some((href, text))
}

/// "PT00H03M06S" → 186.
pub fn iso_duration(s: &str) -> Option<f64> {
    let s = s.strip_prefix("PT")?;
    let mut total = 0.0;
    let mut num = String::new();
    for c in s.chars() {
        match c {
            '0'..='9' | '.' => num.push(c),
            'H' | 'M' | 'S' => {
                let n: f64 = num.parse().ok()?;
                num.clear();
                total += n * match c {
                    'H' => 3600.0,
                    'M' => 60.0,
                    _ => 1.0,
                };
            }
            _ => return None,
        }
    }
    (num.is_empty() && total > 0.0).then_some(total)
}

/// Decodes the HTML entities SoundCloud uses in names and titles.
pub fn decode(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(semi) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..semi];
        let ch = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16)
                .ok()
                .and_then(char::from_u32),
            n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The profile a "/name" path names.
pub fn artist_key(path: &str) -> Option<ArtistKey> {
    let id = artist_id(Site::Soundcloud, path.trim_matches('/')).ok()?;
    Some(ArtistKey {
        site: Site::Soundcloud,
        id,
    })
}

impl Entry {
    /// A track entry as a song row, with its cleaned link.
    pub fn track(&self) -> Option<SearchResult> {
        let clean = source_url::clean(&format!("https://soundcloud.com{}", self.path)).ok()?;
        Some(SearchResult {
            url: clean.url,
            title: self.title.clone(),
            artist: self.by_name.clone(),
            artist_page: self.by_path.as_deref().and_then(artist_key),
            duration: self.duration,
            ..Default::default()
        })
    }

    /// An album entry's release ID ("name/sets/album").
    pub fn release_id(&self) -> Option<String> {
        release_id(Site::Soundcloud, self.path.trim_start_matches('/')).ok()
    }
}

/// Tracks from yt-dlp's flat listing of an account's uploads: ID, title and
/// link, no length.
pub fn flat_tracks(v: &Value) -> Vec<(String, SearchResult)> {
    let mut out: Vec<(String, SearchResult)> = Vec::new();
    for e in v
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(Ok(clean)) = e.get("url").and_then(Value::as_str).map(source_url::clean) else {
            continue;
        };
        let id = match e.get("id") {
            Some(Value::String(s)) if s.bytes().all(|b| b.is_ascii_digit()) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => continue,
        };
        if out.iter().any(|(i, _)| *i == id) {
            continue;
        }
        let title = e
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        out.push((
            id.clone(),
            SearchResult {
                artist_page: artist_key(
                    clean
                        .url
                        .trim_start_matches("https://soundcloud.com/")
                        .split('/')
                        .next()
                        .unwrap_or(""),
                ),
                url: clean.url,
                source_id: id,
                title,
                ..Default::default()
            },
        ));
    }
    out
}

/// Albums from yt-dlp's flat listing of an account's `/albums`: release ID
/// ("name/sets/album") and title, in the site's order.
pub fn flat_sets(v: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for e in v
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(url) = e.get("url").and_then(Value::as_str) else {
            continue;
        };
        let Some(crate::pages::Page::Release { id, .. }) = crate::pages::page_for_link(url) else {
            continue;
        };
        let title = e
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if title.is_empty() || out.iter().any(|(i, _)| *i == id) {
            continue;
        }
        out.push((id, decode(title)));
    }
    out
}

/// What a SoundCloud song's own page says about it.
#[derive(Debug, Clone)]
pub struct TrackInfo {
    pub title: String,
    pub artist: Option<String>,
    pub artist_page: Option<ArtistKey>,
    pub year: Option<u16>,
    pub released: Option<String>,
    pub cover_url: Option<String>,
    pub duration: Option<f64>,
    pub plays: Option<u64>,
    pub likes: Option<u64>,
    pub description: Option<String>,
}

/// A song page's startup data (the `sound` it carries).
pub fn track_info(html: &str) -> Option<TrackInfo> {
    let h = hydration(html);
    let p = hydrated(&h, "sound")?;
    let s = |v: &Value, k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let user = p.get("user").cloned().unwrap_or(Value::Null);
    let released = ["release_date", "created_at"].iter().find_map(|k| s(p, k));
    Some(TrackInfo {
        title: s(p, "title")?,
        artist: p
            .get("publisher_metadata")
            .and_then(|m| s(m, "artist"))
            .or_else(|| s(&user, "username")),
        artist_page: s(&user, "permalink").and_then(|n| artist_key(&n)),
        year: released
            .as_deref()
            .and_then(|d| d.get(..4))
            .and_then(|y| y.parse().ok()),
        released,
        cover_url: sized(s(p, "artwork_url").as_deref(), "t500x500")
            .or_else(|| sized(s(&user, "avatar_url").as_deref(), "t500x500")),
        duration: p
            .get("full_duration")
            .or_else(|| p.get("duration"))
            .and_then(Value::as_f64)
            .map(|ms| ms / 1000.0),
        plays: p.get("playback_count").and_then(Value::as_u64),
        likes: p
            .get("likes_count")
            .or_else(|| p.get("favoritings_count"))
            .and_then(Value::as_u64),
        description: s(p, "description"),
    })
}

/// What an album page's startup data says about it.
#[derive(Debug, Clone)]
pub struct SetInfo {
    pub title: String,
    pub kind: Option<ReleaseKind>,
    pub year: Option<u16>,
    pub cover_url: Option<String>,
    pub artist: Option<String>,
    pub artist_page: Option<ArtistKey>,
    /// Every track ID in album order.
    pub track_ids: Vec<String>,
    /// The tracks SoundCloud sent in full (the first few), by ID.
    pub known: Vec<(String, SearchResult)>,
    /// A playlist (songs gathered by someone), not an album, EP or single.
    pub playlist: bool,
    pub description: Option<String>,
}

pub fn set_info(html: &str) -> Option<SetInfo> {
    let h = hydration(html);
    let p = hydrated(&h, "playlist")?;
    let s = |v: &Value, k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let title = s(p, "title")?;
    let user = p.get("user").cloned().unwrap_or(Value::Null);
    let year = ["release_date", "published_at", "display_date", "created_at"]
        .iter()
        .find_map(|k| s(p, k))
        .and_then(|d| d.get(..4).and_then(|y| y.parse().ok()));
    let kind = match s(p, "set_type").as_deref() {
        Some("album") | Some("compilation") => Some(ReleaseKind::Album),
        Some("ep") => Some(ReleaseKind::Ep),
        Some("single") => Some(ReleaseKind::Single),
        _ => None,
    };
    let playlist = kind.is_none() && p.get("is_album").and_then(Value::as_bool) != Some(true);
    let cover_url = sized(s(p, "artwork_url").as_deref(), "t500x500");
    let mut track_ids = Vec::new();
    let mut known = Vec::new();
    for t in p
        .get("tracks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(id) = t.get("id").and_then(Value::as_u64).map(|n| n.to_string()) else {
            continue;
        };
        track_ids.push(id.clone());
        let Some(url) = s(t, "permalink_url").and_then(|u| source_url::clean(&u).ok()) else {
            continue;
        };
        let Some(title) = s(t, "title") else {
            continue;
        };
        let tu = t.get("user").cloned().unwrap_or(Value::Null);
        let artist = t
            .get("publisher_metadata")
            .and_then(|m| s(m, "artist"))
            .or_else(|| s(&tu, "username"));
        known.push((
            id.clone(),
            SearchResult {
                url: url.url,
                source_id: id,
                title,
                artist,
                artist_page: s(&tu, "permalink").and_then(|p| artist_key(&p)),
                duration: t
                    .get("duration")
                    .and_then(Value::as_f64)
                    .map(|ms| ms / 1000.0),
                cover_url: sized(s(t, "artwork_url").as_deref(), "t500x500"),
                ..Default::default()
            },
        ));
    }
    Some(SetInfo {
        title,
        kind,
        year,
        cover_url,
        artist: s(&user, "username"),
        artist_page: s(&user, "permalink").and_then(|p| artist_key(&p)),
        track_ids,
        known,
        playlist,
        description: s(p, "description"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn profile_from_startup_data() {
        let p = profile(&fixture("sc_popular.html")).unwrap();
        assert_eq!(p.id, "kennymason");
        assert_eq!(p.name, "KENNY MASON");
        assert_eq!(p.followers, Some(29908));
        assert_eq!(p.followers_text().as_deref(), Some("29.9K followers"));
        assert!(p.avatar.as_deref().unwrap().ends_with("-t500x500.jpg"));
        assert!(p
            .banner
            .as_deref()
            .unwrap()
            .starts_with("https://i1.sndcdn.com/visuals-"));
        assert_eq!(p.description, None);
    }

    #[test]
    fn popular_tracks_from_plain_html() {
        let e = entries(&fixture("sc_popular.html"));
        assert_eq!(e.len(), 30);
        let t = e[0].track().unwrap();
        assert_eq!(t.title, "Hit");
        assert_eq!(
            t.url,
            "https://soundcloud.com/kennymason/hit-prod-julien-earle"
        );
        assert_eq!(t.artist.as_deref(), Some("KENNY MASON"));
        assert_eq!(t.artist_page.unwrap().id, "kennymason");
        assert_eq!(t.duration, Some(157.0));
        assert_eq!(e[0].year, Some(2019));
    }

    #[test]
    fn a_small_account_has_no_popular_list() {
        let html = fixture("sc_small_popular.html");
        assert!(entries(&html).is_empty());
        assert_eq!(profile(&html).unwrap().id, "osquinn");
    }

    #[test]
    fn albums_and_recommended() {
        let a = entries(&fixture("sc_albums.html"));
        assert!(a.len() >= 4);
        assert_eq!(a[0].title, "BULLDAWG: GRAVEYARD SHIFT");
        assert_eq!(
            a[0].release_id().as_deref(),
            Some("kennymason/sets/bulldawg-graveyard-shift")
        );
        assert_eq!(a[0].year, Some(2026));
        let r = entries(&fixture("sc_recommended.html"));
        assert_eq!(r.len(), 10);
        assert_eq!(r[1].title, "Lost & Found", "entities decoded");
        assert_eq!(r[1].by_name.as_deref(), Some("Cordae"));
        assert_eq!(r[1].by_path.as_deref(), Some("/cordae"));
    }

    #[test]
    fn album_startup_data() {
        let s = set_info(&fixture("sc_set.html")).unwrap();
        assert_eq!(s.title, "BULLDAWG: GRAVEYARD SHIFT");
        assert_eq!(s.kind, Some(ReleaseKind::Album));
        assert_eq!(s.year, Some(2026));
        assert_eq!(s.track_ids.len(), 19);
        assert_eq!(s.known.len(), 5);
        assert_eq!(s.known[0].1.title, "BULLKILLER");
        assert_eq!(s.known[0].1.artist.as_deref(), Some("Kenny Mason"));
        assert!(s.cover_url.unwrap().ends_with("-t500x500.jpg"));
        assert_eq!(s.artist_page.unwrap().id, "kennymason");
    }

    #[test]
    fn flat_listing() {
        let v: Value = serde_json::from_str(&fixture("sc_tracks_flat.json")).unwrap();
        let t = flat_tracks(&v);
        assert_eq!(t.len(), 20);
        assert_eq!(t[0].1.title, "YOU ALREADY KNOW");
        assert_eq!(t[0].0, "2424898302");
        // An album's flat listing has no titles, and API links past the first
        // few tracks, which aren't song links and are skipped.
        let v: Value = serde_json::from_str(&fixture("sc_set_flat.json")).unwrap();
        let s = flat_tracks(&v);
        assert_eq!(s.len(), 5);
        assert_eq!(s[0].1.title, "");
    }

    #[test]
    fn album_listing() {
        let v: Value = serde_json::from_str(&fixture("sc_albums_flat.json")).unwrap();
        let a = flat_sets(&v);
        assert_eq!(a.len(), 17);
        assert_eq!(
            a[0],
            (
                "kennymason/sets/bulldawg-graveyard-shift".to_string(),
                "BULLDAWG: GRAVEYARD SHIFT".to_string()
            )
        );
    }

    #[test]
    fn small_helpers() {
        assert_eq!(iso_duration("PT00H03M06S"), Some(186.0));
        assert_eq!(iso_duration("PT01H00M10S"), Some(3610.0));
        assert_eq!(iso_duration("3:06"), None);
        assert_eq!(
            decode("A &amp; B &#x27;x&#39; &lt;3 &bogus;"),
            "A & B 'x' <3 &bogus;"
        );
        assert_eq!(short_count(950), "950");
        assert_eq!(short_count(1000), "1K");
        assert_eq!(short_count(29_908), "29.9K");
        assert_eq!(short_count(172_000), "172K");
        assert_eq!(short_count(2_500_000), "2.5M");
    }

    #[test]
    fn search_page_lists_sets_once() {
        let html = r#"<html><noscript>JavaScript is disabled</noscript><noscript><ul>
            <li><h2><a href="/kennymason/sets/bulldawg">BULLDAWG</a></h2></li>
            <li><h2><a href="/kennymason">Kenny Mason</a></h2></li>
            <li><h2><a href="/kennymason/hit">Hit</a></h2></li>
            <li><h2><a href="/kennymason/sets/bulldawg">BULLDAWG</a></h2></li>
            <li><h2><a href="/otuka/sets/twilight-ep">Twilight &amp; More</a></h2></li>
            <li><a href="/search/sets?q=x&amp;page=2">More</a></li>
        </ul></noscript><a href="/x/sets/outside">Not a result</a></html>"#;
        assert_eq!(
            search_sets(html),
            vec![
                (
                    "kennymason/sets/bulldawg".to_string(),
                    "BULLDAWG".to_string()
                ),
                (
                    "otuka/sets/twilight-ep".to_string(),
                    "Twilight & More".to_string()
                ),
            ]
        );
        assert!(search_sets("<html></html>").is_empty());
    }
}

#[cfg(test)]
mod track_tests {
    use super::*;

    #[test]
    fn a_song_page_gives_its_details() {
        let html = r#"<script>window.__sc_hydration = [{"hydratable":"sound","data":{
          "title":"  Ghost ","release_date":"2024-05-16T00:00:00Z","created_at":"2023-01-01T00:00:00Z",
          "artwork_url":"https://i1.sndcdn.com/artworks-x-large.jpg","full_duration":187500,
          "playback_count":12345,"likes_count":340,"description":" prod. by m8i\nhttps://soundcloud.com/m8i ",
          "publisher_metadata":{"artist":"Kenny Mason"},
          "user":{"username":"kenny","permalink":"KennyMason"}}}];</script>"#;
        let t = track_info(html).unwrap();
        assert_eq!(t.title, "Ghost");
        assert_eq!(t.artist.as_deref(), Some("Kenny Mason"));
        assert_eq!(t.artist_page.unwrap().id, "kennymason");
        assert_eq!(t.year, Some(2024));
        assert_eq!(t.duration, Some(187.5));
        assert_eq!((t.plays, t.likes), (Some(12345), Some(340)));
        assert_eq!(
            t.description.as_deref(),
            Some("prod. by m8i\nhttps://soundcloud.com/m8i")
        );
        assert!(t.cover_url.unwrap().contains("t500x500"));
    }

    #[test]
    fn a_page_with_no_song_gives_nothing() {
        assert!(track_info("<html></html>").is_none());
    }
}
