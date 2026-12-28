//! The library as phone apps see it: songs on albums by artists.
//!
//! Built in memory from the core's songs and what their files say, and built
//! again when something changed. It follows Murmur's own rules: an album is
//! the songs with the same album name that share an artist, a song on no
//! album at its site stands on its own as a single, and nothing is guessed.
//! Files on no album are listed together under their artist, so apps that
//! only browse albums still reach them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use murmur_core::names;
use murmur_core::source_url;
use murmur_core::tracks::Track;

use crate::store::Fact;

/// Where songs without an album are listed, under their artist.
pub const NO_ALBUM: &str = "Songs with no album";
pub const UNKNOWN_ARTIST: &str = "Unknown artist";
const VARIOUS: &str = "Various Artists";

#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Song {
    pub id: i64,
    pub title: String,
    /// The artist line as Murmur shows it.
    pub artist: String,
    /// Each artist on it, the first leading.
    pub artists: Vec<Named>,
    pub album_id: String,
    pub album: String,
    /// The file, when it's here; otherwise the song plays from `url`.
    pub path: Option<String>,
    pub url: Option<String>,
    pub source: String,
    /// The file's extension, or the one a streamed song most likely gets.
    pub ext: String,
    pub duration: Option<f64>,
    pub added: String,
    pub released: Option<String>,
    pub fact: Fact,
}

impl Song {
    pub fn year(&self) -> Option<i32> {
        self.released.as_deref()?.get(..4)?.parse().ok()
    }
}

#[derive(Debug, Clone)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub artist: Named,
    /// Places in [`Catalog::songs`], in album order.
    pub songs: Vec<usize>,
    /// When its newest song was added.
    pub added: String,
    pub released: Option<String>,
    pub genres: Vec<String>,
    /// `album`, `ep` or `single`, when the site says.
    pub kind: Option<String>,
    pub duration: f64,
}

#[derive(Debug, Clone)]
pub struct Artist {
    pub id: String,
    pub name: String,
    /// Places in [`Catalog::albums`]: their own first, then ones they're on.
    pub albums: Vec<usize>,
    /// How many of those are their own.
    pub own: usize,
    pub songs: Vec<usize>,
}

#[derive(Debug, Default)]
pub struct Catalog {
    /// By title.
    pub songs: Vec<Song>,
    /// By name.
    pub albums: Vec<Album>,
    /// By name, without a leading "The".
    pub artists: Vec<Artist>,
    pub song_at: HashMap<i64, usize>,
    pub album_at: HashMap<String, usize>,
    pub artist_at: HashMap<String, usize>,
    /// Genre: songs and albums.
    pub genres: BTreeMap<String, (usize, usize)>,
}

fn hash(s: &str) -> String {
    format!("{:x}", md5::compute(s))[..16].to_string()
}

/// How names are compared: no case, spaces or punctuation, unless that's all
/// the name is.
fn key(name: &str) -> String {
    let k = names::compact(name);
    if k.is_empty() {
        name.trim().to_lowercase()
    } else {
        k
    }
}

pub fn artist_id(name: &str) -> String {
    format!("ar-{}", hash(&key(name)))
}

/// A name for sorting and for the letter it's listed under.
pub fn sort_name(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    match lower.strip_prefix("the ") {
        Some(rest) if !rest.trim().is_empty() => rest.trim().to_string(),
        _ => lower,
    }
}

/// What a catalog is built from.
#[derive(Default)]
pub struct Input {
    pub tracks: Vec<Track>,
    pub facts: HashMap<i64, Fact>,
    /// Each song's artists by name, as the artists module splits them.
    pub credits: HashMap<i64, Vec<String>>,
    pub released: HashMap<i64, String>,
    /// Songs with no file here are included too.
    pub streaming: bool,
}

/// The link a song without a file plays from.
fn stream_link(t: &Track) -> Option<String> {
    if t.source_gone {
        return None;
    }
    source_url::clean(t.source_url.as_deref()?)
        .ok()
        .map(|c| c.url)
}

