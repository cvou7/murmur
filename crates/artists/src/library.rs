//! The library panel's Albums and Artists lists, built from the
//! library's own songs.
//!
//! An album is the songs that share an album name and belong together: by the
//! files' album artist tag, else by a shared credited artist or the same
//! release on their site. So a various-artists album is one album, not one per
//! artist. Loose songs from the sites are singles of their own, as on artist
//! pages. An album is listed as soon as one of its songs is in the library.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use murmur_core::artist_order::Place;
use murmur_core::tracks::{self, Track};
use murmur_core::{tags, Database, Migration};
use rusqlite::{params, Connection};
use serde::Serialize;

use crate::index::{key, Index, Part};

/// Migrations of their own, apart from the artist lookups'.
pub const MIGRATIONS_NAME: &str = "artists_albums";

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "album artist and track number from each file's tags",
    sql: "
    CREATE TABLE album_tags (
        track_id     INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
        path         TEXT NOT NULL,
        modified_ns  INTEGER NOT NULL,
        album_artist TEXT,
        disc         INTEGER,
        track        INTEGER
    );
    ",
}];

/// What an album page shows when no one artist owns the album.
const VARIOUS: &str = "Various Artists";

static READING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Default)]
pub struct Song {
    pub id: i64,
    pub title: String,
    pub album: Option<String>,
    /// The credited artists, the main one first.
    pub names: Vec<String>,
    pub album_artist: Option<String>,
    pub disc: Option<u32>,
    pub track: Option<u32>,
    pub source: String,
    pub added_at: String,
    pub duration: Option<f64>,
    /// `site` + release ID, when the song's site says which release it's on.
    pub release: Option<String>,
    pub kind: Option<String>,
    pub released: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AlbumEntry {
    pub title: String,
    /// Whose page shows it; "Various Artists" or the album artist for a
    /// compilation.
    pub artist: String,
    /// No single artist's album: it has a page of its own.
    pub compilation: bool,
    /// A song on no album at its source, shown as a single.
    pub loose: bool,
    /// `album`, `ep` or `single` when the songs' sites say and agree.
    pub kind: Option<String>,
    /// In disc and track order where the files say, else as added.
    pub tracks: Vec<i64>,
    pub added_at: String,
    pub released: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ArtistEntry {
    pub name: String,
    pub tracks: Vec<i64>,
    /// Theirs on at least one song (as the artist page has it), not only a guest.
    pub main: bool,
    /// The song whose picture stands for the artist.
    pub cover: i64,
    pub added_at: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LibraryLists {
    pub albums: Vec<AlbumEntry>,
    pub artists: Vec<ArtistEntry>,
    /// Each listed song's length, for the user's score of an album.
    pub durations: BTreeMap<i64, f64>,
    /// File tags are still being read; asking again later may regroup albums.
    pub reading: bool,
}

/// A group of songs being put together as one album.
#[derive(Default)]
struct Group<'a> {
    album_artist: Option<String>,
    names: HashSet<String>,
    releases: HashSet<&'a str>,
    songs: Vec<&'a Song>,
}

impl<'a> Group<'a> {
    fn add(&mut self, s: &'a Song) {
        self.names.extend(s.names.iter().map(|n| key(n)));
        if let Some(r) = s.release.as_deref() {
            self.releases.insert(r);
        }
        self.songs.push(s);
    }

    fn joins(&self, s: &Song) -> bool {
        s.release
            .as_deref()
            .is_some_and(|r| self.releases.contains(r))
            || s.names.iter().any(|n| self.names.contains(&key(n)))
            || self
                .album_artist
                .as_ref()
                .is_some_and(|a| s.names.iter().any(|n| key(n) == *a))
    }

    fn merge(&mut self, other: Group<'a>) {
        self.names.extend(other.names);
        self.releases.extend(other.releases);
        self.songs.extend(other.songs);
    }
}

/// Splits the songs that share an album name into the albums they are.
fn split<'a>(songs: &[&'a Song]) -> Vec<Group<'a>> {
    let mut groups: Vec<Group<'a>> = Vec::new();
    // The files that name an album artist settle which albums there are.
    let mut untagged = Vec::new();
    for s in songs {
        let tag = s.album_artist.as_deref().map(key).filter(|k| !k.is_empty());
        let Some(tag) = tag else {
            untagged.push(*s);
            continue;
        };
        let at = groups
            .iter()
            .position(|g| g.album_artist.as_deref() == Some(tag.as_str()));
        let at = at.unwrap_or_else(|| {
            groups.push(Group {
                album_artist: Some(tag),
                ..Group::default()
            });
            groups.len() - 1
        });
        groups[at].add(s);
    }
    let tagged = groups.len();
    for s in untagged {
        // A song can bring two groups without a tag together (A, then B,
        // then "A & B"). Tagged albums are never merged with each other.
        if let Some(g) = groups[..tagged].iter_mut().find(|g| g.joins(s)) {
            g.add(s);
            continue;
        }
        let mut hits: Vec<usize> = (tagged..groups.len())
            .filter(|i| groups[*i].joins(s))
            .collect();
        if hits.is_empty() {
            groups.push(Group::default());
            hits.push(groups.len() - 1);
        }
        for other in hits.split_off(1).into_iter().rev() {
            let g = groups.remove(other);
            groups[hits[0]].merge(g);
        }
        groups[hits[0]].add(s);
    }
    groups
}

