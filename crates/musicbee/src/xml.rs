//! MusicBee's library file in iTunes format ("export the library as an
//! iTunes formatted XML file" in MusicBee's Library preferences). Only read.

use std::path::Path;

use plist::{Dictionary, Value};
use serde::Serialize;

/// One song as MusicBee knows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Song {
    /// The file, as a Windows path.
    pub path: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    /// 0.0 to 10.0 (MusicBee's stars × 2), when rated.
    pub rating: Option<f64>,
    pub plays: u64,
    pub skips: u64,
    /// UTC, `2026-12-01T20:15:00Z`.
    pub last_played: Option<String>,
    pub date_added: Option<String>,
    /// Bytes, as MusicBee saw the file.
    pub size: Option<u64>,
}

/// A playlist in the file (used when there's no playlists folder).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Playlist {
    pub name: String,
    pub paths: Vec<String>,
    /// An auto (smart) playlist: rules, not songs.
    pub auto: bool,
}

#[derive(Debug, Default)]
pub struct Library {
    pub songs: Vec<Song>,
    pub playlists: Vec<Playlist>,
}

/// `file://localhost/D:/Music/a%20b.mp3` → `D:\Music\a b.mp3`.
pub fn location_to_path(loc: &str) -> Option<String> {
    let rest = loc
        .strip_prefix("file://localhost/")
        .or_else(|| loc.strip_prefix("file:///"))
        .or_else(|| loc.strip_prefix("file://"))?;
    let decoded = percent_encoding::percent_decode_str(rest)
        .decode_utf8_lossy()
        .into_owned();
    // A UNC share keeps its leading slashes.
    let p = if decoded.len() > 1 && decoded.as_bytes()[1] == b':' {
        decoded
    } else if let Some(unc) = loc.strip_prefix("file://") {
        let unc = percent_encoding::percent_decode_str(unc).decode_utf8_lossy();
        format!("//{unc}")
    } else {
        decoded
    };
    Some(p.replace('/', "\\"))
}

fn int(d: &Dictionary, k: &str) -> Option<i64> {
    d.get(k).and_then(|v| {
        v.as_signed_integer()
            .or_else(|| v.as_unsigned_integer().map(|u| u as i64))
    })
}

fn text(d: &Dictionary, k: &str) -> Option<String> {
    d.get(k)
        .and_then(Value::as_string)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn date(d: &Dictionary, k: &str) -> Option<String> {
    d.get(k).and_then(Value::as_date).map(|t| t.to_xml_format())
}

/// MusicBee writes 0–100 (20 a star, 10 a half star). A computed (album)
/// rating isn't the user's.
fn rating(d: &Dictionary) -> Option<f64> {
    if d.get("Rating Computed").and_then(Value::as_boolean) == Some(true) {
        return None;
    }
    let r = int(d, "Rating")?;
    // 90 (four and a half stars) is 9.0.
    (1..=100).contains(&r).then(|| (r as f64).round() / 10.0)
}

pub fn read(path: &Path) -> Result<Library, String> {
    let v =
        Value::from_file(path).map_err(|e| format!("not a library file MusicBee wrote: {e}"))?;
    let root = v
        .as_dictionary()
        .ok_or("not a library file MusicBee wrote: no dictionary at the top")?;
    let mut lib = Library::default();
    let mut by_id = std::collections::HashMap::new();
    if let Some(tracks) = root.get("Tracks").and_then(Value::as_dictionary) {
        for (id, t) in tracks {
            let Some(t) = t.as_dictionary() else { continue };
            let Some(path) = text(t, "Location").and_then(|l| location_to_path(&l)) else {
                continue;
            };
            by_id.insert(id.clone(), path.clone());
            lib.songs.push(Song {
                path,
                title: text(t, "Name"),
                artist: text(t, "Artist"),
                rating: rating(t),
                plays: int(t, "Play Count").unwrap_or(0).max(0) as u64,
                skips: int(t, "Skip Count").unwrap_or(0).max(0) as u64,
                last_played: date(t, "Play Date UTC"),
                date_added: date(t, "Date Added"),
                size: int(t, "Size").and_then(|n| u64::try_from(n).ok()),
            });
        }
    }
    if let Some(lists) = root.get("Playlists").and_then(Value::as_array) {
        for p in lists {
            let Some(p) = p.as_dictionary() else { continue };
            // The whole library, built-in views and folders aren't playlists.
            let builtin = p.get("Master").and_then(Value::as_boolean) == Some(true)
                || p.contains_key("Distinguished Kind")
                || p.get("Folder").and_then(Value::as_boolean) == Some(true);
            if builtin {
                continue;
            }
            let Some(name) = text(p, "Name") else {
                continue;
            };
            let paths = p
                .get("Playlist Items")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|i| i.as_dictionary())
                        .filter_map(|i| int(i, "Track ID"))
                        .filter_map(|id| by_id.get(&id.to_string()).cloned())
                        .collect()
                })
                .unwrap_or_default();
            lib.playlists.push(Playlist {
                name,
                paths,
                auto: p.contains_key("Smart Info") || p.contains_key("Smart Criteria"),
            });
        }
    }
    Ok(lib)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locations_become_windows_paths() {
        assert_eq!(
            location_to_path(
                "file://localhost/D:/Music/Library/Rap/A%20B%20%E3%80%8C%E3%80%8D.mp3"
            )
            .unwrap(),
            r"D:\Music\Library\Rap\A B 「」.mp3"
        );
        assert_eq!(location_to_path("file:///C:/x.flac").unwrap(), r"C:\x.flac");
        assert!(location_to_path("http://x").is_none());
    }
}
