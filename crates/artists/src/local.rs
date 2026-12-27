//! A library artist's page: their songs, and their albums from the album tags.

use murmur_core::tracks::{self, Track};
use rusqlite::Connection;
use serde::Serialize;

use crate::index::{key, Index, Part};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Album {
    pub title: String,
    /// Its songs, in the order they were added.
    pub tracks: Vec<i64>,
    /// `album`, `ep` or `single`, as the songs' sites say (those that say
    /// agree). Empty when no site says, or they don't agree.
    pub kind: Option<String>,
    /// A song on no album at its source (a SoundCloud upload, a YouTube
    /// video) shown on its own, the way Spotify shows a single
    /// . Only how it's shown: the song's album stays empty.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub loose: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LocalArtist {
    /// The first name's library spelling.
    pub name: String,
    /// Every song credited to one of the names (features too), A–Z by title.
    pub tracks: Vec<Track>,
    /// Their releases (albums, EPs and singles): more than half the release's
    /// songs in the library are theirs, and being a guest on a song doesn't
    /// make it theirs. Whether one is a single comes from its site (`kind`),
    /// never from its name.
    pub albums: Vec<Album>,
    /// Other artists' releases they're on (a feature or two).
    pub appears_on: Vec<Album>,
}

pub fn artist(conn: &Connection, idx: &Index, names: &[String]) -> rusqlite::Result<LocalArtist> {
    let mut ids: Vec<i64> = Vec::new();
    for n in names {
        if let Some(a) = idx.get(n) {
            for id in &a.tracks {
                if !ids.contains(id) {
                    ids.push(*id);
                }
            }
        }
    }
    let mut list: Vec<Track> = Vec::new();
    for id in ids {
        if let Some(t) = tracks::get(conn, id)? {
            list.push(t);
        }
    }
    let mut albums: Vec<(String, Album, std::collections::HashMap<String, usize>)> = Vec::new();
    for t in &list {
        let Some(album) = t.album.as_deref().map(str::trim).filter(|a| !a.is_empty()) else {
            continue;
        };
        let k = key(album);
        if k.is_empty() {
            continue;
        }
        match albums.iter_mut().find(|a| a.0 == k) {
            Some(a) => {
                a.1.tracks.push(t.id);
                *a.2.entry(album.to_string()).or_default() += 1;
            }
            None => albums.push((
                k,
                Album {
                    title: album.to_string(),
                    tracks: vec![t.id],
                    kind: None,
                    loose: false,
                },
                [(album.to_string(), 1)].into(),
            )),
        }
    }
    let mut albums: Vec<Album> = albums
        .into_iter()
        .map(|(_, mut a, spellings)| {
            let mut s: Vec<_> = spellings.into_iter().collect();
            s.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
            a.title = s[0].0.clone();
            let kinds: std::collections::HashSet<&str> = list
                .iter()
                .filter(|t| a.tracks.contains(&t.id))
                .filter_map(|t| t.release_kind.as_deref())
                .collect();
            if kinds.len() == 1 {
                a.kind = kinds.into_iter().next().map(str::to_string);
            }
            a
        })
        .collect();
    albums.sort_by_key(|a| a.title.to_lowercase());
    // Whose album it is: every library song with the same album tag by the
    // same group of artists (so another artist's "Greatest Hits" stays out).
    let mine: std::collections::HashSet<String> = names.iter().map(|n| key(n)).collect();
    let mut stmt =
        conn.prepare("SELECT id, album FROM tracks WHERE album IS NOT NULL AND hidden = 0")?;
    let all: Vec<(i64, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let (mut own, mut appears) = (Vec::new(), Vec::new());
    for al in albums {
        let k = key(&al.title);
        let with: std::collections::HashSet<String> = al
            .tracks
            .iter()
            .flat_map(|id| idx.by_track.get(id).into_iter().flatten())
            .map(|n| key(n))
            .collect();
        let songs: Vec<i64> = all
            .iter()
            .filter(|(id, a)| {
                key(a) == k
                    && idx
                        .by_track
                        .get(id)
                        .is_some_and(|ns| ns.iter().any(|n| with.contains(&key(n))))
            })
            .map(|(id, _)| *id)
            .collect();
        let count = |parts: &[Part]| {
            songs
                .iter()
                .filter(|id| idx.part(**id, &mine).is_some_and(|p| parts.contains(&p)))
                .count()
        };
        // Being listed after another artist can mean a joint release or a
        // guest. On most of several songs it's a joint one; on a single song
        // nothing tells, so it's the first artist's.
        let theirs = if songs.len() > 1 {
            count(&[Part::Lead, Part::Listed])
        } else {
            count(&[Part::Lead])
        };
        if theirs * 2 > songs.len() {
            own.push(al);
        } else {
            appears.push(al);
        }
    }
    // Songs on no album at their site stand on their own as singles: by
    // the artists who lead them, for anyone else it's "appears on".
    for t in &list {
        let has_album = t.album.as_deref().is_some_and(|a| !a.trim().is_empty());
        let on_site = matches!(t.source.as_str(), "youtube" | "soundcloud");
        if has_album || !on_site {
            continue;
        }
        let single = Album {
            title: t.title.clone(),
            tracks: vec![t.id],
            kind: Some("single".into()),
            loose: true,
        };
        if idx.part(t.id, &mine) == Some(Part::Lead) {
            own.push(single);
        } else {
            appears.push(single);
        }
    }
    own.sort_by_key(|a| a.title.to_lowercase());
    appears.sort_by_key(|a| a.title.to_lowercase());
    list.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    let name = names
        .first()
        .map(|n| idx.get(n).map(|a| a.name.clone()).unwrap_or(n.clone()))
        .unwrap_or_default();
    Ok(LocalArtist {
        name,
        tracks: list,
        albums: own,
        appears_on: appears,
    })
}