/// The most common spelling; ties go to the one seen first.
fn common<'a>(all: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut seen: Vec<(&str, usize)> = Vec::new();
    for a in all {
        match seen.iter_mut().find(|s| s.0 == a) {
            Some(s) => s.1 += 1,
            None => seen.push((a, 1)),
        }
    }
    let most = seen.iter().map(|s| s.1).max()?;
    seen.iter().find(|s| s.1 == most).map(|s| s.0.to_string())
}

fn agreed_kind(songs: &[&Song]) -> Option<String> {
    let kinds: HashSet<&str> = songs.iter().filter_map(|s| s.kind.as_deref()).collect();
    (kinds.len() == 1).then(|| kinds.into_iter().next().unwrap_or_default().to_string())
}

fn entry(title: String, group: &Group<'_>) -> AlbumEntry {
    let mut songs = group.songs.clone();
    // Songs with no number follow the numbered ones, as added.
    songs.sort_by_key(|s| {
        (
            s.track.is_none(),
            s.disc.unwrap_or(1),
            s.track.unwrap_or(0),
            s.id,
        )
    });
    let credited = |name: &str| {
        let k = key(name);
        songs
            .iter()
            .filter(|s| s.names.iter().any(|n| key(n) == k))
            .count()
    };
    let tagged = common(songs.iter().filter_map(|s| s.album_artist.as_deref()));
    let (artist, compilation) = match tagged {
        Some(a) if ["variousartists", "various", "va"].contains(&key(&a).as_str()) => {
            (VARIOUS.to_string(), true)
        }
        Some(a) => {
            let theirs = credited(&a) * 2 > songs.len();
            (a, !theirs)
        }
        None => {
            // The artist on the most songs; the first song's main artist
            // when several are level.
            let mut best: Option<(&str, usize)> = None;
            for n in songs.iter().flat_map(|s| s.names.iter()) {
                let c = credited(n);
                if best.is_none_or(|b| c > b.1) {
                    best = Some((n, c));
                }
            }
            match best {
                Some((n, c)) if c * 2 > songs.len() => (n.to_string(), false),
                _ => (VARIOUS.to_string(), true),
            }
        }
    };
    AlbumEntry {
        title,
        artist,
        compilation,
        loose: false,
        kind: agreed_kind(&songs),
        added_at: songs
            .iter()
            .map(|s| s.added_at.clone())
            .max()
            .unwrap_or_default(),
        released: songs.iter().filter_map(|s| s.released.clone()).min(),
        tracks: songs.iter().map(|s| s.id).collect(),
    }
}

pub fn albums(songs: &[Song]) -> Vec<AlbumEntry> {
    let mut named: BTreeMap<String, Vec<&Song>> = BTreeMap::new();
    let mut out = Vec::new();
    for s in songs {
        // A song with no artist has no page to open (as in song lists).
        if s.names.is_empty() {
            continue;
        }
        let album = s.album.as_deref().map(str::trim).filter(|a| !a.is_empty());
        match album {
            Some(a) if !key(a).is_empty() => named.entry(key(a)).or_default().push(s),
            Some(_) => {}
            None if matches!(s.source.as_str(), "youtube" | "soundcloud") => {
                out.push(AlbumEntry {
                    title: s.title.clone(),
                    artist: s.names[0].clone(),
                    compilation: false,
                    loose: true,
                    kind: Some("single".into()),
                    tracks: vec![s.id],
                    added_at: s.added_at.clone(),
                    released: s.released.clone(),
                });
            }
            None => {}
        }
    }
    for songs in named.values() {
        for g in split(songs) {
            let title = common(
                g.songs
                    .iter()
                    .filter_map(|s| s.album.as_deref().map(str::trim)),
            )
            .unwrap_or_default();
            out.push(entry(title, &g));
        }
    }
    out.sort_by_cached_key(|a| (a.title.to_lowercase(), a.artist.to_lowercase()));
    out
}

