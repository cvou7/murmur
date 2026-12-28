//! Songs, albums, artists and playlists in the shapes apps expect
//! (Child, AlbumID3, ArtistID3, Playlist in the protocol's documents).
//! Something not known is left out rather than guessed.

use serde_json::{json, Map, Value};

use crate::catalog::{sort_name, Album, Artist, Catalog, Named, Song, NO_ALBUM};
use crate::media;
use crate::Marks;

/// Ignored when sorting artists, as the protocol wants it told.
pub const ARTICLES: &str = "The";

/// Without what isn't known.
fn known(v: Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.into_iter()
                .filter(|(_, v)| !v.is_null())
                .collect::<Map<_, _>>(),
        ),
        v => v,
    }
}

fn seconds(d: f64) -> i64 {
    d.round() as i64
}

/// Murmur's 0.1 to 10 as one to five stars.
pub fn stars_of(rating: f64) -> i64 {
    ((rating / 2.0).round() as i64).clamp(1, 5)
}

fn named(all: &[Named]) -> Value {
    all.iter()
        .map(|a| json!({ "id": a.id, "name": a.name }))
        .collect()
}

fn genres(all: &[String]) -> Value {
    all.iter().map(|g| json!({ "name": g })).collect()
}

/// A name that's safe as one part of a path.
fn part(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let s = s.trim().trim_matches('.').trim();
    if s.is_empty() { "_" } else { s }.to_string()
}

pub fn song(c: &Catalog, m: &Marks, s: &Song) -> Value {
    let f = &s.fact;
    let here = s.path.is_some();
    let album = c.album(&s.album_id);
    let gain = known(json!({
        "trackGain": f.track_gain,
        "trackPeak": f.track_peak,
        "albumGain": f.album_gain,
        "albumPeak": f.album_peak,
    }));
    let track = f.track.filter(|_| here);
    let number = track.map(|n| format!("{n:02} ")).unwrap_or_default();
    known(json!({
        "id": format!("tr-{}", s.id),
        "parent": s.album_id,
        "isDir": false,
        "title": s.title,
        "album": s.album,
        "artist": s.artist,
        "track": track,
        "discNumber": f.disc,
        "year": s.year(),
        "genre": f.genres.first(),
        "coverArt": format!("tr-{}", s.id),
        "size": here.then_some(f.size).filter(|n| *n > 0),
        "contentType": media::mime(&s.ext),
        "suffix": s.ext,
        "duration": s.duration.map(seconds),
        "bitRate": f.bitrate,
        "bitDepth": f.bit_depth,
        "samplingRate": f.sample_rate,
        "channelCount": f.channels,
        // Made up: apps name their saved copies by it. The real one stays here.
        "path": format!(
            "{}/{}/{number}{} [{}].{}",
            part(album.map_or(&s.artist, |a| &a.artist.name)),
            part(&s.album),
            part(&s.title),
            s.id,
            s.ext,
        ),
        "isVideo": false,
        "userRating": m.ratings.get(&s.id).map(|r| stars_of(*r)),
        "playCount": m.plays.get(&s.id).copied().unwrap_or(0),
        "played": m.played.get(&s.id),
        "created": s.added,
        "starred": m.stars.songs.get(&s.id),
        "albumId": s.album_id,
        "artistId": s.artists.first().map(|a| &a.id),
        "type": "music",
        "mediaType": "song",
        "sortName": s.title.to_lowercase(),
        "genres": genres(&f.genres),
        "artists": named(&s.artists),
        "displayArtist": s.artist,
        "albumArtists": album.map(|a| named(std::slice::from_ref(&a.artist))),
        "displayAlbumArtist": album.map(|a| &a.artist.name),
        "replayGain": Some(gain).filter(|g| g.as_object().is_some_and(|g| !g.is_empty())),
    }))
}

fn date(s: &str) -> Option<Value> {
    let mut parts = s.split('-').map(|p| p.parse::<i32>().ok());
    let year = parts.next()??;
    Some(known(json!({
        "year": year,
        "month": parts.next().flatten(),
        "day": parts.next().flatten(),
    })))
}

