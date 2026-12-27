//! Telling when two covers are the same artwork, so Look up doesn't offer
//! a "new" cover that is the one the song already has.
//!
//! Each picture is shrunk to 9×8 gray squares and every square is compared
//! with its right-hand neighbour (a "difference hash"). The same artwork at
//! another size, quality or file type gives (almost) the same 64 bits; a
//! different picture, a different crop or an added logo does not. A wrong
//! "different" only leaves the switch for the user, so the bar is strict.

use image::imageops::FilterType;

/// Largest picture read (bytes).
pub const MAX_PICTURE: usize = 12 * 1024 * 1024;
/// Bits that may differ for two pictures to count as the same.
const MAX_BITS: u32 = 5;
/// How far the width/height ratios may differ (a square cover and a 16:9
/// video thumbnail are never the same).
const MAX_RATIO_GAP: f32 = 0.06;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Print {
    hash: u64,
    ratio: f32,
}

/// The picture's print, or `None` when it can't be read as a picture.
pub fn print(bytes: &[u8]) -> Option<Print> {
    if bytes.is_empty() || bytes.len() > MAX_PICTURE {
        return None;
    }
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    let small = img.resize_exact(9, 8, FilterType::Triangle).to_luma8();
    let mut hash = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            let left = small.get_pixel(x, y).0[0];
            let right = small.get_pixel(x + 1, y).0[0];
            hash = (hash << 1) | u64::from(left > right);
        }
    }
    Some(Print {
        hash,
        ratio: w as f32 / h as f32,
    })
}

/// Whether two prints are the same artwork.
pub fn same(a: Print, b: Print) -> bool {
    let ratio_gap = (a.ratio - b.ratio).abs() / a.ratio.max(b.ratio);
    ratio_gap <= MAX_RATIO_GAP && (a.hash ^ b.hash).count_ones() <= MAX_BITS
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
    use std::io::Cursor;

    /// A picture with some structure: diagonal bands and a block.
    fn art(size: u32, flip: bool) -> RgbImage {
        RgbImage::from_fn(size, size, |x, y| {
            let (fx, fy) = (x as f32 / size as f32, y as f32 / size as f32);
            let band = (((fx + fy) * 4.0) as u32 % 2) as u8;
            let block = fx > 0.6 && fy < 0.4;
            let v = if block { 230 } else { 40 + band * 120 };
            let v = if flip { 255 - v } else { v };
            Rgb([v, v / 2, 255 - v])
        })
    }

    fn encode(img: RgbImage, fmt: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(img)
            .write_to(&mut out, fmt)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn same_art_at_another_size_and_format_is_same() {
        let big = print(&encode(art(600, false), ImageFormat::Png)).unwrap();
        let small = print(&encode(art(250, false), ImageFormat::Jpeg)).unwrap();
        assert!(same(big, small));
    }

    #[test]
    fn different_art_is_not_same() {
        let a = print(&encode(art(300, false), ImageFormat::Png)).unwrap();
        let b = print(&encode(art(300, true), ImageFormat::Png)).unwrap();
        assert!(!same(a, b));
    }

    #[test]
    fn a_wide_thumbnail_is_never_the_square_cover() {
        let square = art(320, false);
        let wide = image::imageops::resize(&square, 320, 180, FilterType::Triangle);
        let a = print(&encode(square, ImageFormat::Png)).unwrap();
        let b = print(&encode(wide, ImageFormat::Png)).unwrap();
        assert!(!same(a, b));
    }

    #[test]
    fn not_a_picture_has_no_print() {
        assert!(print(b"<html>nope</html>").is_none());
        assert!(print(&[]).is_none());
    }
}
