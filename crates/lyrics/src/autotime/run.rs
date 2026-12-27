//! One song: decode it, take the singing out, hear its letters. Everything
//! happens on this PC, on a thread of its own, and can be stopped between
//! pieces.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use anyhow::{anyhow, bail, Context, Result};
use ort::ep::CPU;
use ort::session::Session;
use ort::value::Tensor;
use realfft::num_complex::Complex;
use realfft::RealFftPlanner;

use super::align::{Hearing, Listener, Vocabulary};
use super::files::{Files, HEARING, JAPANESE, LETTERS, LIBRARY, RUSSIAN, VOICE};

const RATE: usize = 44_100;
const HEARD_RATE: usize = 16_000;
/// The longest song it takes.
const MAX_SECONDS: usize = 20 * 60;
/// How much of the progress bar taking the singing out fills.
const SPLIT_SHARE: f32 = 0.7;

/// How a run is going, and whether it should go on.
pub struct Watch<'a> {
    pub stop: &'a AtomicBool,
    pub progress: &'a (dyn Fn(f32) + Sync),
}

impl Watch<'_> {
    fn at(&self, done: f32) -> Result<()> {
        if self.stop.load(Ordering::Relaxed) {
            bail!("stopped");
        }
        (self.progress)(done);
        Ok(())
    }
}

/// When each line is sung, in seconds; `None` where it isn't sure.
pub fn time_lines(
    files: &Files,
    ffmpeg: &Path,
    song: &Path,
    lines: &[&str],
    watch: &Watch<'_>,
) -> Result<Vec<Option<f64>>> {
    let path = |name: &str| files.path(name).context("nowhere to keep the files");
    let hearing = Hearing::of(lines);
    let listener = listener(files, hearing, lines)?;
    if !listener.anything_to_find() {
        bail!("these lyrics have no words it can listen for");
    }
    // Lines the language's own model can't look for (English ones in a
    // Japanese song) go to the general model, if it's here too.
    let others: Vec<bool> = listener
        .looks_for()
        .zip(lines)
        .map(|(looked, line)| !looked && line.chars().any(char::is_alphabetic))
        .collect();
    let second =
        hearing != Hearing::General && others.contains(&true) && files.installed(Hearing::General);
    watch.at(0.0)?;
    load_runtime(&path(LIBRARY)?)?;
    let stereo = decode(ffmpeg, song)?;
    let voice = take_voice(&path(VOICE)?, &stereo, watch)?;
    drop(stereo);
    let voice = slow_down(ffmpeg, voice)?;
    let mut starts = listen(files, hearing, listener, &voice, watch)?;
    if second {
        let general = self::listener(files, Hearing::General, lines)?;
        if general.anything_to_find() {
            let more = listen(files, Hearing::General, general, &voice, watch)?;
            fill(&mut starts, &more, &others);
        }
    }
    Ok(starts)
}

fn listener(files: &Files, hearing: Hearing, lines: &[&str]) -> Result<Listener> {
    Ok(match hearing {
        Hearing::Japanese => Listener::japanese(lines),
        Hearing::Russian => Listener::russian(lines),
        Hearing::General => {
            let letters = files.path(LETTERS).context("nowhere to keep the files")?;
            let letters = std::fs::read_to_string(letters)?;
            let vocabulary =
                Vocabulary::parse(&letters).context("the list of letters is broken")?;
            Listener::general(&vocabulary, lines)
        }
    })
}

/// One model's times for the lines, in seconds.
fn listen(
    files: &Files,
    hearing: Hearing,
    mut listener: Listener,
    voice: &[f32],
    watch: &Watch<'_>,
) -> Result<Vec<Option<f64>>> {
    let name = match hearing {
        Hearing::Japanese => JAPANESE,
        Hearing::Russian => RUSSIAN,
        Hearing::General => HEARING,
    };
    let model = files.path(name).context("nowhere to keep the files")?;
    let moments = hear(&model, hearing, voice, &mut listener, watch)?;
    let per_second = moments as f64 / (voice.len() as f64 / HEARD_RATE as f64);
    let starts = listener.line_starts(per_second).map_err(|e| anyhow!(e))?;
    Ok(starts
        .into_iter()
        .map(|s| s.map(|m| (m as f64 / per_second * 100.0).round() / 100.0))
        .collect())
}

