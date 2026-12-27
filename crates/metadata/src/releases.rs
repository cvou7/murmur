//! Searching for a whole release by its name, for Look up on an album: the
//! user picks the release, then its tracks pair with the album's songs
//! (the album step). Each candidate is a release: `title` and `album` are
//! its name.

use murmur_core::names::{self, tidy};
use murmur_core::tracks::tidy_date;
use serde_json::{json, Value};

use crate::candidate::{Candidate, Current};
use crate::catalogs;
use crate::sources::{self, cover_art, is_mbid, mb_artists, mb_kind};
use crate::Metadata;

/// Releases read per source.
const MAX: usize = 8;
/// YouTube Music's "Albums" filter.
const YTM_ALBUMS: &str = "EgWKAQIYAWoKEAoQAxAEEAkQBQ==";

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k)
        .and_then(Value::as_str)
        .map(tidy)
        .filter(|x| !x.is_empty())
}

fn release(source: &str, label: &str, id: String, name: String) -> Candidate {
    Candidate {
        id,
        source: source.into(),
        source_label: label.into(),
        album: Some(name.clone()),
        title: name,
        release_cover: true,
        ..Default::default()
    }
}

/// MusicBrainz release search answer.
pub fn parse_musicbrainz(v: &Value) -> Vec<Candidate> {
    v.get("releases")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let id = s(r, "id").filter(|i| is_mbid(i))?;
            let mut c = release(
                "musicbrainz",
                "MusicBrainz",
                format!("mbrel:{id}"),
                s(r, "title")?,
            );
            let (kind, note) = mb_kind(r.get("release-group"));
            c.kind = kind;
            c.kind_note = note;
            c.artists = mb_artists(r.get("artist-credit"));
            c.released = s(r, "date").and_then(|d| tidy_date(&d));
            c.country = s(r, "country");
            c.status = s(r, "status");
            c.cover_url = Some(cover_art(&id));
            c.link = Some(format!("https://musicbrainz.org/release/{id}"));
            c.release_site = Some("musicbrainz".into());
            c.release_id = Some(id);
            Some(c)
        })
        .take(MAX)
        .collect()
}

/// iTunes album search answer ("Name - Single" names the type).
pub fn parse_itunes(v: &Value) -> Vec<Candidate> {
    v.get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|r| s(r, "wrapperType").as_deref() == Some("collection"))
        .filter_map(|r| {
            let id = r.get("collectionId").and_then(Value::as_i64)?;
            let (name, kind) = catalogs::itunes_album(&s(r, "collectionName")?);
            let mut c = release("itunes", "Apple Music", format!("itunesrel:{id}"), name);
            c.kind = kind;
            c.artists = s(r, "artistName").into_iter().collect();
            c.released = s(r, "releaseDate").and_then(|d| tidy_date(d.get(..10).unwrap_or(&d)));
            c.cover_url = s(r, "artworkUrl100")
                .filter(|u| u.starts_with("https://"))
                .map(|u| u.replace("100x100bb", "600x600bb"));
            c.link = s(r, "collectionViewUrl").filter(|u| u.starts_with("https://"));
            c.country = s(r, "country");
            c.release_site = Some("itunes".into());
            c.release_id = Some(id.to_string());
            Some(c)
        })
        .take(MAX)
        .collect()
}

/// Deezer album search answer (dates come from each album's page).
pub fn parse_deezer(v: &Value) -> Vec<Candidate> {
    v.get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let id = r.get("id").and_then(Value::as_i64)?;
            let mut c = release(
                "deezer",
                "Deezer",
                format!("deezerrel:{id}"),
                s(r, "title")?,
            );
            c.artists = r
                .get("artist")
                .and_then(|a| s(a, "name"))
                .into_iter()
                .collect();
            c.kind = match s(r, "record_type").as_deref() {
                Some("album") => Some("album".into()),
                Some("ep") => Some("ep".into()),
                Some("single") => Some("single".into()),
                _ => None,
            };
            c.cover_url = s(r, "cover_xl")
                .or_else(|| s(r, "cover_big"))
                .filter(|u| u.starts_with("https://"));
            c.link = s(r, "link").filter(|u| u.starts_with("https://"));
            c.release_site = Some("deezer".into());
            c.release_id = Some(id.to_string());
            Some(c)
        })
        .take(MAX)
        .collect()
}

