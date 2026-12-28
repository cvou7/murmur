//! Measures a sound in one pass: the seek bar's peaks, its loudness, and the
//! low, middle and high envelopes React to music follows. Songs and videos
//! are measured the same way.

use crate::audio::{Centre, Shape, PEAKS};

/// The bass envelope's step, in milliseconds, and its low-pass cutoff in Hz.
pub const BASS_STEP_MS: u32 = 20;
pub const BASS_CUTOFF: f64 = 150.0;
pub const TREBLE_CUTOFF: f64 = 2000.0;
/// Where voices and most instruments sit, in Hz.
pub const MID_BAND: (f64, f64) = (250.0, 2500.0);

/// What decoding a file produced.
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    pub duration: f64,
    pub loudness: Option<f64>,
    pub peaks: Vec<u8>,
    pub bass: Vec<u8>,
    pub treble: Vec<u8>,
    pub mid: Vec<u8>,
    pub tops: Vec<u8>,
    pub heard: Vec<u8>,
}

/// Peaks and BS.1770 loudness from a stream of stereo samples.
pub struct Meter {
    rate: u32,
    frames: u64,
    shape: Shape,
    /// The highest point of each 10 ms slice.
    tops: Vec<f32>,
    top: f64,
    top_len: u64,
    /// The same shape as ears hear it, from the K-weighted sound.
    heard: Shape,
    left: KWeighting,
    right: KWeighting,
    /// Mean square per 100 ms step (both channels summed).
    steps: Vec<f64>,
    step_sum: f64,
    step_len: u64,
    step_frames: u64,
    /// The low end: a 4th-order low-pass on the mono mix, as mean squares per
    /// `BASS_STEP_MS` step.
    bass_centre: Centre,
    top_centre: Centre,
    bass_filter: [LowPass; 2],
    bass_sum: f64,
    bass_len: u64,
    bass_frames: u64,
    /// Frames into the current step of the treble and mids.
    side_len: u64,
    bass_steps: Vec<f32>,
    /// The highs, the same way: a 4th-order high-pass.
    treble_filter: [HighPass; 2],
    treble_sum: f64,
    treble_steps: Vec<f32>,
    /// The mids: a high-pass into a low-pass, each 4th-order.
    mid_high_pass: [HighPass; 2],
    mid_low_pass: [LowPass; 2],
    mid_sum: f64,
    mid_steps: Vec<f32>,
}

impl Meter {
    pub fn new(rate: u32) -> Meter {
        Meter {
            rate,
            frames: 0,
            shape: Shape::new(rate),
            tops: Vec::new(),
            top: 0.0,
            top_len: 0,
            heard: Shape::new(rate),
            left: KWeighting::new(rate as f64),
            right: KWeighting::new(rate as f64),
            steps: Vec::new(),
            step_sum: 0.0,
            step_len: 0,
            step_frames: (rate as u64 / 10).max(1),
            bass_centre: Centre::new(rate),
            top_centre: Centre::new(rate),
            bass_filter: [
                LowPass::new(rate as f64, BASS_CUTOFF),
                LowPass::new(rate as f64, BASS_CUTOFF),
            ],
            bass_sum: 0.0,
            bass_len: 0,
            side_len: 0,
            bass_frames: (rate as u64 * BASS_STEP_MS as u64 / 1000).max(1),
            bass_steps: Vec::new(),
            treble_filter: [
                HighPass::new(rate as f64, TREBLE_CUTOFF),
                HighPass::new(rate as f64, TREBLE_CUTOFF),
            ],
            treble_sum: 0.0,
            treble_steps: Vec::new(),
            mid_high_pass: [
                HighPass::new(rate as f64, MID_BAND.0),
                HighPass::new(rate as f64, MID_BAND.0),
            ],
            mid_low_pass: [
                LowPass::new(rate as f64, MID_BAND.1),
                LowPass::new(rate as f64, MID_BAND.1),
            ],
            mid_sum: 0.0,
            mid_steps: Vec::new(),
        }
    }

