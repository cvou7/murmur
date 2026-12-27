//! Apple's iTunes catalog and Deezer, beside MusicBrainz
//! : their free public search, no account. Small releases that
//! MusicBrainz doesn't have usually are in both, put there by the artist's
//! distributor, with exact release dates and real covers.
//!
//! Every link is built here: search words go in as query values, release
//! IDs only when they're plain numbers.

use murmur_core::names::tidy;
use murmur_core::tracks::tidy_date;
use serde_json::Value;

use crate::candidate::Candidate;
use crate::sources::ReleaseTrack;

pub const ITUNES_SEARCH: &str = "https://itunes.apple.com/search";
pub const ITUNES_LOOKUP: &str = "https://itunes.apple.com/lookup";
pub const DEEZER: &str = "https://api.deezer.com/";

/// Deezer albums read per lookup (each is one more request).
pub const DEEZER_ALBUMS: usize = 5;

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k)
        .and_then(Value::as_str)
        .map(tidy)
        .filter(|x| !x.is_empty())
}

fn num(v: &Value, k: &str) -> Option<i64> {
    v.get(k)
        .and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok()))
}

/// A release ID that may go into a link: digits only.
pub fn is_number_id(id: &str) -> bool {
    !id.is_empty() && id.len() < 20 && id.chars().all(|c| c.is_ascii_digit())
}

fn https(u: Option<String>) -> Option<String> {
    u.filter(|u| u.starts_with("https://"))
}

/// Apple names singles and EPs "Title - Single" / "Title - EP". Anything
/// else isn't said, so no type is given.
pub fn itunes_album(name: &str) -> (String, Option<String>) {
    for (suffix, kind) in [(" - Single", "single"), (" - EP", "ep")] {
        if let Some(t) = name.strip_suffix(suffix) {
            return (t.trim().to_string(), Some(kind.to_string()));
        }
    }
    (name.trim().to_string(), None)
}

/// A bigger version of Apple's artwork link ("…/100x100bb.jpg").
fn itunes_art(v: &Value) -> Option<String> {
    let u = https(s(v, "artworkUrl100"))?;
    Some(u.replace("100x100bb", "600x600bb"))
}

/// The search query for a song: words, not a phrase (Apple has no phrases).
pub fn itunes_query(title: &str, artist: Option<&str>) -> Vec<(String, String)> {
    let term = match artist {
        Some(a) => format!("{a} {title}"),
        None => title.to_string(),
    };
    vec![
        ("term".into(), term),
        ("media".into(), "music".into()),
        ("entity".into(), "song".into()),
        ("limit".into(), "15".into()),
    ]
}

fn itunes_song(r: &Value) -> Option<Candidate> {
    if s(r, "wrapperType").as_deref() != Some("track") || s(r, "kind").as_deref() != Some("song") {
        return None;
    }
    let id = num(r, "trackId")?;
    let (album, kind) = match s(r, "collectionName") {
        Some(n) => {
            let (a, k) = itunes_album(&n);
            (Some(a), k)
        }
        None => (None, None),
    };
    Some(Candidate {
        id: format!("itunes:{id}"),
        source: "itunes".into(),
        source_label: "Apple Music".into(),
        title: s(r, "trackName")?,
        artists: s(r, "artistName").into_iter().collect(),
        album,
        kind,
        released: s(r, "releaseDate").and_then(|d| tidy_date(d.get(..10).unwrap_or(&d))),
        duration: num(r, "trackTimeMillis").map(|ms| ms as f64 / 1000.0),
        cover_url: itunes_art(r),
        release_cover: true,
        link: https(s(r, "trackViewUrl")),
        release_id: num(r, "collectionId").map(|i| i.to_string()),
        release_site: num(r, "collectionId").map(|_| "itunes".to_string()),
        track_number: num(r, "trackNumber").map(|n| n.to_string()),
        country: s(r, "country"),
        ..Default::default()
    })
}

/// Songs from an iTunes search.
pub fn parse_itunes(v: &Value) -> Vec<Candidate> {
    v.get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(itunes_song)
        .collect()
}

/// An iTunes album lookup (`entity=song`): its title and its songs in order.
pub fn parse_itunes_album(v: &Value) -> (Option<String>, Vec<ReleaseTrack>) {
    let rows: Vec<&Value> = v
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    let title = rows
        .iter()
        .find(|r| s(r, "wrapperType").as_deref() == Some("collection"))
        .and_then(|r| s(r, "collectionName"))
        .map(|n| itunes_album(&n).0);
    let mut songs: Vec<(i64, i64, ReleaseTrack)> = rows
        .iter()
        .filter_map(|r| Some((num(r, "discNumber").unwrap_or(1), itunes_song(r)?)))
        .map(|(disc, c)| {
            let n = c
                .track_number
                .as_deref()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            (
                disc,
                n,
                ReleaseTrack {
                    number: c.track_number.clone(),
                    title: c.title,
                    artists: c.artists,
                    duration: c.duration,
                    recording_id: None,
                },
            )
        })
        .collect();
    songs.sort_by_key(|(d, n, _)| (*d, *n));
    (title, songs.into_iter().map(|(_, _, t)| t).collect())
}

/// Deezer's search query: plain words. Its strict `track:"…" artist:"…"`
/// form missed small artists that a plain search finds.
pub fn deezer_query(title: &str, artist: Option<&str>) -> Vec<(String, String)> {
    let q = match artist {
        Some(a) => format!("{a} {title}"),
        None => title.to_string(),
    };
    // Quotes would make it the strict form again.
    vec![
        ("q".into(), q.replace('"', " ")),
        ("limit".into(), "15".into()),
    ]
}