fn at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| match k.parse::<usize>() {
        Ok(i) => v.get(i),
        Err(_) => v.get(*k),
    })
}

fn rows<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(m) => {
            if let Some(r) = m.get("musicResponsiveListItemRenderer") {
                out.push(r);
                return;
            }
            m.values().for_each(|x| rows(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| rows(x, out)),
        _ => {}
    }
}

/// The YouTube Music album search body.
pub fn ytmusic_body(album: &str, artist: Option<&str>) -> Value {
    let mut b = crate::ytmusic::body(album, artist);
    b["params"] = json!(YTM_ALBUMS);
    b
}

/// YouTube Music album rows: name, then "Album • Artist • 2024".
pub fn parse_ytmusic(v: &Value) -> Vec<Candidate> {
    let mut all = Vec::new();
    rows(v, &mut all);
    all.into_iter()
        .filter_map(|row| {
            let id = at(row, &["navigationEndpoint", "browseEndpoint", "browseId"])
                .and_then(Value::as_str)
                .filter(|i| {
                    i.starts_with("MPREb_") && sources::release_page("youtube", i).is_some()
                })?
                .to_string();
            let col = |n: usize| -> Vec<String> {
                at(
                    row,
                    &[
                        "flexColumns",
                        &n.to_string(),
                        "musicResponsiveListItemFlexColumnRenderer",
                        "text",
                        "runs",
                    ],
                )
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|r| r.get("text").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
            };
            let name = tidy(&col(0).concat());
            if name.is_empty() {
                return None;
            }
            let line = col(1).concat();
            let parts: Vec<String> = line
                .split('•')
                .map(tidy)
                .filter(|p| !p.is_empty())
                .collect();
            let mut c = release(
                "youtube_music",
                "YouTube Music",
                format!("ytmrel:{id}"),
                name,
            );
            for (i, p) in parts.iter().enumerate() {
                match p.as_str() {
                    "Album" => c.kind = Some("album".into()),
                    "EP" => c.kind = Some("ep".into()),
                    "Single" => c.kind = Some("single".into()),
                    _ if p.len() == 4 && p.chars().all(|ch| ch.is_ascii_digit()) => {
                        c.released = tidy_date(p)
                    }
                    _ if i > 0 && c.artists.is_empty() => {
                        c.artists = p
                            .split([',', '&'])
                            .map(tidy)
                            .filter(|a| !a.is_empty())
                            .collect();
                    }
                    _ => {}
                }
            }
            c.artists = names::dedupe(std::mem::take(&mut c.artists));
            c.cover_url = at(
                row,
                &[
                    "thumbnail",
                    "musicThumbnailRenderer",
                    "thumbnail",
                    "thumbnails",
                ],
            )
            .and_then(Value::as_array)
            .and_then(|a| a.last())
            .and_then(|t| t.get("url"))
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("https://"))
            .map(|u| match u.rfind("=w") {
                Some(i) => format!("{}=w544-h544-l90-rj", &u[..i]),
                None => u.to_string(),
            });
            c.link = Some(format!("https://music.youtube.com/browse/{id}"));
            c.release_site = Some("youtube".into());
            c.release_id = Some(id);
            Some(c)
        })
        .take(MAX)
        .collect()
}