/// Takes a second model's times for the lines in `wanted`, where they fall
/// between the times already there.
fn fill(starts: &mut [Option<f64>], more: &[Option<f64>], wanted: &[bool]) {
    for i in 0..starts.len() {
        let Some(time) = more[i].filter(|_| wanted[i] && starts[i].is_none()) else {
            continue;
        };
        let before = starts[..i].iter().rev().find_map(|t| *t);
        let after = starts[i + 1..].iter().find_map(|t| *t);
        if before.is_none_or(|b| b < time) && after.is_none_or(|a| time < a) {
            starts[i] = Some(time);
        }
    }
}

/// ONNX Runtime is loaded once, from the downloaded file.
fn load_runtime(library: &Path) -> Result<()> {
    static LOADED: OnceLock<Result<(), String>> = OnceLock::new();
    LOADED
        .get_or_init(|| {
            ort::init_from(library)
                .map(|b| {
                    b.commit();
                })
                .map_err(|e| e.to_string())
        })
        .clone()
        .map_err(|e| anyhow!("couldn't load ONNX Runtime: {e}"))
}

fn model(path: &Path) -> Result<Session> {
    // One core is left for playing and the app. Without the memory arena it
    // peaks near 1.6 GB rather than 3.
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let ort = |e: ort::Error| anyhow!("couldn't load a model: {e}");
    Session::builder()
        .map_err(ort)?
        .with_intra_threads((cores - 1).max(1))
        .map_err(|e| anyhow!("{e}"))?
        .with_memory_pattern(false)
        .map_err(|e| anyhow!("{e}"))?
        .with_execution_providers([CPU::default().with_arena_allocator(false).build()])
        .map_err(|e| anyhow!("{e}"))?
        .commit_from_file(path)
        .map_err(ort)
}

fn hidden(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // no console window
    }
    command
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect()
}