pub fn artists(idx: &Index, songs: &[Song]) -> Vec<ArtistEntry> {
    let by_id: HashMap<i64, &Song> = songs.iter().map(|s| (s.id, s)).collect();
    let mut out: Vec<ArtistEntry> = idx
        .by_key
        .iter()
        .filter_map(|(k, a)| {
            let mine: Vec<&Song> = a
                .tracks
                .iter()
                .filter_map(|id| by_id.get(id).copied())
                .collect();
            let leads = |s: &&Song| s.names.first().is_some_and(|n| key(n) == *k);
            // Their own newest song stands for them, a feature only if
            // that's all there is.
            let cover = mine
                .iter()
                .copied()
                .filter(leads)
                .max_by_key(|s| s.id)
                .or_else(|| mine.iter().copied().max_by_key(|s| s.id))?;
            Some(ArtistEntry {
                name: a.name.clone(),
                tracks: mine.iter().map(|s| s.id).collect(),
                main: mine
                    .iter()
                    .any(|s| idx.part(s.id, &HashSet::from([k.clone()])) != Some(Part::Guest)),
                cover: cover.id,
                added_at: mine.iter().map(|s| s.added_at.clone()).max()?,
            })
        })
        .collect();
    out.sort_by_cached_key(|a| a.name.to_lowercase());
    out
}

/// Every library song as the lists see it.
pub fn songs(conn: &Connection, idx: &Index) -> rusqlite::Result<Vec<Song>> {
    // One query for them all: asking song by song is slow on a big library.
    let mut all = tracks::list(conn, u32::MAX)?;
    all.reverse();
    with_tags(conn, idx, all)
}

fn with_tags(conn: &Connection, idx: &Index, all: Vec<Track>) -> rusqlite::Result<Vec<Song>> {
    let dates = tracks::release_dates(conn)?;
    let mut st = conn.prepare(
        "SELECT t.id, a.album_artist, a.disc, a.track
         FROM tracks t JOIN album_tags a ON a.track_id = t.id AND a.path = t.file_path",
    )?;
    type Tagged = (Option<String>, Option<u32>, Option<u32>);
    let tagged: HashMap<i64, Tagged> = st
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::with_capacity(all.len());
    for t in all {
        let id = t.id;
        let (album_artist, disc, track) = tagged.get(&id).cloned().unwrap_or_default();
        out.push(Song {
            id,
            title: t.title,
            album: t.album,
            names: idx.by_track.get(&id).cloned().unwrap_or_default(),
            album_artist,
            disc,
            track,
            source: t.source,
            added_at: t.added_at,
            duration: t.duration,
            release: t.release_page.map(|p| format!("{}\u{1f}{}", p.site, p.id)),
            kind: t.release_kind,
            released: dates.get(&id).cloned(),
        });
    }
    Ok(out)
}

/// Library songs with a file, and what was read from it: (id, path, the
/// modified time when read).
fn files(conn: &Connection) -> rusqlite::Result<Vec<(i64, String, Option<i64>)>> {
    let mut st = conn.prepare(
        "SELECT t.id, t.file_path, a.modified_ns
         FROM tracks t LEFT JOIN album_tags a ON a.track_id = t.id AND a.path = t.file_path
         WHERE t.file_path IS NOT NULL AND t.hidden = 0",
    )?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    rows.collect()
}

fn modified_ns(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as i64)
}

