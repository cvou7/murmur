//! Where a video's soundtrack has the song in it.
//!
//! A music video often has an intro, talking in the middle or a cut verse,
//! so one offset isn't enough. Each few seconds of the song are looked for in
//! the video's sound (Chromaprint fingerprints), and only stretches that are
//! clearly there count. The rest is left out: nothing is assumed.

use anyhow::Result;
use rusty_chromaprint::{Configuration, Fingerprinter};
use serde::{Deserialize, Serialize};

/// Chromaprint's own rate.
pub const RATE: u32 = 11_025;
/// Numbers compared at once: about ten seconds.
const WINDOW: usize = 80;
/// How far the window moves each time: about two seconds.
const STEP: usize = 16;
/// The share of differing bits below which a stretch is the same sound.
/// Unrelated music sits near a half.
const SAME: f64 = 0.2;
/// What moving to another offset costs, so a repeated chorus doesn't send
/// the picture to the other one.
const JUMP: f64 = 0.08;
/// Windows in a row that must agree before a stretch counts.
const AGREE: usize = 3;

/// A stretch of the song that's in the video: from `from` to `to` seconds of
/// the song, the video is at the song's time plus `shift`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub from: f64,
    pub to: f64,
    pub shift: f64,
}

pub fn print(samples: &[i16]) -> Result<Vec<u32>> {
    let mut p = Fingerprinter::new(&Configuration::preset_test2());
    p.start(RATE, 1)
        .map_err(|e| anyhow::anyhow!("fingerprinting: {e:?}"))?;
    p.consume(samples);
    p.finish();
    Ok(p.fingerprint().to_vec())
}

/// Silence or a held note: the same few numbers, which match anywhere.
fn says_little(w: &[u32]) -> bool {
    let kinds: std::collections::HashSet<&u32> = w.iter().collect();
    kinds.len() * 5 < w.len()
}

fn differ(a: &[u32], b: &[u32]) -> f64 {
    let bits: u32 = a.iter().zip(b).map(|(x, y)| (x ^ y).count_ones()).sum();
    f64::from(bits) / (32.0 * a.len() as f64)
}

/// The stretches of `song` found in `video`, in the song's order.
pub fn align(song: &[u32], video: &[u32]) -> Vec<Segment> {
    if song.len() < WINDOW || video.len() < WINDOW {
        return Vec::new();
    }
    let starts: Vec<usize> = (0..=song.len() - WINDOW).step_by(STEP).collect();
    // An offset is where in the video the song's first number falls.
    let lowest = -((song.len() - WINDOW) as isize);
    let states = video.len() - WINDOW + song.len() - WINDOW + 1;
    let errors = |i: usize, state: usize| -> f64 {
        let at = i as isize + lowest + state as isize;
        match usize::try_from(at) {
            Ok(at) if at + WINDOW <= video.len() => {
                differ(&song[i..i + WINDOW], &video[at..at + WINDOW])
            }
            _ => 0.5,
        }
    };
    // The path of offsets with the least difference and fewest moves.
    let mut cost = vec![0.0f64; states];
    let mut came: Vec<(Vec<bool>, usize)> = Vec::with_capacity(starts.len());
    for (n, &i) in starts.iter().enumerate() {
        let best = (0..states)
            .min_by(|a, b| cost[*a].total_cmp(&cost[*b]))
            .unwrap_or(0);
        let jump = cost[best] + if n == 0 { 0.0 } else { JUMP };
        let mut jumped = vec![false; states];
        for s in 0..states {
            if jump < cost[s] {
                cost[s] = jump;
                jumped[s] = true;
            }
            cost[s] += errors(i, s);
        }
        came.push((jumped, best));
    }
    let mut state = (0..states)
        .min_by(|a, b| cost[*a].total_cmp(&cost[*b]))
        .unwrap_or(0);
    let mut path = vec![0; starts.len()];
    for n in (0..starts.len()).rev() {
        path[n] = state;
        if came[n].0[state] {
            state = came[n].1;
        }
    }
    let good: Vec<Option<isize>> = starts
        .iter()
        .zip(&path)
        .map(|(&i, &s)| {
            (errors(i, s) <= SAME && !says_little(&song[i..i + WINDOW]))
                .then_some(lowest + s as isize)
        })
        .collect();
    let second = f64::from(Configuration::preset_test2().item_duration_in_seconds());
    let mut out: Vec<Segment> = Vec::new();
    let mut n = 0;
    while n < good.len() {
        let Some(offset) = good[n] else {
            n += 1;
            continue;
        };
        let mut end = n + 1;
        while end < good.len() && good[end].is_some_and(|o| (o - offset).abs() <= 1) {
            end += 1;
        }
        if end - n >= AGREE {
            // Half a window in from each end, where the windows are surest,
            // except at the song's own start and end.
            let from = if n == 0 {
                0
            } else {
                starts[n] + WINDOW / 2 - STEP / 2
            };
            let to = if end == good.len() {
                song.len() + WINDOW
            } else {
                starts[end - 1] + WINDOW / 2 + STEP / 2
            };
            let seg = Segment {
                from: (from as f64 * second).max(out.last().map_or(0.0, |s| s.to)),
                to: to as f64 * second,
                shift: offset as f64 * second,
            };
            if seg.to > seg.from {
                out.push(seg);
            }
        }
        n = end;
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A made-up tune: a chord every half second, from a seeded random walk.
    pub(crate) fn tune(seed: u64, secs: usize) -> Vec<i16> {
        let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut rnd = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let step = RATE as usize / 2;
        let mut chord = [0.0f64; 3];
        (0..secs * RATE as usize)
            .map(|i| {
                if i % step == 0 {
                    for c in &mut chord {
                        *c = 220.0 * 2f64.powf((rnd() % 24) as f64 / 12.0);
                    }
                }
                let t = i as f64 / f64::from(RATE);
                let v: f64 = chord
                    .iter()
                    .map(|f| (t * f * std::f64::consts::TAU).sin())
                    .sum();
                (v * 6000.0) as i16
            })
            .collect()
    }

    fn shift_at(s: &[Segment], t: f64) -> Option<f64> {
        s.iter().find(|s| t >= s.from && t < s.to).map(|s| s.shift)
    }

    #[test]
    fn an_intro_and_a_skit_are_stepped_over() {
        let song = tune(1, 90);
        let at = |secs: usize| secs * RATE as usize;
        // Eight seconds of intro, half the song, six seconds of talking, the rest.
        let video: Vec<i16> = [
            tune(2, 8),
            song[..at(45)].to_vec(),
            tune(3, 6),
            song[at(45)..].to_vec(),
        ]
        .concat();
        let found = align(&print(&song).unwrap(), &print(&video).unwrap());
        for t in [2.0, 20.0, 35.0] {
            let s = shift_at(&found, t).expect("first half");
            assert!((s - 8.0).abs() < 0.2, "{t}: {found:?}");
        }
        for t in [55.0, 70.0, 85.0] {
            let s = shift_at(&found, t).expect("second half");
            assert!((s - 14.0).abs() < 0.2, "{t}: {found:?}");
        }
    }

    #[test]
    fn another_song_matches_nowhere() {
        let found = align(&print(&tune(1, 60)).unwrap(), &print(&tune(4, 70)).unwrap());
        assert_eq!(found, []);
        assert_eq!(align(&[], &[]), []);
    }
}