/// The song as stereo samples at 44.1 kHz, left and right in turn.
fn decode(ffmpeg: &Path, song: &Path) -> Result<Vec<f32>> {
    // Read through `file:` so a name can't be taken for anything else.
    let mut input = std::ffi::OsString::from("file:");
    input.push(song);
    let mut child = hidden(ffmpeg)
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(input)
        .args(["-map", "0:a:0", "-f", "f32le", "-ac", "2", "-ar"])
        .arg(RATE.to_string())
        .arg("-")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("couldn't run ffmpeg")?;
    let most = (MAX_SECONDS * RATE * 2 * 4) as u64;
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .context("no output from ffmpeg")?
        .take(most + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > most {
        let _ = child.kill();
        let _ = child.wait();
        bail!("this recording is too long (over 20 minutes)");
    }
    if !child.wait()?.success() || bytes.len() < RATE * 8 {
        bail!("ffmpeg couldn't read this song");
    }
    Ok(floats(&bytes))
}

/// Mono 44.1 kHz down to the 16 kHz the letters are heard at.
fn slow_down(ffmpeg: &Path, voice: Vec<f32>) -> Result<Vec<f32>> {
    let mut child = hidden(ffmpeg)
        .args(["-v", "error", "-f", "f32le", "-ac", "1", "-ar"])
        .arg(RATE.to_string())
        .args(["-i", "pipe:0", "-f", "f32le", "-ac", "1", "-ar"])
        .arg(HEARD_RATE.to_string())
        .arg("pipe:1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("couldn't run ffmpeg")?;
    let mut to = child.stdin.take().context("no input to ffmpeg")?;
    let write = std::thread::spawn(move || {
        let bytes: Vec<u8> = voice.iter().flat_map(|s| s.to_le_bytes()).collect();
        to.write_all(&bytes)
    });
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .context("no output from ffmpeg")?
        .read_to_end(&mut bytes)?;
    write
        .join()
        .map_err(|_| anyhow!("ffmpeg's input broke off"))??;
    if !child.wait()?.success() {
        bail!("ffmpeg couldn't resample the singing");
    }
    Ok(floats(&bytes))
}

// The voice model's sizes: a window of 6144 samples every 1024, 256 windows
// at a time, the lowest 3072 frequencies of each.
const WINDOW: usize = 6144;
const HOP: usize = 1024;
const BINS: usize = 3072;
const FRAMES: usize = 256;
const CHUNK: usize = HOP * (FRAMES - 1);
/// Cut off each end of a chunk: the model is poor there.
const EDGE: usize = WINDOW / 2;
const KEPT: usize = CHUNK - 2 * EDGE;

/// The singing alone, mono, from the interleaved stereo song.
fn take_voice(path: &Path, stereo: &[f32], watch: &Watch<'_>) -> Result<Vec<f32>> {
    let mut session = model(path)?;
    let samples = stereo.len() / 2;
    let mut fft = RealFftPlanner::<f32>::new();
    let (forward, back) = (fft.plan_fft_forward(WINDOW), fft.plan_fft_inverse(WINDOW));
    let window: Vec<f32> = (0..WINDOW)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WINDOW as f32).cos())
        .collect();
    let mut voice = vec![0.0f32; samples];
    let mut spectrum = vec![Complex::new(0.0f32, 0.0); WINDOW / 2 + 1];
    let mut piece = vec![0.0f32; WINDOW];
    let mut start = 0;
    while start < samples {
        watch.at(SPLIT_SHARE * start as f32 / samples as f32)?;
        // [left real, left imaginary, right real, right imaginary] × bins × frames.
        let mut input = vec![0.0f32; 4 * BINS * FRAMES];
        for channel in 0..2 {
            // The chunk starts `EDGE` before what's kept; silence beyond the song.
            let mut chunk = vec![0.0f32; CHUNK];
            for (i, c) in chunk.iter_mut().enumerate() {
                if let Some(at) = (start + i).checked_sub(EDGE).filter(|at| *at < samples) {
                    *c = stereo[2 * at + channel];
                }
            }
            let padded = reflect(&chunk, WINDOW / 2);
            for frame in 0..FRAMES {
                for (i, p) in piece.iter_mut().enumerate() {
                    *p = padded[frame * HOP + i] * window[i];
                }
                forward
                    .process(&mut piece, &mut spectrum)
                    .map_err(|e| anyhow!("{e}"))?;
                // The lowest three frequencies are left out, as in training.
                for (bin, value) in spectrum.iter().enumerate().take(BINS).skip(3) {
                    let at = bin * FRAMES + frame;
                    input[2 * channel * BINS * FRAMES + at] = value.re;
                    input[(2 * channel + 1) * BINS * FRAMES + at] = value.im;
                }
            }
        }
        let tensor = Tensor::from_array(([1usize, 4, BINS, FRAMES], input))?;
        let outputs = session.run(ort::inputs!["input" => tensor])?;
        let (_, out) = outputs[0].try_extract_tensor::<f32>()?;
        if out.len() != 4 * BINS * FRAMES {
            bail!("the voice model answered in an unexpected shape");
        }
        // Back to sound, both channels averaged.
        let mut sum = vec![0.0f32; CHUNK + WINDOW];
        let mut weight = vec![0.0f32; CHUNK + WINDOW];
        for frame in 0..FRAMES {
            for channel in 0..2 {
                spectrum.fill(Complex::new(0.0, 0.0));
                for (bin, s) in spectrum.iter_mut().enumerate().take(BINS) {
                    let at = bin * FRAMES + frame;
                    s.re = out[2 * channel * BINS * FRAMES + at];
                    s.im = out[(2 * channel + 1) * BINS * FRAMES + at];
                }
                // A real signal has no imaginary part at frequency zero.
                spectrum[0].im = 0.0;
                back.process(&mut spectrum, &mut piece)
                    .map_err(|e| anyhow!("{e}"))?;
                for i in 0..WINDOW {
                    sum[frame * HOP + i] += 0.5 * piece[i] / WINDOW as f32 * window[i];
                }
            }
            for i in 0..WINDOW {
                weight[frame * HOP + i] += window[i] * window[i];
            }
        }
        for i in 0..KEPT.min(samples - start) {
            let at = WINDOW / 2 + EDGE + i;
            voice[start + i] = sum[at] / weight[at].max(1e-8);
        }
        start += KEPT;
    }
    Ok(voice)
}