/// Reads the tags of every file that's new or changed since it was last
/// read. Files are only ever read.
pub fn read_tags(db: &Database) -> rusqlite::Result<()> {
    let all = files(&db.conn())?;
    for (id, path, read) in all {
        let file = PathBuf::from(&path);
        let now = modified_ns(&file);
        // A file that can't be reached (an unplugged drive) keeps what was
        // read from it before.
        if read == Some(now) || (now == 0 && read.is_some()) {
            continue;
        }
        let info = tags::read(&file).unwrap_or_default();
        db.conn().execute(
            "INSERT INTO album_tags (track_id, path, modified_ns, album_artist, disc, track)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (track_id) DO UPDATE
             SET path = ?2, modified_ns = ?3, album_artist = ?4, disc = ?5, track = ?6",
            params![id, path, now, info.album_artist, info.disc, info.track],
        )?;
    }
    Ok(())
}

/// Reads new and changed files' tags, unless that's already going on.
pub fn read_in_background(db: &Arc<Database>) {
    if !READING.swap(true, Ordering::SeqCst) {
        let db = db.clone();
        std::thread::spawn(move || {
            if let Err(e) = read_tags(&db) {
                tracing::warn!("couldn't keep a file's album tags: {e}");
            }
            READING.store(false, Ordering::SeqCst);
        });
    }
}

/// Each song's place in a list sorted by artist: the albums as the lists
/// group them.
pub fn places(conn: &Connection) -> rusqlite::Result<HashMap<i64, Place>> {
    let songs = songs(conn, &Index::load(conn)?)?;
    Ok(places_of(&songs))
}

fn places_of(songs: &[Song]) -> HashMap<i64, Place> {
    let mut out = HashMap::new();
    for (group, a) in albums(songs).into_iter().enumerate() {
        for (at, id) in a.tracks.into_iter().enumerate() {
            let place = Place {
                artist: a.artist.clone(),
                album: a.title.clone(),
                group,
                at,
            };
            out.insert(id, place);
        }
    }
    // A file with no album tag is on no listed album.
    for s in songs {
        if let Some(first) = s.names.first() {
            out.entry(s.id).or_insert_with(|| Place {
                artist: first.clone(),
                album: s.title.clone(),
                ..Place::default()
            });
        }
    }
    out
}

/// The two lists, from what's known now. New and changed files are read in
/// the background; `reading` says some have never been read.
pub fn lists(db: &Arc<Database>) -> rusqlite::Result<LibraryLists> {
    let (songs, idx, reading) = {
        let conn = db.conn();
        let idx = Index::load(&conn)?;
        let unread = files(&conn)?.iter().any(|f| f.2.is_none());
        (songs(&conn, &idx)?, idx, unread)
    };
    read_in_background(db);
    Ok(LibraryLists {
        albums: albums(&songs),
        artists: artists(&idx, &songs),
        durations: songs
            .iter()
            .filter_map(|s| Some((s.id, s.duration?)))
            .collect(),
        reading,
    })
}