fn ext_of(path: &str) -> String {
    // Paths can be stored with either kind of slash.
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

struct Draft {
    song: Song,
    kind: Option<String>,
    release: Option<String>,
    /// The album tag, tidied.
    tag: Option<String>,
}

/// Songs with the same album name, split into groups that share an artist,
/// the album artist tag, or the release their site names.
fn same_album(drafts: &[Draft], members: &[usize]) -> Vec<Vec<usize>> {
    let mut groups: Vec<(HashSet<String>, Vec<usize>)> = Vec::new();
    for &i in members {
        let d = &drafts[i];
        let mut marks: HashSet<String> = d.song.artists.iter().map(|a| a.id.clone()).collect();
        if let Some(a) = &d.song.fact.album_artist {
            marks.insert(artist_id(a));
        }
        marks.extend(d.release.iter().map(|r| format!("release {r}")));
        let mut all = vec![i];
        // One song can join groups that had nothing in common until now.
        let (hit, rest): (Vec<_>, Vec<_>) = groups
            .into_iter()
            .partition(|(m, _)| !m.is_disjoint(&marks));
        groups = rest;
        for (m, songs) in hit {
            marks.extend(m);
            all.extend(songs);
        }
        groups.push((marks, all));
    }
    groups.into_iter().map(|(_, songs)| songs).collect()
}

/// The most common of these, the first of them when there's a tie.
fn most_common<'a>(all: impl Iterator<Item = &'a str>) -> Option<(&'a str, usize)> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for s in all {
        match counts.iter_mut().find(|(k, _)| *k == s) {
            Some(c) => c.1 += 1,
            None => counts.push((s, 1)),
        }
    }
    counts
        .into_iter()
        .reduce(|best, c| if c.1 > best.1 { c } else { best })
}

/// Whose album it is: what the files' album artist tag says, else the artist
/// on at least half its songs, else various artists.
fn album_artist(drafts: &[Draft], songs: &[usize]) -> String {
    let tags = songs
        .iter()
        .filter_map(|&i| drafts[i].song.fact.album_artist.as_deref());
    if let Some((tag, _)) = most_common(tags) {
        // The spelling the songs use, when it's one of their artists.
        let id = artist_id(tag);
        return songs
            .iter()
            .flat_map(|&i| &drafts[i].song.artists)
            .find(|a| a.id == id)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| tag.to_string());
    }
    // Leads count before guests when both are on every song.
    let leads = songs
        .iter()
        .filter_map(|&i| drafts[i].song.artists.first())
        .map(|a| a.name.as_str());
    if let Some((name, n)) = most_common(leads) {
        if n * 2 >= songs.len() {
            return name.to_string();
        }
    }
    let any = songs
        .iter()
        .flat_map(|&i| &drafts[i].song.artists)
        .map(|a| a.name.as_str());
    match most_common(any) {
        Some((name, n)) if n * 2 >= songs.len() => name.to_string(),
        _ => VARIOUS.to_string(),
    }
}

/// An album being put together: its ID, name, artist, songs and type.
type Group = (String, String, String, Vec<usize>, Option<String>);