/// Mirrors `by` samples onto each end.
fn reflect(chunk: &[f32], by: usize) -> Vec<f32> {
    let n = chunk.len();
    let mut out = Vec::with_capacity(n + 2 * by);
    out.extend((1..=by).rev().map(|i| chunk[i]));
    out.extend_from_slice(chunk);
    out.extend((1..=by).map(|i| chunk[n - 1 - i]));
    out
}

/// Feeds the singing to the listener, 20 seconds at a time with 2 seconds of
/// what's around it. Returns how many moments it heard.
fn hear(
    path: &Path,
    hearing: Hearing,
    voice: &[f32],
    listener: &mut Listener,
    watch: &Watch<'_>,
) -> Result<usize> {
    const STEP: usize = 20 * HEARD_RATE;
    const AROUND: usize = 2 * HEARD_RATE;
    let mut session = model(path)?;
    let spectrum = (hearing == Hearing::Russian).then(Spectrum::new);
    let mut moments = 0;
    for start in (0..voice.len()).step_by(STEP) {
        watch.at(SPLIT_SHARE + (1.0 - SPLIT_SHARE) * start as f32 / voice.len() as f32)?;
        let from = start.saturating_sub(AROUND);
        let to = voice.len().min(start + STEP + AROUND);
        if to - from < HEARD_RATE / 10 {
            break;
        }
        let part = &voice[from..to];
        // Each model takes the sound its own way.
        let outputs = match hearing {
            Hearing::General => {
                let mean = part.iter().sum::<f32>() / part.len() as f32;
                let spread =
                    part.iter().map(|x| (x - mean) * (x - mean)).sum::<f32>() / part.len() as f32;
                let scale = 1.0 / (spread + 1e-5).sqrt();
                let level: Vec<f32> = part.iter().map(|x| (x - mean) * scale).collect();
                let tensor = Tensor::from_array(([1usize, level.len()], level))?;
                session.run(ort::inputs!["x" => tensor])?
            }
            Hearing::Japanese => {
                let tensor = Tensor::from_array(([1usize, part.len()], part.to_vec()))?;
                session.run(ort::inputs!["input_values" => tensor])?
            }
            Hearing::Russian => {
                let spectrum = spectrum.as_ref().context("no spectrum")?;
                let (frames, values) = spectrum.of(part)?;
                let features = Tensor::from_array(([1usize, MELS, frames], values))?;
                let length = Tensor::from_array(([1usize], vec![frames as i64]))?;
                session.run(ort::inputs!["features" => features, "feature_lengths" => length])?
            }
        };
        let (shape, scores) = outputs[0].try_extract_tensor::<f32>()?;
        let letters = *shape.last().context("the listening model said nothing")? as usize;
        let rows = scores.len() / letters.max(1);
        // Only the moments that belong to this step, not the ones around it.
        let per_sample = rows as f64 / (to - from) as f64;
        let first = ((start - from) as f64 * per_sample).round() as usize;
        let end =
            first + ((voice.len().min(start + STEP) - start) as f64 * per_sample).round() as usize;
        for row in first..end.min(rows) {
            listener.hear(&scores[row * letters..(row + 1) * letters]);
            moments += 1;
        }
    }
    Ok(moments)
}

