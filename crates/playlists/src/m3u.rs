//! M3U export. The database is the source of truth; M3U is only a copy for
//! other players (MusicBee, while both are in use).
//!
//! Extended M3U, UTF-8, Windows line endings, full file paths in playlist
//! order. Streaming-only songs have no file, so they're left out and counted.

use std::path::{Path, PathBuf};

use crate::store::Playlist;

pub struct Export {
    pub text: String,
    /// Songs written.
    pub written: u32,
    /// Streaming-only songs left out.
    pub left_out: u32,
}

/// Puts a value on one line: an M3U line break would start a new entry.
fn one_line(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn render(p: &Playlist) -> Export {
    let mut text = String::from("#EXTM3U\r\n");
    text.push_str(&format!("#PLAYLIST:{}\r\n", one_line(&p.summary.name)));
    let (mut written, mut left_out) = (0, 0);
    for e in &p.entries {
        let t = &e.track;
        let Some(path) = t.file_path.as_deref() else {
            left_out += 1;
            continue;
        };
        let secs = t
            .duration
            .filter(|d| d.is_finite() && *d > 0.0)
            .map(|d| d.round() as i64)
            .unwrap_or(-1);
        let title = one_line(&t.title);
        let label = match t.artist.as_deref().map(one_line).filter(|a| !a.is_empty()) {
            Some(a) => format!("{a} - {title}"),
            None => title,
        };
        text.push_str(&format!("#EXTINF:{secs},{label}\r\n{}\r\n", one_line(path)));
        written += 1;
    }
    Export {
        text,
        written,
        left_out,
    }
}

/// Checks where an export may go: a full path to a `.m3u` or `.m3u8` file in
/// a folder that exists. Anything else is refused, so the backend can't be
/// asked to write some other kind of file.
pub fn check_target(path: &str) -> Result<PathBuf, String> {
    if path.len() > 1024 {
        return Err("that path is too long".into());
    }
    let p = PathBuf::from(path);
    if !p.is_absolute() {
        return Err("the export needs a full path".into());
    }
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if !matches!(ext.as_deref(), Some("m3u" | "m3u8")) {
        return Err("playlists are exported as .m3u8 or .m3u files only".into());
    }
    if p.is_dir() {
        return Err("that path is a folder".into());
    }
    match p.parent() {
        Some(dir) if dir.is_dir() => Ok(p),
        _ => Err("the folder to save in doesn't exist".into()),
    }
}

/// Writes the file through Murmur's file gate (core `files`): a new file is
/// made; a file Murmur exported before is replaced; any other file (one of
/// MusicBee's playlists, say) only with `confirmed`, after a backup. A `.m3u`
/// gets a UTF-8 byte order mark so players don't read it in the old Windows
/// code page.
pub fn write(
    conn: &rusqlite::Connection,
    target: &Path,
    text: &str,
    confirmed: bool,
) -> Result<(), murmur_core::files::FileError> {
    let bom = target
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("m3u"));
    let mut bytes = Vec::with_capacity(text.len() + 3);
    if bom {
        bytes.extend_from_slice(b"\xEF\xBB\xBF");
    }
    bytes.extend_from_slice(text.as_bytes());
    murmur_core::files::write_chosen(conn, target, &bytes, confirmed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Entry, Summary};
    use murmur_core::tracks::Track;

    fn track(title: &str, artist: Option<&str>, file: Option<&str>, dur: Option<f64>) -> Track {
        Track {
            id: 1,
            source: "youtube".into(),
            source_id: None,
            source_url: None,
            title: title.into(),
            artist: artist.map(str::to_string),
            file_path: file.map(str::to_string),
            format: None,
            added_at: String::new(),
            album: None,
            duration: dur,
            cover_url: None,
            file_missing: false,
            release_kind: None,
            release_page: None,
            source_gone: false,
        }
    }

    fn playlist(tracks: Vec<Track>) -> Playlist {
        Playlist {
            summary: Summary {
                id: 1,
                name: "Night\ndrive".into(),
                description: None,
                folder_id: None,
                picture: None,
                track_count: tracks.len() as u32,
                downloaded_count: 0,
                duration: 0.0,
                covers: vec![],
                created_at: String::new(),
                updated_at: String::new(),
            },
            entries: tracks
                .into_iter()
                .enumerate()
                .map(|(i, track)| Entry {
                    entry_id: i as i64,
                    added_at: String::new(),
                    track,
                })
                .collect(),
        }
    }

    #[test]
    fn renders_extended_m3u_in_order_without_streaming_songs() {
        let p = playlist(vec![
            track(
                "夜に駆ける",
                Some("YOASOBI"),
                Some("D:/Music/yoasobi.opus"),
                Some(261.4),
            ),
            track("Stream only", Some("X"), None, Some(100.0)),
            track("No artist", None, Some("C:\\a\\b.m4a"), None),
        ]);
        let e = render(&p);
        assert_eq!(e.written, 2);
        assert_eq!(e.left_out, 1);
        assert_eq!(
            e.text,
            "#EXTM3U\r\n#PLAYLIST:Night drive\r\n\
             #EXTINF:261,YOASOBI - 夜に駆ける\r\nD:/Music/yoasobi.opus\r\n\
             #EXTINF:-1,No artist\r\nC:\\a\\b.m4a\r\n"
        );
    }

    #[test]
    fn export_targets_are_checked() {
        let dir = tempfile::tempdir().unwrap();
        let ok = dir.path().join("x.m3u8");
        assert_eq!(check_target(ok.to_str().unwrap()).unwrap(), ok);
        assert!(check_target(dir.path().join("X.M3U").to_str().unwrap()).is_ok());
        assert!(check_target("x.m3u8").is_err());
        assert!(check_target(dir.path().join("x.txt").to_str().unwrap()).is_err());
        assert!(check_target(dir.path().join("x.exe").to_str().unwrap()).is_err());
        assert!(check_target(dir.path().join("missing/x.m3u8").to_str().unwrap()).is_err());
        let folder = dir.path().join("folder.m3u8");
        std::fs::create_dir(&folder).unwrap();
        assert!(check_target(folder.to_str().unwrap()).is_err());
    }

    #[test]
    fn writes_utf8_and_bom_only_for_m3u() {
        let dir = tempfile::tempdir().unwrap();
        let db = murmur_core::Database::open_in_memory().unwrap();
        let a = dir.path().join("a.m3u8");
        let b = dir.path().join("b.m3u");
        write(&db.conn(), &a, "#EXTM3U\r\n", false).unwrap();
        write(&db.conn(), &b, "#EXTM3U\r\n", false).unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), b"#EXTM3U\r\n");
        assert_eq!(std::fs::read(&b).unwrap(), b"\xEF\xBB\xBF#EXTM3U\r\n");
        // Murmur's own export is replaced, leaving no temp file.
        write(&db.conn(), &a, "#EXTM3U\r\nx\r\n", false).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn another_programs_playlist_is_not_replaced_without_asking() {
        let dir = tempfile::tempdir().unwrap();
        let db = murmur_core::Database::open_in_memory().unwrap();
        let theirs = dir.path().join("Gym.m3u");
        std::fs::write(&theirs, b"MusicBee").unwrap();
        let r = write(&db.conn(), &theirs, "#EXTM3U\r\n", false);
        assert!(matches!(
            r,
            Err(murmur_core::files::FileError::NeedsConfirm(_))
        ));
        assert_eq!(std::fs::read(&theirs).unwrap(), b"MusicBee");
    }
}