impl Catalog {
    pub fn build(input: Input) -> Catalog {
        let mut drafts: Vec<Draft> = Vec::new();
        for t in input.tracks {
            let path = t.file_path.clone().filter(|_| !t.file_missing);
            let url = stream_link(&t);
            if path.is_none() && (url.is_none() || !input.streaming) {
                continue;
            }
            let line = t
                .artist
                .as_deref()
                .map(str::trim)
                .filter(|a| !a.is_empty())
                .unwrap_or(UNKNOWN_ARTIST)
                .to_string();
            let mut artists: Vec<Named> = Vec::new();
            let credited = input
                .credits
                .get(&t.id)
                .filter(|c| !c.is_empty())
                .cloned()
                // Without the artists module only the certain separator splits.
                .unwrap_or_else(|| line.split(';').map(|s| s.trim().to_string()).collect());
            for name in credited {
                let id = artist_id(&name);
                if !name.is_empty() && !artists.iter().any(|a| a.id == id) {
                    artists.push(Named { id, name });
                }
            }
            if artists.is_empty() {
                artists.push(Named {
                    id: artist_id(UNKNOWN_ARTIST),
                    name: UNKNOWN_ARTIST.into(),
                });
            }
            let ext = match &path {
                Some(p) => ext_of(p),
                None if t.source == "soundcloud" => "mp3".into(),
                None => "m4a".into(),
            };
            let fact = match &path {
                Some(_) => input.facts.get(&t.id).cloned().unwrap_or_default(),
                None => Fact::default(),
            };
            drafts.push(Draft {
                tag: t
                    .album
                    .as_deref()
                    .map(names::tidy)
                    .filter(|a| !a.is_empty()),
                kind: t.release_kind.clone(),
                release: t
                    .release_page
                    .as_ref()
                    .map(|r| format!("{}:{}", r.site, r.id)),
                song: Song {
                    id: t.id,
                    title: t.title,
                    artist: line,
                    artists,
                    album_id: String::new(),
                    album: String::new(),
                    path,
                    url,
                    source: t.source,
                    ext,
                    duration: t.duration,
                    added: t.added_at,
                    released: input
                        .released
                        .get(&t.id)
                        .cloned()
                        .or_else(|| fact.released.clone()),
                    fact,
                },
            });
        }
        drafts.sort_by_cached_key(|d| (d.song.title.to_lowercase(), d.song.id));

        let mut groups: Vec<Group> = Vec::new();
        let mut by_name: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut loose: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, d) in drafts.iter().enumerate() {
            match &d.tag {
                Some(a) => by_name.entry(key(a)).or_default().push(i),
                None if matches!(d.song.source.as_str(), "youtube" | "soundcloud") => {
                    groups.push((
                        format!("al-t{}", d.song.id),
                        d.song.title.clone(),
                        d.song.artists[0].name.clone(),
                        vec![i],
                        Some("single".into()),
                    ));
                }
                None => loose
                    .entry(d.song.artists[0].id.clone())
                    .or_default()
                    .push(i),
            }
        }
        for (k, members) in &by_name {
            let mut same: Vec<Group> = Vec::new();
            for songs in same_album(&drafts, members) {
                let artist = album_artist(&drafts, &songs);
                let id = format!("al-{}", hash(&format!("{k}\u{1f}{}", key(&artist))));
                // Two groups under one name and artist are one album after all.
                if let Some(g) = same.iter_mut().find(|g| g.0 == id) {
                    g.3.extend(songs);
                    continue;
                }
                let name = most_common(songs.iter().filter_map(|&i| drafts[i].tag.as_deref()))
                    .map(|(n, _)| n.to_string())
                    .unwrap_or_default();
                same.push((id, name, artist, songs, None));
            }
            for g in &mut same {
                let kinds: HashSet<&str> =
                    g.3.iter()
                        .filter_map(|&i| drafts[i].kind.as_deref())
                        .collect();
                if kinds.len() == 1 {
                    g.4 = kinds.into_iter().next().map(str::to_string);
                }
            }
            groups.extend(same);
        }
        for (artist, songs) in loose {
            let name = drafts[songs[0]].song.artists[0].name.clone();
            groups.push((
                format!("al-n{}", artist.trim_start_matches("ar-")),
                NO_ALBUM.into(),
                name,
                songs,
                None,
            ));
        }

        let mut albums: Vec<Album> = Vec::new();
        for (id, name, artist, mut songs, kind) in groups {
            songs.sort_by_cached_key(|&i| {
                let f = &drafts[i].song.fact;
                (
                    f.disc.unwrap_or(1),
                    f.track.unwrap_or(u32::MAX),
                    // As the artist pages list them: in the order they were added.
                    if name == NO_ALBUM {
                        0
                    } else {
                        drafts[i].song.id
                    },
                    i,
                )
            });
            for &i in &songs {
                drafts[i].song.album_id = id.clone();
                drafts[i].song.album = name.clone();
            }
            let of = |i: &usize| &drafts[*i].song;
            let mut genres: Vec<String> = Vec::new();
            for g in songs.iter().flat_map(|i| &of(i).fact.genres) {
                if !genres.contains(g) {
                    genres.push(g.clone());
                }
            }
            albums.push(Album {
                added: songs
                    .iter()
                    .map(|i| of(i).added.clone())
                    .max()
                    .unwrap_or_default(),
                released: match name == NO_ALBUM {
                    true => None,
                    false => most_common(songs.iter().filter_map(|i| of(i).released.as_deref()))
                        .map(|(d, _)| d.to_string()),
                },
                duration: songs.iter().filter_map(|i| of(i).duration).sum(),
                artist: Named {
                    id: artist_id(&artist),
                    name: artist,
                },
                id,
                name,
                songs,
                genres,
                kind,
            });
        }
        albums.sort_by_cached_key(|a| (sort_name(&a.name), a.id.clone()));