/// The album a song is on, as the lists group it. Only the songs under that
/// album's name are read: an album page asks this and shouldn't wait for the
/// whole library.
pub fn album_of(conn: &Connection, track: i64) -> rusqlite::Result<Option<AlbumEntry>> {
    let idx = Index::load(conn)?;
    let mut st = conn.prepare("SELECT id, album FROM tracks WHERE hidden = 0 ORDER BY id")?;
    let named: Vec<(i64, Option<String>)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let Some((_, album)) = named.iter().find(|n| n.0 == track) else {
        return Ok(None);
    };
    let want = album.as_deref().map(|a| key(a.trim())).unwrap_or_default();
    let ids: Vec<i64> = named
        .iter()
        .filter(|(id, a)| {
            *id == track
                || (!want.is_empty() && a.as_deref().is_some_and(|a| key(a.trim()) == want))
        })
        .map(|n| n.0)
        .collect();
    let mut found = Vec::with_capacity(ids.len());
    for id in ids {
        found.extend(tracks::get(conn, id)?);
    }
    Ok(albums(&with_tags(conn, &idx, found)?)
        .into_iter()
        .find(|a| a.tracks.contains(&track)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::Line;

    fn song(id: i64, names: &[&str], album: &str, album_artist: Option<&str>) -> Song {
        Song {
            id,
            title: format!("song {id}"),
            album: (!album.is_empty()).then(|| album.to_string()),
            names: names.iter().map(|n| n.to_string()).collect(),
            album_artist: album_artist.map(str::to_string),
            source: "local".into(),
            ..Song::default()
        }
    }

    fn shape(songs: &[Song]) -> Vec<(String, String, bool, Vec<i64>)> {
        albums(songs)
            .into_iter()
            .map(|a| (a.title, a.artist, a.compilation, a.tracks))
            .collect()
    }

    #[test]
    fn a_compilation_is_one_album() {
        let va = Some("Various Artists");
        let got = shape(&[
            song(1, &["A"], "Summer", va),
            song(2, &["B"], "Summer", va),
            song(3, &["C"], "Summer", va),
        ]);
        assert_eq!(
            got,
            [("Summer".into(), VARIOUS.into(), true, vec![1, 2, 3])]
        );
    }

    #[test]
    fn same_name_by_different_artists_stays_apart() {
        let got = shape(&[
            song(1, &["A"], "Greatest Hits", None),
            song(2, &["B"], "Greatest Hits", None),
            song(3, &["A", "C"], "greatest hits", None),
            song(4, &["D"], "Greatest Hits", Some("D")),
        ]);
        assert_eq!(got.len(), 3);
        assert!(got.contains(&("Greatest Hits".into(), "A".into(), false, vec![1, 3])));
        assert!(got.contains(&("Greatest Hits".into(), "B".into(), false, vec![2])));
        assert!(got.contains(&("Greatest Hits".into(), "D".into(), false, vec![4])));
    }

    #[test]
    fn features_and_untagged_songs_join_their_album() {
        let got = shape(&[
            song(1, &["A"], "LP", Some("A")),
            song(2, &["B"], "LP", Some("A")),
            // A streaming song with no tag, by the same artist.
            song(3, &["A"], "LP", None),
        ]);
        // A is on two of three, so it's A's album.
        assert_eq!(got, [("LP".into(), "A".into(), false, vec![1, 2, 3])]);
        let chained = shape(&[
            song(1, &["A"], "Split", None),
            song(2, &["B"], "Split", None),
            song(3, &["A", "B"], "Split", None),
        ]);
        assert_eq!(chained.len(), 1);
        assert_eq!(chained[0].3, [1, 2, 3]);
    }

    #[test]
    fn songs_on_one_site_release_group_together_in_track_order() {
        let mut songs = vec![
            song(1, &["A"], "Mix", None),
            song(2, &["B"], "Mix", None),
            song(3, &["C"], "Mix", None),
        ];
        for (s, n) in songs.iter_mut().zip([3, 1, 2]) {
            s.release = Some("youtube\u{1f}x".into());
            s.track = Some(n);
        }
        let got = shape(&songs);
        assert_eq!(got, [("Mix".into(), VARIOUS.into(), true, vec![2, 3, 1])]);
    }

    #[test]
    fn loose_site_songs_are_singles_and_untagged_files_are_not_albums() {
        let mut up = song(1, &["A"], "", None);
        up.source = "soundcloud".into();
        let got = albums(&[up, song(2, &["A"], "", None), song(3, &[], "LP", None)]);
        assert_eq!(got.len(), 1);
        assert!(got[0].loose);
        assert_eq!(got[0].kind.as_deref(), Some("single"));
    }

    #[test]
    fn featured_only_artists_are_marked() {
        let songs = [song(1, &["A", "B"], "", None), song(2, &["A"], "", None)];
        let line = |id, artist: &str| Line {
            id,
            artist: artist.into(),
            ..Line::default()
        };
        let idx = Index::build(&[line(1, "A feat. B"), line(2, "A")], &HashSet::new());
        let got = artists(&idx, &songs);
        assert_eq!(got[0].name, "A");
        assert!(got[0].main);
        assert_eq!(got[0].cover, 2);
        assert!(!got[1].main);
        assert_eq!(got[1].cover, 1);
    }

    #[test]
    fn a_feature_stays_on_its_album_under_the_albums_artist() {
        let mut songs = vec![
            song(1, &["Otuka", "Zed"], "Tides", None),
            song(2, &["Otuka"], "Tides", None),
            song(3, &["Otuka", "Ana"], "Tides", None),
        ];
        songs[0].track = Some(2);
        songs[1].track = Some(1);
        songs[2].track = Some(3);
        let p = places_of(&songs);
        assert!(p
            .values()
            .all(|p| p.artist == "Otuka" && p.album == "Tides"));
        assert_eq!((p[&2].at, p[&1].at, p[&3].at), (0, 1, 2));
    }
}
