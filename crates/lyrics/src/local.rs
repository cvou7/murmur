//! Lyrics in the user's own files: in the tags, or an `.lrc` file of the
//! same name next to the song. Files are only opened for reading.

use std::path::{Path, PathBuf};

use lofty::prelude::*;
use lofty::tag::ItemKey;

use crate::lrc::Lyrics;

/// Where a song's lyrics were found on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    Tags,
    LrcFile,
}

impl Found {
    pub fn source(self) -> &'static str {
        match self {
            Found::Tags => "file",
            Found::LrcFile => "lrc_file",
        }
    }
}

fn sidecar(path: &Path) -> Option<PathBuf> {
    let p = path.with_extension("lrc");
    (p != path && p.is_file()).then_some(p)
}

/// Lyrics text in the file's tags (every tag the file has).
fn in_tags(path: &Path) -> Option<String> {
    let probe = lofty::probe::Probe::open(path).ok()?;
    let file = probe.guess_file_type().ok()?.read().ok()?;
    let mut best: Option<String> = None;
    for tag in file.tags() {
        for key in [ItemKey::Lyrics, ItemKey::UnsyncLyrics] {
            for v in tag.get_strings(key) {
                let v = v.trim();
                if v.is_empty() {
                    continue;
                }
                // Prefer LRC text when a file has both.
                if crate::lrc::parse(v).is_some() {
                    return Some(v.to_string());
                }
                if best.is_none() {
                    best = Some(v.to_string());
                }
            }
        }
    }
    best
}

/// A file's own lyrics: synced from the tags, then from an `.lrc` file, then
/// plain from the tags, then a plain `.lrc` file.
pub fn read(path: &Path) -> Option<(Lyrics, Found)> {
    let tags = in_tags(path).map(|t| Lyrics::from_text(&t));
    let lrc = sidecar(path)
        .and_then(|p| std::fs::read(p).ok())
        .map(|b| Lyrics::from_text(&String::from_utf8_lossy(&b)));
    let tags = tags.filter(|l| !l.is_empty());
    let lrc = lrc.filter(|l| !l.is_empty());
    match (tags, lrc) {
        (Some(t), _) if t.synced.is_some() => Some((t, Found::Tags)),
        (_, Some(l)) if l.synced.is_some() => Some((l, Found::LrcFile)),
        (Some(t), _) => Some((t, Found::Tags)),
        (None, Some(l)) => Some((l, Found::LrcFile)),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_lrc_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("song.mp3");
        std::fs::write(&song, b"not really audio").unwrap();
        std::fs::write(
            dir.path().join("song.lrc"),
            "[00:01.00]one\n[00:02.00]two\n",
        )
        .unwrap();
        let (l, found) = read(&song).unwrap();
        assert_eq!(found, Found::LrcFile);
        assert_eq!(l.synced.unwrap().len(), 2);
    }

    #[test]
    fn nothing_when_no_lyrics() {
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("song.mp3");
        std::fs::write(&song, b"x").unwrap();
        assert!(read(&song).is_none());
    }
}