pub fn plays(c: &Catalog, m: &Marks, songs: &[usize]) -> u64 {
    songs
        .iter()
        .filter_map(|&i| m.plays.get(&c.songs[i].id))
        .sum()
}

pub fn last_played<'a>(c: &Catalog, m: &'a Marks, songs: &[usize]) -> Option<&'a String> {
    songs
        .iter()
        .filter_map(|&i| m.played.get(&c.songs[i].id))
        .max()
}

pub fn album(c: &Catalog, m: &Marks, a: &Album) -> Value {
    let year: Option<i32> = a.released.as_deref().and_then(|r| r.get(..4)?.parse().ok());
    let released = a.released.as_deref().and_then(date);
    let kind = a.kind.as_deref().map(|k| match k {
        "ep" => "EP",
        "single" => "Single",
        _ => "Album",
    });
    known(json!({
        "id": a.id,
        "name": a.name,
        "artist": a.artist.name,
        "artistId": a.artist.id,
        "coverArt": a.id,
        "songCount": a.songs.len(),
        "duration": seconds(a.duration),
        "playCount": plays(c, m, &a.songs),
        "played": last_played(c, m, &a.songs),
        "created": a.added,
        "starred": m.stars.others.get(&a.id),
        "year": year,
        "genre": a.genres.first(),
        "genres": genres(&a.genres),
        "artists": named(std::slice::from_ref(&a.artist)),
        "displayArtist": a.artist.name,
        "releaseTypes": kind.map(|k| vec![k]),
        "sortName": sort_name(&a.name),
        "originalReleaseDate": released,
        "releaseDate": released,
        "isCompilation": a.artist.name == "Various Artists",
    }))
}

/// An album as a folder, for apps that browse the older way.
pub fn album_folder(c: &Catalog, m: &Marks, a: &Album) -> Value {
    let mut v = album(c, m, a);
    v["parent"] = json!(a.artist.id);
    v["isDir"] = json!(true);
    v["title"] = json!(a.name);
    v["album"] = json!(a.name);
    v["mediaType"] = json!("album");
    v
}

pub fn artist(m: &Marks, a: &Artist) -> Value {
    known(json!({
        "id": a.id,
        "name": a.name,
        "coverArt": a.id,
        "albumCount": a.albums.len(),
        "starred": m.stars.others.get(&a.id),
        "sortName": sort_name(&a.name),
    }))
}

/// The artists with releases of their own, under their first letters.
/// Guests are still found by search and through the songs they're on.
pub fn index(c: &Catalog, m: &Marks) -> Value {
    let mut out: Vec<(String, Vec<Value>)> = Vec::new();
    let mut symbols: Vec<Value> = Vec::new();
    for a in c.artists.iter().filter(|a| a.own > 0) {
        let first = sort_name(&a.name).chars().next().unwrap_or('#');
        if !first.is_alphabetic() {
            symbols.push(artist(m, a));
            continue;
        }
        let letter: String = first.to_uppercase().collect();
        match out.iter_mut().find(|(l, _)| *l == letter) {
            Some((_, v)) => v.push(artist(m, a)),
            None => out.push((letter, vec![artist(m, a)])),
        }
    }
    if !symbols.is_empty() {
        out.insert(0, ("#".into(), symbols));
    }
    out.into_iter()
        .map(|(name, artist)| json!({ "name": name, "artist": artist }))
        .collect()
}

/// Whether an album is one, and not the list of songs without any.
pub fn is_album(a: &Album) -> bool {
    a.name != NO_ALBUM
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_shapes() {
        assert_eq!(stars_of(0.1), 1);
        assert_eq!(stars_of(7.4), 4);
        assert_eq!(stars_of(10.0), 5);
        assert_eq!(part("AC/DC: Live?"), "AC_DC_ Live_");
        assert_eq!(part(".."), "_");
        assert_eq!(
            date("2024-03-09"),
            Some(json!({"year": 2024, "month": 3, "day": 9}))
        );
        assert_eq!(date("2024"), Some(json!({"year": 2024})));
        assert_eq!(date("soon"), None);
    }
}