/// Every source's releases named like `query.title` (the album name) by
/// `query.artist`. Each source says its own trouble.
pub async fn search(m: &Metadata, query: &Current, problems: &mut Vec<String>) -> Vec<Candidate> {
    let name = query.title.trim().to_string();
    if name.is_empty() {
        return Vec::new();
    }
    let artist = query
        .artist
        .as_deref()
        .and_then(|a| a.split(", ").next())
        .map(str::trim)
        .filter(|a| !a.is_empty());
    let mb_query = match artist {
        Some(a) => format!(
            "release:{} AND artist:{}",
            sources::phrase(&name),
            sources::phrase(a)
        ),
        None => format!("release:{}", sources::phrase(&name)),
    };
    let words = match artist {
        Some(a) => format!("{a} {name}"),
        None => name.clone(),
    }
    .replace('"', " ");
    let (mb, it, dz, ytm) = tokio::join!(
        m.sources.musicbrainz(
            "release".into(),
            vec![("query".into(), mb_query), ("limit".into(), "10".into())],
        ),
        m.sources.web_json(
            catalogs::ITUNES_SEARCH.into(),
            vec![
                ("term".into(), words.clone()),
                ("media".into(), "music".into()),
                ("entity".into(), "album".into()),
                ("limit".into(), "15".into()),
            ],
        ),
        m.sources.web_json(
            format!("{}search/album", catalogs::DEEZER),
            vec![("q".into(), words.clone()), ("limit".into(), "15".into())],
        ),
        m.sources.ytmusic(ytmusic_body(&name, artist)),
    );
    let mut out = Vec::new();
    match mb {
        Ok(Some(v)) => out.extend(parse_musicbrainz(&v)),
        Ok(None) => {}
        Err(e) => problems.push(format!("MusicBrainz didn't answer: {e:#}")),
    }
    match it {
        Ok(Some(v)) => out.extend(parse_itunes(&v)),
        Ok(None) => {}
        Err(e) => problems.push(format!("Apple Music didn't answer: {e:#}")),
    }
    match dz {
        Ok(Some(v)) => {
            let mut found = parse_deezer(&v);
            // Dates from the album pages of the few that are named the same.
            let key = names::title_key(&name);
            let same: Vec<usize> = found
                .iter()
                .enumerate()
                .filter(|(_, c)| names::title_key(&c.title) == key)
                .map(|(i, _)| i)
                .take(catalogs::DEEZER_ALBUMS)
                .collect();
            for i in same {
                let id = found[i].release_id.clone().unwrap_or_default();
                if !catalogs::is_number_id(&id) {
                    continue;
                }
                let page = m
                    .sources
                    .web_json(format!("{}album/{id}", catalogs::DEEZER), Vec::new())
                    .await;
                if let Ok(Some(p)) = page {
                    found[i].released = s(&p, "release_date").and_then(|d| tidy_date(&d));
                }
            }
            out.extend(found);
        }
        Ok(None) => {}
        Err(e) => problems.push(format!("Deezer didn't answer: {e:#}")),
    }
    match ytm {
        Ok(v) => out.extend(parse_ytmusic(&v)),
        Err(e) => problems.push(format!("YouTube Music didn't answer: {e:#}")),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_source_gives_releases() {
        let mb = parse_musicbrainz(&json!({"releases": [{
            "id": "11111111-2222-3333-4444-555555555555", "title": "pain", "date": "2025-03-01", "country": "XW", "status": "Official",
            "release-group": {"primary-type": "EP"}, "artist-credit": [{"name": "bleood"}]}]}));
        assert_eq!(mb[0].album.as_deref(), Some("pain"));
        assert_eq!(mb[0].kind.as_deref(), Some("ep"));
        assert_eq!(mb[0].release_site.as_deref(), Some("musicbrainz"));

        let it = parse_itunes(
            &json!({"results": [{"wrapperType": "collection", "collectionId": 5, "collectionName": "pain - EP",
            "artistName": "bleood", "releaseDate": "2025-03-01T08:00:00Z", "artworkUrl100": "https://a/100x100bb.jpg"}]}),
        );
        assert_eq!(it[0].title, "pain");
        assert_eq!(it[0].kind.as_deref(), Some("ep"));
        assert_eq!(it[0].cover_url.as_deref(), Some("https://a/600x600bb.jpg"));

        let dz = parse_deezer(
            &json!({"data": [{"id": 7, "title": "pain", "record_type": "ep", "artist": {"name": "bleood"}}]}),
        );
        assert_eq!(dz[0].release_id.as_deref(), Some("7"));

        let ytm = parse_ytmusic(&json!({"contents": [{"musicResponsiveListItemRenderer": {
        "navigationEndpoint": {"browseEndpoint": {"browseId": "MPREb_abc"}},
        "flexColumns": [
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "pain"}]}}},
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "EP"}, {"text": " • "}, {"text": "bleood"}, {"text": " • "}, {"text": "2025"}]}}}
        ]}}]}));
        assert_eq!(ytm[0].kind.as_deref(), Some("ep"));
        assert_eq!(ytm[0].artists, vec!["bleood"]);
        assert_eq!(ytm[0].released.as_deref(), Some("2025"));
        assert_eq!(ytm[0].release_id.as_deref(), Some("MPREb_abc"));
    }
}
