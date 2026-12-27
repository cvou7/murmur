//! Telling whether two files hold the same recording, by its sound.
//!
//! Each file gets a Chromaprint fingerprint (what AcoustID uses): a number
//! about every eighth of a second for which notes ring in the first two
//! minutes. The same recording gives nearly the same numbers whatever the
//! format, bitrate or volume; a remix, a live take or a sped-up edit doesn't.
//! Everything happens on this computer, and files are only read.

use std::path::Path;

use anyhow::{Context, Result};
use murmur_core::audio;
use rusty_chromaprint::{Configuration, Fingerprinter};

/// Chromaprint's own rate; ffmpeg converts to it.
const RATE: u32 = 11_025;
/// Seconds listened to, as AcoustID does.
const LISTEN: u32 = 120;
/// Numbers per second of sound.
#[cfg(test)]
const PER_SECOND: f64 = RATE as f64 * 3.0 / 4096.0;
/// How far one copy's start may be from the other's: silence, a logo sound.
const SHIFT: usize = 50;
/// The least the two must overlap to say anything: about ten seconds.
const OVERLAP: usize = 80;

/// Share of bits that differ. The same recording, encoded twice, stays far
/// below `SAME`; unrelated music sits near a half.
pub const SAME: f64 = 0.15;
pub const DIFFERENT: f64 = 0.30;

/// The fingerprint of a file's sound. Empty when there's too little in it to
/// compare (very short, or near silent).
pub async fn listen(ffmpeg: &Path, path: &Path) -> Result<Vec<u32>> {
    let samples = audio::decode(ffmpeg, path, RATE, LISTEN).await?;
    tokio::task::spawn_blocking(move || print(&samples))
        .await
        .context("fingerprinting")?
}

/// The fingerprint of mono sound at [`RATE`].
pub fn print(samples: &[i16]) -> Result<Vec<u32>> {
    let mut p = Fingerprinter::new(&Configuration::preset_test2());
    p.start(RATE, 1)
        .map_err(|e| anyhow::anyhow!("fingerprinting: {e:?}"))?;
    p.consume(samples);
    p.finish();
    let v = p.fingerprint().to_vec();
    // Silence or one held note is the same few numbers over and over, and
    // would match any other silence.
    let kinds: std::collections::HashSet<&u32> = v.iter().collect();
    Ok(if v.len() < OVERLAP || kinds.len() * 5 < v.len() {
        Vec::new()
    } else {
        v
    })
}

/// Share of differing bits over the overlap at one shift, looking at every
/// `step`th number.
fn at_shift(a: &[u32], b: &[u32], step: usize) -> f64 {
    let n = a.len().min(b.len());
    let (mut bits, mut seen) = (0u32, 0u32);
    let mut i = 0;
    while i < n {
        bits += (a[i] ^ b[i]).count_ones();
        seen += 32;
        i += step;
    }
    f64::from(bits) / f64::from(seen.max(1))
}

fn best(a: &[u32], b: &[u32], step: usize) -> Option<f64> {
    // Most of the shorter one has to be in the overlap.
    let need = OVERLAP.max(a.len().min(b.len()) * 3 / 5);
    let mut best: Option<f64> = None;
    let mut try_at = |a: &[u32], b: &[u32]| {
        if a.len().min(b.len()) >= need {
            let e = at_shift(a, b, step);
            if best.is_none_or(|x| e < x) {
                best = Some(e);
            }
        }
    };
    for s in 0..=SHIFT {
        if s < a.len() {
            try_at(&a[s..], b);
        }
        if s > 0 && s < b.len() {
            try_at(a, &b[s..]);
        }
    }
    best
}

/// How much two fingerprints differ at the best alignment, 0 to 1. `None`
/// when there's too little to compare.
pub fn difference(a: &[u32], b: &[u32]) -> Option<f64> {
    best(a, b, 1)
}

/// Whether the two are the same recording, quickly ruling out most pairs.
pub fn same(a: &[u32], b: &[u32]) -> bool {
    best(a, b, 8).is_some_and(|e| e < SAME * 1.8) && difference(a, b).is_some_and(|e| e <= SAME)
}

pub fn to_bytes(print: &[u32]) -> Vec<u8> {
    print.iter().flat_map(|n| n.to_le_bytes()).collect()
}

pub fn from_bytes(b: &[u8]) -> Vec<u32> {
    b.as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A made-up tune: a chord every half second, from a seeded random walk.
    pub(crate) fn tune(seed: u64, secs: usize, speed: f64) -> Vec<i16> {
        let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut rnd = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let step = (f64::from(RATE) * 0.5 / speed) as usize;
        let total = secs * RATE as usize;
        let mut out = Vec::with_capacity(total);
        let mut chord = [0.0f64; 3];
        for i in 0..total {
            if i % step == 0 {
                for c in &mut chord {
                    *c = 220.0 * 2f64.powf((rnd() % 24) as f64 / 12.0) * speed;
                }
            }
            let t = i as f64 / f64::from(RATE);
            let v: f64 = chord
                .iter()
                .map(|f| (t * f * std::f64::consts::TAU).sin())
                .sum();
            out.push((v * 6000.0) as i16);
        }
        out
    }

    #[test]
    fn the_same_tune_quieter_noisier_and_later_is_the_same() {
        let a = tune(1, 60, 1.0);
        let mut b = vec![0i16; RATE as usize * 2];
        b.extend(
            a.iter()
                .enumerate()
                .map(|(i, s)| s / 2 + ((i * 7919) % 301) as i16 - 150),
        );
        let (pa, pb) = (print(&a).unwrap(), print(&b).unwrap());
        assert!(same(&pa, &pb), "{:?}", difference(&pa, &pb));
        assert!((pa.len() as f64 / 60.0 - PER_SECOND).abs() < 1.0);
    }

    #[test]
    fn another_tune_or_speed_is_not() {
        let a = print(&tune(1, 60, 1.0)).unwrap();
        for b in [tune(2, 60, 1.0), tune(1, 60, 1.2)] {
            let b = print(&b).unwrap();
            assert!(!same(&a, &b));
            assert!(difference(&a, &b).unwrap() > DIFFERENT);
        }
    }

    #[test]
    fn silence_and_short_clips_say_nothing() {
        assert!(print(&vec![0; RATE as usize * 60]).unwrap().is_empty());
        assert!(print(&tune(1, 5, 1.0)).unwrap().is_empty());
        assert_eq!(difference(&[], &[]), None);
        assert_eq!(from_bytes(&to_bytes(&[1, u32::MAX])), vec![1, u32::MAX]);
    }
}