    /// The rate it was made for.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Stereo frames pushed so far.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn push(&mut self, l: f64, r: f64) {
        self.frames += 1;
        self.shape.push(l, r);
        // A low-pass lets an offset straight through, so it's taken out first.
        let mono = (l + r) / 2.0;
        let mut centre = std::mem::take(&mut self.bass_centre);
        centre.push(mono, mono, |v, _| self.add_bass(v));
        self.bass_centre = centre;
        // The highest points would count an offset too.
        let mut centre = std::mem::take(&mut self.top_centre);
        centre.push(l, r, |l, r| self.add_top(l, r));
        self.top_centre = centre;
        let first = self.treble_filter[0].process((l + r) / 2.0);
        let high = self.treble_filter[1].process(first);
        self.treble_sum += high * high;
        let first = self.mid_high_pass[0].process((l + r) / 2.0);
        let above = self.mid_high_pass[1].process(first);
        let first = self.mid_low_pass[0].process(above);
        let mid = self.mid_low_pass[1].process(first);
        self.mid_sum += mid * mid;
        self.side_len += 1;
        if self.side_len == self.bass_frames {
            self.side_len = 0;
            self.treble_steps
                .push((self.treble_sum / self.bass_frames as f64) as f32);
            self.treble_sum = 0.0;
            self.mid_steps
                .push((self.mid_sum / self.bass_frames as f64) as f32);
            self.mid_sum = 0.0;
        }
        let kl = self.left.process(l);
        let kr = self.right.process(r);
        self.heard.push(kl, kr);
        self.step_sum += kl * kl + kr * kr;
        self.step_len += 1;
        if self.step_len == self.step_frames {
            self.steps.push(self.step_sum / self.step_len as f64);
            self.step_sum = 0.0;
            self.step_len = 0;
        }
    }

    fn add_top(&mut self, l: f64, r: f64) {
        self.top = self.top.max(l.abs()).max(r.abs());
        self.top_len += 1;
        if self.top_len == (self.rate as u64 / 100).max(1) {
            self.tops.push(self.top as f32);
            (self.top, self.top_len) = (0.0, 0);
        }
    }

    fn add_bass(&mut self, v: f64) {
        let first = self.bass_filter[0].process(v);
        let low = self.bass_filter[1].process(first);
        self.bass_sum += low * low;
        self.bass_len += 1;
        if self.bass_len == self.bass_frames {
            self.bass_steps
                .push((self.bass_sum / self.bass_len as f64) as f32);
            self.bass_sum = 0.0;
            self.bass_len = 0;
        }
    }

    pub fn finish(mut self) -> Analysis {
        let mut centre = std::mem::take(&mut self.bass_centre);
        centre.flush(|v, _| self.add_bass(v));
        let mut centre = std::mem::take(&mut self.top_centre);
        centre.flush(|l, r| self.add_top(l, r));
        if self.top_len != 0 {
            self.tops.push(self.top as f32);
        }
        Analysis {
            duration: self.frames as f64 / self.rate as f64,
            loudness: integrated(&self.steps),
            peaks: self.shape.finish(),
            bass: bass_levels(&self.bass_steps),
            treble: bass_levels(&self.treble_steps),
            mid: bass_levels(&self.mid_steps),
            tops: top_levels(&self.tops, PEAKS),
            heard: self.heard.finish(),
        }
    }
}

/// The highest points as `n` values, 0-255 relative to the tallest. Each is the
/// average of its slices' own: the very highest of a loud master is full scale
/// nearly everywhere, which would draw a solid block.
fn top_levels(tops: &[f32], n: usize) -> Vec<u8> {
    if tops.is_empty() {
        return vec![0; n];
    }
    let len = tops.len();
    let values: Vec<f64> = (0..n)
        .map(|i| {
            let start = (i * len / n).min(len - 1);
            let end = ((i + 1) * len / n).max(start + 1).min(len);
            let part = &tops[start..end];
            part.iter().map(|v| *v as f64).sum::<f64>() / part.len() as f64
        })
        .collect();
    let max = values.iter().copied().fold(0f64, f64::max);
    if max <= 0.0 {
        return vec![0; n];
    }
    values
        .iter()
        .map(|v| (v / max * 255.0).round() as u8)
        .collect()
}