        let songs: Vec<Song> = drafts.into_iter().map(|d| d.song).collect();
        let mut found: HashMap<String, Artist> = HashMap::new();
        let entry = |found: &mut HashMap<String, Artist>, n: &Named| {
            found.entry(n.id.clone()).or_insert_with(|| Artist {
                id: n.id.clone(),
                name: n.name.clone(),
                albums: Vec::new(),
                own: 0,
                songs: Vec::new(),
            });
        };
        for (i, s) in songs.iter().enumerate() {
            for a in &s.artists {
                entry(&mut found, a);
                if let Some(x) = found.get_mut(&a.id) {
                    x.songs.push(i);
                }
            }
        }
        for (i, al) in albums.iter().enumerate() {
            entry(&mut found, &al.artist);
            if let Some(x) = found.get_mut(&al.artist.id) {
                x.albums.push(i);
                x.own += 1;
            }
        }
        // Then the albums they're only a guest on.
        for (i, al) in albums.iter().enumerate() {
            for a in al.songs.iter().flat_map(|&s| &songs[s].artists) {
                if let Some(x) = found.get_mut(&a.id) {
                    if !x.albums.contains(&i) {
                        x.albums.push(i);
                    }
                }
            }
        }
        let mut artists: Vec<Artist> = found.into_values().collect();
        artists.sort_by_cached_key(|a| (sort_name(&a.name), a.id.clone()));

        let mut genres: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for g in songs.iter().flat_map(|s| &s.fact.genres) {
            genres.entry(g.clone()).or_default().0 += 1;
        }
        for g in albums.iter().flat_map(|a| &a.genres) {
            genres.entry(g.clone()).or_default().1 += 1;
        }
        Catalog {
            song_at: songs.iter().enumerate().map(|(i, s)| (s.id, i)).collect(),
            album_at: albums
                .iter()
                .enumerate()
                .map(|(i, a)| (a.id.clone(), i))
                .collect(),
            artist_at: artists
                .iter()
                .enumerate()
                .map(|(i, a)| (a.id.clone(), i))
                .collect(),
            songs,
            albums,
            artists,
            genres,
        }
    }

    pub fn song(&self, id: i64) -> Option<&Song> {
        self.song_at.get(&id).map(|&i| &self.songs[i])
    }
    pub fn album(&self, id: &str) -> Option<&Album> {
        self.album_at.get(id).map(|&i| &self.albums[i])
    }
    pub fn artist(&self, id: &str) -> Option<&Artist> {
        self.artist_at.get(id).map(|&i| &self.artists[i])
    }
}