// The Russian model's sizes: a 20 ms window every 10 ms, 64 bands.
const SHORT: usize = 320;
const STRIDE: usize = 160;
const MELS: usize = 64;

/// The loudness of each band over time, as the Russian model was trained on:
/// a Hann window, bands evenly spaced by the HTK mel scale, natural logs.
struct Spectrum {
    window: Vec<f32>,
    bands: Vec<Vec<f32>>,
}

impl Spectrum {
    fn new() -> Spectrum {
        let window = (0..SHORT)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SHORT as f32).cos())
            .collect();
        let mel = |hz: f64| 2595.0 * (1.0 + hz / 700.0).log10();
        let hz = |mel: f64| 700.0 * (10f64.powf(mel / 2595.0) - 1.0);
        let top = mel(HEARD_RATE as f64 / 2.0);
        let points: Vec<f64> = (0..MELS + 2)
            .map(|i| hz(top * i as f64 / (MELS + 1) as f64))
            .collect();
        let bands = points
            .windows(3)
            .map(|p| {
                (0..=SHORT / 2)
                    .map(|bin| {
                        let f = bin as f64 * HEARD_RATE as f64 / SHORT as f64;
                        let up = (f - p[0]) / (p[1] - p[0]);
                        let down = (p[2] - f) / (p[2] - p[1]);
                        up.min(down).max(0.0) as f32
                    })
                    .collect()
            })
            .collect();
        Spectrum { window, bands }
    }

    /// How many frames, and `MELS` × frames values.
    fn of(&self, sound: &[f32]) -> Result<(usize, Vec<f32>)> {
        let frames = sound.len().saturating_sub(SHORT) / STRIDE + 1;
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(SHORT);
        let mut piece = vec![0.0f32; SHORT];
        let mut bins = vec![Complex::new(0.0f32, 0.0); SHORT / 2 + 1];
        let mut out = vec![0.0f32; MELS * frames];
        for frame in 0..frames {
            for (i, p) in piece.iter_mut().enumerate() {
                *p = sound.get(frame * STRIDE + i).copied().unwrap_or(0.0) * self.window[i];
            }
            fft.process(&mut piece, &mut bins)
                .map_err(|e| anyhow!("{e}"))?;
            for (band, weights) in self.bands.iter().enumerate() {
                let power: f32 = bins
                    .iter()
                    .zip(weights)
                    .map(|(b, w)| b.norm_sqr() * w)
                    .sum();
                out[band * frames + frame] = power.clamp(1e-9, 1e9).ln();
            }
        }
        Ok((frames, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_model_only_fills_gaps_in_order() {
        let mut starts = vec![Some(1.0), None, None, Some(9.0), None];
        let more = vec![Some(0.0), Some(4.0), Some(12.0), Some(3.0), Some(8.0)];
        fill(&mut starts, &more, &[false, true, true, true, true]);
        assert_eq!(starts, vec![Some(1.0), Some(4.0), None, Some(9.0), None]);
    }

    #[test]
    fn a_tone_lands_in_its_band() {
        let tone: Vec<f32> = (0..HEARD_RATE)
            .map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / HEARD_RATE as f32).sin())
            .collect();
        let (frames, values) = Spectrum::new().of(&tone).unwrap();
        assert_eq!(frames, 99);
        let loudest = (0..MELS)
            .max_by(|a, b| values[a * frames + 50].total_cmp(&values[b * frames + 50]))
            .unwrap();
        // 1000 Hz is 1000 mel, of 2840 split in 65 steps.
        assert_eq!(loudest, 22);
    }
}
