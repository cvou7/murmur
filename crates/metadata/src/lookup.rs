//! Looking a song up: its own source and MusicBrainz, as candidates with
//! fit marks and before → after rows. Nothing is written here.

use std::path::Path;

use murmur_core::names::LENGTH_TOLERANCE;
use murmur_core::source_url::{self, Site};
use murmur_core::tags;
use murmur_core::tracks;
use serde::Serialize;
use serde_json::Value;

use crate::candidate::{self, Candidate, Current, Fit, Row};
use crate::Metadata;
use crate::{catalogs, sources};

/// Candidates kept from each catalog for one song.
const MAX_MB: usize = 20;

#[derive(Debug, Clone, Serialize)]
pub struct Offered {
    pub candidate: Candidate,
    pub fit: Fit,
    pub rows: Vec<Row>,
}

pub fn offer(current: &Current, c: Candidate) -> Offered {
    Offered {
        fit: candidate::fit(current, &c),
        rows: candidate::rows(current, &c),
        candidate: c,
    }
}

fn site_label(site: Site) -> &'static str {
    match site {
        Site::Youtube => "YouTube",
        Site::YoutubeMusic => "YouTube Music",
        Site::Soundcloud => "SoundCloud",
    }
}

/// The release the song's own site put it on (PR #40's lookup), if any.
fn own_release(
    m: &Metadata,
    track_id: i64,
    source: &str,
) -> Option<(String, String, String, Option<String>)> {
    m.db.conn()
        .query_row(
            "SELECT site, release_id, title, kind FROM track_releases
              WHERE track_id = ?1 AND site = ?2 AND release_id IS NOT NULL",
            rusqlite::params![track_id, source],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .ok()
}

/// The song's own source, read again; else what it said when downloaded;
/// else the file's own tags. Problems are said, not hidden.
///
/// `fresh`: read the site again (else only what it said when downloaded).
pub async fn own(
    m: &Metadata,
    t: &tracks::Track,
    fresh: bool,
    problems: &mut Vec<String>,
) -> Option<Candidate> {
    let raw: Option<String> =
        m.db.conn()
            .query_row(
                "SELECT raw_metadata FROM tracks WHERE id = ?1",
                [t.id],
                |r| r.get(0),
            )
            .ok()
            .flatten();
    if let Some(link) = t.source_url.as_deref() {
        if let Ok(clean) = source_url::clean(link) {
            let label = site_label(clean.site);
            let mut found = if !fresh {
                None
            } else {
                match m.sources.page(clean.url.clone()).await {
                    Ok(v) => sources::parse_page(&v, label, &clean.url),
                    Err(e) => {
                        problems.push(format!("{label} didn't answer: {e:#}"));
                        None
                    }
                }
            };
            if found.is_none() {
                // What the site said when the song was downloaded.
                found = raw
                    .as_deref()
                    .and_then(|r| serde_json::from_str::<Value>(r).ok())
                    .and_then(|v| {
                        sources::parse_page(&v, &format!("{label} (when downloaded)"), &clean.url)
                    });
            }
            if let Some(c) = found.as_mut() {
                if let Some((site, id, title, kind)) = own_release(m, t.id, &t.source) {
                    c.kind = kind;
                    if c.album.is_none() {
                        c.album = Some(title);
                    }
                    c.release_site = Some(site);
                    c.release_id = Some(id);
                }
            }
            return found;
        }
    }
    let path = t.file_path.clone()?;
    let info = tokio::task::spawn_blocking(move || tags::read(Path::new(&path)).ok())
        .await
        .ok()
        .flatten()?;
    Some(Candidate {
        id: "own".into(),
        source: "own".into(),
        source_label: "Your file".into(),
        title: info.title?,
        artists: info.artists,
        album: info.album,
        released: info.released,
        duration: info.duration,
        ..Default::default()
    })
}

/// MusicBrainz recordings named like the song: by its first artist, then
/// (when that finds none) by title and length alone.
///
/// `title_alone`: the user typed the words, so a title-only search comes
/// last (a song with no artist and no length still finds something).
pub async fn musicbrainz(
    m: &Metadata,
    current: &Current,
    title_alone: bool,
    problems: &mut Vec<String>,
) -> Vec<Candidate> {
    let title = sources::search_title(&current.title);
    if title.is_empty() {
        return Vec::new();
    }
    let first = first_artist(current);
    let mut queries = Vec::new();
    if let Some(a) = first {
        queries.push(format!(
            "recording:{} AND artist:{}",
            sources::phrase(&title),
            sources::phrase(a)
        ));
    }
    if let Some(d) = current.duration.filter(|d| *d > 0.0) {
        let ms = (d * 1000.0) as i64;
        let tol = (LENGTH_TOLERANCE * 1000.0) as i64;
        queries.push(format!(
            "recording:{} AND dur:[{} TO {}]",
            sources::phrase(&title),
            ms - tol,
            ms + tol
        ));
    }
    if title_alone {
        queries.push(format!("recording:{}", sources::phrase(&title)));
    }
    for q in queries {
        let ask = m.sources.musicbrainz(
            "recording".into(),
            vec![("query".into(), q), ("limit".into(), "10".into())],
        );
        match ask.await {
            Ok(Some(v)) => {
                let found = sources::parse_recordings(&v);
                if !found.is_empty() {
                    return found.into_iter().take(MAX_MB).collect();
                }
            }
            Ok(None) => {}
            Err(e) => {
                problems.push(format!("MusicBrainz didn't answer: {e:#}"));
                return Vec::new();
            }
        }
    }
    Vec::new()
}

/// The first artist of the app's line, for searching.
fn first_artist(current: &Current) -> Option<&str> {
    current
        .artist
        .as_deref()
        .and_then(|a| a.split(", ").next())
        .map(str::trim)
        .filter(|a| !a.is_empty())
}

/// Apple's iTunes catalog: songs found by the title and first artist.
pub async fn itunes(m: &Metadata, current: &Current, problems: &mut Vec<String>) -> Vec<Candidate> {
    let title = sources::search_title(&current.title);
    if title.is_empty() {
        return Vec::new();
    }
    let q = catalogs::itunes_query(&title, first_artist(current));
    match m.sources.web_json(catalogs::ITUNES_SEARCH.into(), q).await {
        Ok(Some(v)) => catalogs::parse_itunes(&v),
        Ok(None) => Vec::new(),
        Err(e) => {
            problems.push(format!("Apple Music didn't answer: {e:#}"));
            Vec::new()
        }
    }
}

/// YouTube Music's catalog: songs found by the words, then the few with
/// the same title read again for their release date.
pub async fn ytmusic(
    m: &Metadata,
    current: &Current,
    problems: &mut Vec<String>,
) -> Vec<Candidate> {
    let title = sources::search_title(&current.title);
    if title.is_empty() {
        return Vec::new();
    }
    let mut found = match m
        .sources
        .ytmusic(crate::ytmusic::body(&title, first_artist(current)))
        .await
    {
        Ok(v) => crate::ytmusic::parse(&v),
        Err(e) => {
            problems.push(format!("YouTube Music didn't answer: {e:#}"));
            return Vec::new();
        }
    };
    let same: Vec<usize> = found
        .iter()
        .enumerate()
        .filter(|(_, c)| candidate::fit(current, c).title == candidate::Same::Same)
        .map(|(i, _)| i)
        .take(crate::ytmusic::MAX_PAGES)
        .collect();
    let pages = futures_util::future::join_all(same.iter().map(|&i| {
        let link = found[i].link.clone().unwrap_or_default();
        m.sources.page(link)
    }))
    .await;
    for (i, page) in same.into_iter().zip(pages) {
        let link = found[i].link.clone().unwrap_or_default();
        if let Some(p) = page
            .ok()
            .and_then(|v| sources::parse_page(&v, "YouTube Music", &link))
        {
            crate::ytmusic::fill_from_page(&mut found[i], &p);
        }
    }
    found
}

/// Deezer: songs found by the title and first artist, then each one's
/// album page for its date and type (a few albums at most).
pub async fn deezer(m: &Metadata, current: &Current, problems: &mut Vec<String>) -> Vec<Candidate> {
    let title = sources::search_title(&current.title);
    if title.is_empty() {
        return Vec::new();
    }
    let q = catalogs::deezer_query(&title, first_artist(current));
    let mut found = match m
        .sources
        .web_json(format!("{}search/track", catalogs::DEEZER), q)
        .await
    {
        Ok(Some(v)) => catalogs::parse_deezer(&v),
        Ok(None) => return Vec::new(),
        Err(e) => {
            problems.push(format!("Deezer didn't answer: {e:#}"));
            return Vec::new();
        }
    };
    // Only songs that could be this one are worth an album page.
    found.retain(|c| candidate::fit(current, c).title == candidate::Same::Same);
    let mut albums: Vec<String> = Vec::new();
    for c in &found {
        if let Some(id) = c.release_id.clone().filter(|i| catalogs::is_number_id(i)) {
            if !albums.contains(&id) && albums.len() < catalogs::DEEZER_ALBUMS {
                albums.push(id);
            }
        }
    }
    for id in albums {
        let page = m
            .sources
            .web_json(format!("{}album/{id}", catalogs::DEEZER), Vec::new())
            .await;
        if let Ok(Some(v)) = page {
            for c in found
                .iter_mut()
                .filter(|c| c.release_id.as_deref() == Some(id.as_str()))
            {
                catalogs::fill_deezer_album(c, &v);
            }
        }
    }
    found
}

/// Own source first (the reference), then the others: ones that fit first,
/// else as the source ranked them.
pub fn order(offered: &mut [Offered]) {
    offered.sort_by_key(|o| (o.candidate.source != "own", !o.fit.good));
}