/// Words to look for, folded as Murmur's own search folds them.
pub fn words(query: &str) -> Vec<String> {
    names::fold(query)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// How well a name answers a search: every word must be in the name or in
/// what's around it (its artist, its album). Lower is better.
pub fn matches(words: &[String], name: &str, around: &str) -> Option<u8> {
    if words.is_empty() {
        return Some(0);
    }
    let name = names::fold(name);
    let all = format!("{name} {}", names::fold(around));
    if !words.iter().all(|w| all.contains(w.as_str())) {
        return None;
    }
    let phrase = words.join(" ");
    Some(if name == phrase {
        0
    } else if name.starts_with(&phrase) {
        1
    } else if words.iter().all(|w| name.contains(w.as_str())) {
        2
    } else {
        3
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: i64, title: &str, artist: &str, album: Option<&str>) -> Track {
        Track {
            id,
            source: "local".into(),
            source_id: None,
            source_url: None,
            title: title.into(),
            artist: Some(artist.into()),
            file_path: Some(format!("D:\\Music\\{title}.MP3")),
            format: None,
            added_at: format!("2026-12-{id:02}T00:00:00Z"),
            album: album.map(str::to_string),
            duration: Some(100.0),
            cover_url: None,
            file_missing: false,
            release_kind: None,
            release_page: None,
            source_gone: false,
        }
    }

    fn credits(all: &[(i64, &[&str])]) -> HashMap<i64, Vec<String>> {
        all.iter()
            .map(|(id, n)| (*id, n.iter().map(|s| s.to_string()).collect()))
            .collect()
    }

    #[test]
    fn albums_group_by_name_and_shared_artist() {
        let c = Catalog::build(Input {
            tracks: vec![
                track(1, "one", "Otuka", Some("Greatest Hits")),
                track(2, "two", "Otuka, Guest", Some("greatest hits")),
                track(3, "three", "Queen", Some("Greatest Hits")),
            ],
            credits: credits(&[(1, &["Otuka"]), (2, &["Otuka", "Guest"]), (3, &["Queen"])]),
            ..Default::default()
        });
        assert_eq!(c.albums.len(), 2);
        let otuka = c.artist(&artist_id("otuka")).unwrap();
        assert_eq!((otuka.albums.len(), otuka.own), (1, 1));
        let al = &c.albums[otuka.albums[0]];
        assert_eq!(al.songs.len(), 2);
        assert_eq!(al.duration, 200.0);
        assert_eq!(al.added, "2026-12-02T00:00:00Z");
        // A guest reaches the album, but it isn't theirs.
        let guest = c.artist(&artist_id("Guest")).unwrap();
        assert_eq!((guest.albums.len(), guest.own), (1, 0));
        assert_eq!(c.song(1).unwrap().ext, "mp3");
    }

    #[test]
    fn a_compilation_is_one_album_by_its_tag() {
        let fact = |n| Fact {
            album_artist: Some("Various Artists".into()),
            track: Some(n),
            ..Default::default()
        };
        let c = Catalog::build(Input {
            tracks: vec![
                track(1, "b", "A", Some("Mix")),
                track(2, "a", "B", Some("Mix")),
            ],
            facts: [(1, fact(1)), (2, fact(2))].into(),
            ..Default::default()
        });
        assert_eq!(c.albums.len(), 1);
        assert_eq!(c.albums[0].artist.name, "Various Artists");
        let order: Vec<i64> = c.albums[0].songs.iter().map(|&i| c.songs[i].id).collect();
        assert_eq!(order, [1, 2], "by track number");
    }

    #[test]
    fn songs_with_no_album_stay_reachable() {
        let mut stream = track(3, "upload", "Otuka", None);
        stream.source = "soundcloud".into();
        stream.source_url = Some("https://soundcloud.com/otuka/upload".into());
        stream.file_path = None;
        let input = |streaming| Input {
            tracks: vec![
                track(1, "x", "Otuka", None),
                track(2, "y", "Otuka", None),
                stream.clone(),
            ],
            streaming,
            ..Default::default()
        };
        let c = Catalog::build(input(true));
        let names: Vec<&str> = c.albums.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, [NO_ALBUM, "upload"]);
        assert_eq!(c.albums[0].songs.len(), 2);
        assert_eq!(c.albums[1].kind.as_deref(), Some("single"));
        assert_eq!(c.artists.len(), 1);
        let c = Catalog::build(input(false));
        assert_eq!(c.songs.len(), 2, "only songs with a file");
    }

    #[test]
    fn a_missing_file_with_no_link_is_left_out() {
        let mut t = track(1, "gone", "A", None);
        t.file_missing = true;
        let c = Catalog::build(Input {
            tracks: vec![t],
            streaming: true,
            ..Default::default()
        });
        assert!(c.songs.is_empty() && c.albums.is_empty() && c.artists.is_empty());
    }

    #[test]
    fn names_that_are_only_symbols_dont_merge() {
        assert_ne!(artist_id("!!!"), artist_id("???"));
        assert_eq!(artist_id("The  Beatles"), artist_id("the beatles"));
        assert_eq!(sort_name("The Beatles"), "beatles");
        assert_eq!(sort_name("The The"), "the");
    }

    #[test]
    fn search_ranks_names_first() {
        let w = words("Don't stop");
        assert_eq!(matches(&w, "Dont Stop", "Queen"), Some(0));
        assert_eq!(matches(&w, "Don't Stop Me Now", "Queen"), Some(1));
        assert_eq!(
            matches(&words("queen now"), "Don't Stop Me Now", "Queen"),
            Some(3)
        );
        assert_eq!(matches(&w, "Stop", "Queen"), None);
    }
}
