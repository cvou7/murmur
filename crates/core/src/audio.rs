//! A sound's samples, read with ffmpeg, for the modules that listen to it
//! (Find duplicates compares copies; videos lines a video up with its song).

use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use tokio::io::AsyncReadExt;

use crate::process::hide_window;

const TIMEOUT: Duration = Duration::from_secs(90);

/// The first `seconds` of a file's sound as mono samples at `rate`.
pub async fn decode(ffmpeg: &Path, path: &Path, rate: u32, seconds: u32) -> Result<Vec<i16>> {
    // `file:` keeps ffmpeg from reading anything in the name as a protocol.
    let mut input = OsString::from("file:");
    input.push(path);
    let mut cmd = tokio::process::Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-t"])
        .arg(seconds.to_string())
        .arg("-i")
        .arg(input)
        .args(["-map", "0:a:0", "-vn", "-ac", "1", "-ar"])
        .arg(rate.to_string())
        .args(["-f", "s16le", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    hide_window(&mut cmd);
    let mut child = cmd.spawn().context("starting ffmpeg")?;
    let out = child.stdout.take().context("ffmpeg output")?;
    let mut bytes = Vec::new();
    let most = u64::from(rate) * u64::from(seconds + 1) * 2;
    let status = tokio::time::timeout(TIMEOUT, async {
        out.take(most).read_to_end(&mut bytes).await?;
        child.wait().await
    })
    .await
    .context("ffmpeg took too long")??;
    if !status.success() {
        bail!("ffmpeg couldn't read the file's sound");
    }
    Ok(bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect())
}

/// The seek bar's waveform, one method for songs and videos alike: the rate
/// it's decoded at (stereo), and how many values it has.
pub const WAVE_RATE: u32 = 22_050;
pub const PEAKS: usize = 2000;

/// Builds a waveform from stereo frames at [`WAVE_RATE`].
pub struct Shape {
    /// Mean square per 10 ms slice.
    slices: Vec<f32>,
    sum: f64,
    len: u64,
    per: u64,
}

impl Shape {
    pub fn new(rate: u32) -> Shape {
        Shape {
            slices: Vec::new(),
            sum: 0.0,
            len: 0,
            per: (rate as u64 / 100).max(1),
        }
    }

    pub fn push(&mut self, l: f64, r: f64) {
        // Peaks were tried first, but modern masters hit full scale in almost
        // every slice, which drew a solid block. RMS keeps the shape.
        self.sum += (l * l + r * r) / 2.0;
        self.len += 1;
        if self.len == self.per {
            self.slices.push((self.sum / self.per as f64) as f32);
            (self.sum, self.len) = (0.0, 0);
        }
    }

    /// [`PEAKS`] values, 0–255.
    pub fn finish(mut self) -> Vec<u8> {
        if self.len != 0 {
            self.slices.push((self.sum / self.len as f64) as f32);
        }
        regroup(&self.slices, PEAKS)
    }
}

/// Mean squares regrouped into `n` values, each the power of its RMS relative
/// to the loudest.
fn regroup(mean_squares: &[f32], n: usize) -> Vec<u8> {
    if mean_squares.is_empty() {
        return vec![0; n];
    }
    let rms: Vec<f64> = (0..n)
        .map(|i| {
            let len = mean_squares.len();
            let start = (i * len / n).min(len - 1);
            let end = ((i + 1) * len / n).max(start + 1).min(len);
            let part = &mean_squares[start..end];
            (part.iter().map(|v| *v as f64).sum::<f64>() / part.len() as f64).sqrt()
        })
        .collect();
    let max = rms.iter().copied().fold(0f64, f64::max);
    if max <= 0.0 {
        return vec![0; n];
    }
    rms.iter()
        .map(|v| ((v / max).powi(2).clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect()
}

/// A file's waveform, all of it, decoded the way a song's is.
pub async fn waveform(ffmpeg: &Path, path: &Path) -> Result<Vec<u8>> {
    let mut input = OsString::from("file:");
    input.push(path);
    let mut cmd = tokio::process::Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-i"])
        .arg(input)
        .args(["-map", "0:a:0", "-vn", "-ac", "2", "-ar"])
        .arg(WAVE_RATE.to_string())
        .args(["-f", "f32le", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    hide_window(&mut cmd);
    let mut child = cmd.spawn().context("starting ffmpeg")?;
    let mut out = child.stdout.take().context("ffmpeg output")?;
    let status = tokio::time::timeout(TIMEOUT, async {
        let mut shape = Shape::new(WAVE_RATE);
        let mut buf = vec![0u8; 64 * 1024];
        let mut held = 0;
        loop {
            let n = out.read(&mut buf[held..]).await?;
            if n == 0 {
                break;
            }
            held += n;
            let whole = held - held % 8;
            for f in buf[..whole].as_chunks::<8>().0 {
                let l = f32::from_le_bytes([f[0], f[1], f[2], f[3]]);
                let r = f32::from_le_bytes([f[4], f[5], f[6], f[7]]);
                shape.push(l as f64, r as f64);
            }
            buf.copy_within(whole..held, 0);
            held -= whole;
        }
        Ok::<_, std::io::Error>((child.wait().await?, shape))
    })
    .await
    .context("ffmpeg took too long")??;
    let (status, shape) = status;
    if !status.success() {
        bail!("ffmpeg couldn't read the file's sound");
    }
    Ok(shape.finish())
}
