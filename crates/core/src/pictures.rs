//! Pictures the user chooses (a playlist's cover), checked the same way
//! wherever they're kept.

/// Largest picture kept, in bytes.
pub const MAX_PICTURE: usize = 5 * 1024 * 1024;

/// The kind of image these bytes are (by their first bytes, not by what the
/// request claimed), or none when it isn't one a web view shows.
pub fn picture_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else {
        None
    }
}