/// Songs from a Deezer search. Release dates and types come from each
/// album's own page (see [`fill_deezer_album`]).
pub fn parse_deezer(v: &Value) -> Vec<Candidate> {
    v.get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let id = num(r, "id")?;
            let album = r.get("album");
            let album_id = album.and_then(|a| num(a, "id"));
            Some(Candidate {
                id: format!("deezer:{id}"),
                source: "deezer".into(),
                source_label: "Deezer".into(),
                title: s(r, "title")?,
                artists: r
                    .get("artist")
                    .and_then(|a| s(a, "name"))
                    .into_iter()
                    .collect(),
                album: album.and_then(|a| s(a, "title")),
                duration: num(r, "duration").map(|d| d as f64),
                cover_url: album
                    .and_then(|a| https(s(a, "cover_xl")).or_else(|| https(s(a, "cover_big")))),
                release_cover: true,
                link: https(s(r, "link")),
                release_id: album_id.map(|i| i.to_string()),
                release_site: album_id.map(|_| "deezer".to_string()),
                ..Default::default()
            })
        })
        .collect()
}

/// Deezer's own words for a release's type.
fn deezer_kind(v: &Value) -> Option<String> {
    match s(v, "record_type").as_deref() {
        Some("album") => Some("album".into()),
        Some("ep") => Some("ep".into()),
        Some("single") => Some("single".into()),
        _ => None,
    }
}

/// Adds an album page's date, type and the song's place on it.
pub fn fill_deezer_album(c: &mut Candidate, album: &Value) {
    c.released = s(album, "release_date").and_then(|d| tidy_date(&d));
    c.kind = deezer_kind(album);
    if s(album, "record_type").as_deref() == Some("compile") {
        c.kind_note = Some("Compilation".into());
    }
    let own =
        c.id.strip_prefix("deezer:")
            .and_then(|i| i.parse::<i64>().ok());
    if let Some(i) = album
        .get("tracks")
        .and_then(|t| t.get("data"))
        .and_then(Value::as_array)
        .and_then(|d| d.iter().position(|t| num(t, "id") == own))
    {
        c.track_number = Some((i + 1).to_string());
    }
}

/// A Deezer album page: its title and its songs in order.
pub fn parse_deezer_album(v: &Value) -> (Option<String>, Vec<ReleaseTrack>) {
    let tracks = v
        .get("tracks")
        .and_then(|t| t.get("data"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, t)| {
            Some(ReleaseTrack {
                number: Some((i + 1).to_string()),
                title: s(t, "title")?,
                artists: t
                    .get("artist")
                    .and_then(|a| s(a, "name"))
                    .into_iter()
                    .collect(),
                duration: num(t, "duration").map(|d| d as f64),
                recording_id: None,
            })
        })
        .collect();
    (s(v, "title"), tracks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let p = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    #[test]
    fn itunes_songs_with_singles_and_eps_named() {
        let c = parse_itunes(&fixture("itunes_search.json"));
        assert_eq!(c.len(), 2, "only songs");
        assert_eq!(c[0].id, "itunes:1730000001");
        assert_eq!(c[0].album.as_deref(), Some("i am impossible"));
        assert_eq!(c[0].kind.as_deref(), Some("single"));
        assert_eq!(c[0].released.as_deref(), Some("2024-03-01"));
        assert_eq!(
            c[0].cover_url.as_deref(),
            Some("https://is1-ssl.mzstatic.com/image/thumb/x/600x600bb.jpg")
        );
        assert_eq!(c[0].release_site.as_deref(), Some("itunes"));
        assert!((c[0].duration.unwrap() - 142.0).abs() < 0.01);
        assert_eq!(c[1].kind, None, "an album isn't named as one: no type");
        assert_eq!(
            itunes_album("syxx illusions - EP"),
            ("syxx illusions".into(), Some("ep".into()))
        );
    }

    #[test]
    fn itunes_album_tracks_in_order() {
        let (title, t) = parse_itunes_album(&fixture("itunes_album.json"));
        assert_eq!(title.as_deref(), Some("syxx illusions"));
        assert_eq!(
            t.iter().map(|x| x.title.as_str()).collect::<Vec<_>>(),
            vec!["syxx illusions", "warning 1313"]
        );
    }

    #[test]
    fn deezer_songs_then_their_album_pages() {
        let mut c = parse_deezer(&fixture("deezer_search.json"));
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].id, "deezer:2500000001");
        assert_eq!(c[0].artists, vec!["Lucy Bedroque"]);
        assert_eq!(c[0].release_id.as_deref(), Some("550000001"));
        assert_eq!(c[0].released, None, "dates come from the album page");
        let album = fixture("deezer_album.json");
        fill_deezer_album(&mut c[0], &album);
        assert_eq!(c[0].released.as_deref(), Some("2024-08-02"));
        assert_eq!(c[0].kind.as_deref(), Some("ep"));
        assert_eq!(c[0].track_number.as_deref(), Some("2"));
        let (title, t) = parse_deezer_album(&album);
        assert_eq!(title.as_deref(), Some("syxx illusions"));
        assert_eq!(t[1].number.as_deref(), Some("2"));
    }

    #[test]
    fn queries_and_ids() {
        assert!(is_number_id("550000001"));
        assert!(!is_number_id("55/../1"));
        assert!(!is_number_id(""));
        let q = deezer_query("say \"hi\"", Some("A"));
        assert_eq!(q[0].1, "A say  hi ");
        assert_eq!(itunes_query("t", Some("a"))[0].1, "a t");
    }
}