/// The bass steps' RMS, relative to the loudest, 0-255.
fn bass_levels(mean_squares: &[f32]) -> Vec<u8> {
    let rms: Vec<f64> = mean_squares.iter().map(|v| (*v as f64).sqrt()).collect();
    let max = rms.iter().copied().fold(0f64, f64::max);
    if max <= 0.0 {
        return Vec::new();
    }
    rms.iter()
        .map(|v| (v / max * 255.0).round().clamp(0.0, 255.0) as u8)
        .collect()
}

/// A second-order Butterworth low-pass (RBJ cookbook), two in a row for 24 dB per octave.
struct LowPass {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl LowPass {
    fn new(rate: f64, cutoff: f64) -> LowPass {
        use std::f64::consts::{FRAC_1_SQRT_2, PI};
        let w = 2.0 * PI * cutoff / rate;
        let alpha = w.sin() / (2.0 * FRAC_1_SQRT_2);
        let c = w.cos();
        let a0 = 1.0 + alpha;
        LowPass {
            b: [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// A second-order Butterworth high-pass (RBJ cookbook).
struct HighPass {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl HighPass {
    fn new(rate: f64, cutoff: f64) -> HighPass {
        use std::f64::consts::{FRAC_1_SQRT_2, PI};
        let w = 2.0 * PI * cutoff / rate;
        let alpha = w.sin() / (2.0 * FRAC_1_SQRT_2);
        let c = w.cos();
        let a0 = 1.0 + alpha;
        HighPass {
            b: [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Gated integrated loudness from 100 ms mean squares: 400 ms blocks with
/// 75% overlap, an absolute gate at -70 LUFS and a relative gate 10 LU below
/// the absolute-gated level.
fn integrated(steps: &[f64]) -> Option<f64> {
    let lufs = |z: f64| -0.691 + 10.0 * z.log10();
    let blocks: Vec<f64> = steps
        .windows(4)
        .map(|w| w.iter().sum::<f64>() / 4.0)
        .collect();
    let above = |gate: f64| -> Vec<f64> {
        blocks
            .iter()
            .copied()
            .filter(|z| *z > 0.0 && lufs(*z) > gate)
            .collect()
    };
    let abs = above(-70.0);
    if abs.is_empty() {
        return None;
    }
    let rel_gate = lufs(abs.iter().sum::<f64>() / abs.len() as f64) - 10.0;
    let rel = above(rel_gate.max(-70.0));
    if rel.is_empty() {
        return None;
    }
    Some(lufs(rel.iter().sum::<f64>() / rel.len() as f64))
}

/// BS.1770's K-weighting: a high-shelf "head" filter then a high-pass,
/// with coefficients derived for any sample rate (as libebur128 does).
struct KWeighting {
    a: [[f64; 3]; 2],
    b: [[f64; 3]; 2],
    z: [[f64; 2]; 2],
}

impl KWeighting {
    fn new(rate: f64) -> KWeighting {
        use std::f64::consts::PI;
        let f0 = 1_681.974_450_955_533;
        let g = 3.999_843_853_973_347;
        let q = 0.707_175_236_955_419_6;
        let k = (PI * f0 / rate).tan();
        let vh = 10f64.powf(g / 20.0);
        let vb = vh.powf(0.499_666_774_154_541_6);
        let a0 = 1.0 + k / q + k * k;
        let b1 = [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
        ];
        let a1 = [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];

        let f0 = 38.135_470_876_024_44;
        let q = 0.500_327_037_323_877_3;
        let k = (PI * f0 / rate).tan();
        let d = 1.0 + k / q + k * k;
        let b2 = [1.0, -2.0, 1.0];
        let a2 = [1.0, 2.0 * (k * k - 1.0) / d, (1.0 - k / q + k * k) / d];
        KWeighting {
            a: [a1, a2],
            b: [b1, b2],
            z: [[0.0; 2]; 2],
        }
    }

    fn process(&mut self, mut x: f64) -> f64 {
        for s in 0..2 {
            let (b, a, z) = (self.b[s], self.a[s], &mut self.z[s]);
            // Transposed direct form II.
            let y = b[0] * x + z[0];
            z[0] = b[1] * x - a[1] * y + z[1];
            z[1] = b[2] * x - a[2] * y;
            x = y;
        }
        x
    }
}
