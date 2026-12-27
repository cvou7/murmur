//! MusicBee's playlists folder ("library playlists" in its preferences):
//! M3U files, one level of subfolders. Only read.

use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Playlist {
    pub name: String,
    /// The subfolder it's in, if any (becomes a Murmur playlist folder).
    pub folder: Option<String>,
    /// Song files, as Windows paths, in order.
    pub paths: Vec<String>,
    /// The file it came from.
    pub file: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Folder {
    pub playlists: Vec<Playlist>,
    /// Auto playlists (`.xautopf`): rules, not songs; not imported.
    pub auto: Vec<String>,
    /// Files that couldn't be read.
    pub unreadable: Vec<String>,
}

/// Text from a playlist file: UTF-8 (with or without a byte order mark), or
/// the old Windows code page read as Latin-1.
fn decode(bytes: &[u8]) -> String {
    let b = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
}

/// The song paths in an M3U, resolved against the playlist's own folder.
pub fn parse(text: &str, base: &Path) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter(|l| !l.contains("://"))
        .map(|l| {
            let p = l.replace('/', "\\");
            let absolute = p.starts_with("\\\\") || (p.len() > 1 && p.as_bytes()[1] == b':');
            if absolute {
                tidy(&p)
            } else {
                let joined: PathBuf = base.join(&p);
                tidy(&joined.display().to_string().replace('/', "\\"))
            }
        })
        .collect()
}

/// Folds "." and ".." out of a Windows path, without asking the disk.
fn tidy(p: &str) -> String {
    let unc = p.starts_with("\\\\");
    let mut parts: Vec<&str> = Vec::new();
    for part in p.split('\\') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.len() > 1 {
                    parts.pop();
                }
            }
            x => parts.push(x),
        }
    }
    let joined = parts.join("\\");
    if unc {
        format!("\\\\{joined}")
    } else {
        joined
    }
}

fn read_list(path: &Path, folder: Option<String>, out: &mut Folder) {
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    match std::fs::read(path) {
        Ok(b) => out.playlists.push(Playlist {
            name,
            folder,
            paths: parse(&decode(&b), path.parent().unwrap_or(Path::new(""))),
            file: path.display().to_string(),
        }),
        Err(e) => {
            tracing::warn!(file = %path.display(), "playlist not read: {e}");
            out.unreadable.push(path.display().to_string());
        }
    }
}

fn ext(p: &Path) -> String {
    p.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn read(dir: &Path) -> Result<Folder, String> {
    let mut out = Folder::default();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    items.sort();
    for p in items {
        if p.is_dir() {
            let folder = p.file_name().map(|n| n.to_string_lossy().into_owned());
            let Ok(inner) = std::fs::read_dir(&p) else {
                continue;
            };
            let mut inner: Vec<PathBuf> = inner.flatten().map(|e| e.path()).collect();
            inner.sort();
            // Murmur's folders are one level deep: deeper ones join this one.
            for q in inner.into_iter().filter(|q| q.is_file()) {
                match ext(&q).as_str() {
                    "m3u" | "m3u8" => read_list(&q, folder.clone(), &mut out),
                    "xautopf" => out.auto.push(q.display().to_string()),
                    _ => {}
                }
            }
        } else {
            match ext(&p).as_str() {
                "m3u" | "m3u8" => read_list(&p, None, &mut out),
                "xautopf" => out.auto.push(p.display().to_string()),
                _ => {}
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_resolved_and_comments_skipped() {
        let text = "#EXTM3U\r\n#EXTINF:123,A - B\r\nD:\\Music\\Library\\a.mp3\r\n..\\Library\\b.flac\r\nhttps://x\r\n\r\n";
        let got = parse(text, Path::new("D:\\Music\\Playlists"));
        assert_eq!(got[0], "D:\\Music\\Library\\a.mp3");
        assert_eq!(got[1], "D:\\Music\\Library\\b.flac");
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn old_code_page_files_are_read() {
        assert_eq!(decode(b"Beyonc\xe9"), "Beyonc\u{e9}");
        assert_eq!(decode(b"\xEF\xBB\xBFok"), "ok");
    }
}
