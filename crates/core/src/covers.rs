//! Cover art embedded in a track's file.

use std::path::Path;

use lofty::picture::{MimeType, PictureType};
use lofty::prelude::*;

pub struct Cover {
    pub mime: String,
    pub data: Vec<u8>,
}

/// The file's front cover, or its first picture when none is marked as the
/// front cover. `None` when the file has no pictures or can't be read.
pub fn read(path: &Path) -> Option<Cover> {
    // Go by the file's content, not its extension.
    let file = match read_tags(path) {
        Ok(f) => f,
        Err(e) => {
            tracing::debug!(path = %path.display(), "no cover: {e}");
            return None;
        }
    };
    let pictures: Vec<_> = file.tags().iter().flat_map(|t| t.pictures()).collect();
    let pic = pictures
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures.first())?;
    let mime = match pic.mime_type() {
        Some(MimeType::Unknown(m)) if !m.is_empty() => m.clone(),
        Some(MimeType::Unknown(_)) | None => sniff(pic.data()).to_string(),
        Some(m) => m.as_str().to_string(),
    };
    Some(Cover {
        mime,
        data: pic.data().to_vec(),
    })
}

fn read_tags(path: &Path) -> Result<lofty::file::TaggedFile, Box<dyn std::error::Error>> {
    Ok(crate::tags::open_to_read(path)?)
}

fn sniff(data: &[u8]) -> &'static str {
    match data {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, ..] => "image/jpeg",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_unreadable_file_has_no_cover() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read(&dir.path().join("nope.mp3")).is_none());
        let junk = dir.path().join("junk.mp3");
        std::fs::write(&junk, b"not audio").unwrap();
        assert!(read(&junk).is_none());
    }

    #[test]
    fn sniffs_common_image_types() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF]), "image/jpeg");
        assert_eq!(sniff(b"\x89PNG\r\n"), "image/png");
    }
}
