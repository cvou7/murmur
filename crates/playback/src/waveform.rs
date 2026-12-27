//! Waveforms and loudness for library tracks, and waveforms for streams.
//!
//! One pass over the decoded audio gives both: the peaks the seek bar draws,
//! and the track's integrated loudness (ITU-R BS.1770, the measure behind
//! ReplayGain 2 and EBU R128) used to normalize files without ReplayGain tags.
//!
//! Decoding goes through ffmpeg rather than a Rust decoder so every library
//! format works, including Opus, which YouTube downloads often are and which
//! symphonia can't decode. Results are cached in the database per track and
//! recomputed when the file's size or modified time changes.
//!
//! Streams have no file, so their audio is fetched once more in the
//! background (yt-dlp piped into ffmpeg) while mpv plays it, and the result is
//! cached per cleaned page link. Only the engine starts this, for the stream
//! that's playing; a request can only read what's already cached.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context, Result};
use murmur_core::audio::{Centre, Shape};
use murmur_core::process::hide_window;
use murmur_core::{merge, Database};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::broadcast;

use crate::addresses::{Addresses, ABANDONED};

pub use murmur_core::audio::PEAKS;
/// The bass envelope's step, in milliseconds, and its low-pass cutoff in Hz.
pub const BASS_STEP_MS: u32 = 20;
pub const BASS_CUTOFF: f64 = 150.0;
pub const TREBLE_CUTOFF: f64 = 2000.0;
/// Where voices and most instruments sit, in Hz.
pub const MID_BAND: (f64, f64) = (250.0, 2500.0);
/// Decoding rate. High enough for the loudness filter, low enough to be fast.
pub const RATE: u32 = murmur_core::audio::WAVE_RATE;
/// ReplayGain 2's reference level, in LUFS.
pub const REFERENCE_LUFS: f64 = -18.0;
/// Most a quiet track is raised, in dB, so near-silent intros don't blow up.
const MAX_BOOST_DB: f64 = 12.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Waveform {
    /// The library track, or 0 for a stream.
    pub track_id: i64,
    /// The stream's page link, for streams.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub duration: f64,
    /// Integrated loudness in LUFS, when the track wasn't silent.
    pub loudness: Option<f64>,
    /// `PEAKS` values, 0–255: how loud each slice of the track is (its RMS,
    /// relative to the loudest slice), so loud masters still show a shape.
    pub peaks: Vec<u8>,
    /// The low end (below `BASS_CUTOFF` Hz) in `BASS_STEP_MS` steps, 0-255
    /// relative to its loudest step: where the kicks and bass notes hit. The
    /// UI's React feature finds their sharp rises from it.
    pub bass: Vec<u8>,
    /// The highs (above `TREBLE_CUTOFF` Hz), same steps and scale: hats, vocals' edge.
    pub treble: Vec<u8>,
    /// The mids (`MID_BAND`), same steps and scale: what moves when the bass drops out.
    pub mid: Vec<u8>,
}

impl Waveform {
    /// The gain that brings this track to the reference level, in dB.
    pub fn gain_db(&self) -> Option<f64> {
        self.loudness
            .map(|l| (REFERENCE_LUFS - l).min(MAX_BOOST_DB))
    }
}

/// What decoding a file produced.
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    pub duration: f64,
    pub loudness: Option<f64>,
    pub peaks: Vec<u8>,
    pub bass: Vec<u8>,
    pub treble: Vec<u8>,
    pub mid: Vec<u8>,
}

pub type Analyzer = Arc<
    dyn Fn(PathBuf) -> futures_util::future::BoxFuture<'static, Result<Analysis>> + Send + Sync,
>;

/// Measures a stream from its cleaned page link.
pub type StreamAnalyzer =
    Arc<dyn Fn(String) -> futures_util::future::BoxFuture<'static, Result<Analysis>> + Send + Sync>;

/// Which way stored waveforms were measured. An older one is still shown, and
/// measured again the next time its song plays. 1: offset taken out.
const SHAPE: i64 = 1;

/// Stream waveforms kept; the oldest go first.
const STREAM_CACHE: i64 = 5000;

/// Whether a waveform is ready.
#[derive(Debug)]
pub enum Lookup {
    Ready(Waveform),
    /// Being computed; a `waveform` event follows when it's ready.
    Computing,
    /// The track has no file, or analysis isn't possible (ffmpeg missing).
    Unavailable(String),
    /// Measuring the playing stream failed after every try; it can be asked again.
    Failed(String),
}

#[derive(Clone)]
pub struct Waveforms {
    inner: Arc<Inner>,
}

struct Inner {
    db: Arc<Database>,
    analyzer: Option<Analyzer>,
    stream_analyzer: Option<StreamAnalyzer>,
    running: Mutex<HashSet<i64>>,
    running_streams: Mutex<HashSet<String>>,
    /// Streams whose every try failed this run, with the last error.
    failed_streams: Mutex<std::collections::HashMap<String, String>>,
    /// Songs already set to be measured again this run, so one that can't be
    /// isn't tried over and over.
    measured_again: Mutex<HashSet<i64>>,
    /// Track ids whose waveform just became ready.
    ready: broadcast::Sender<i64>,
    /// Stream links whose waveform just became ready.
    stream_ready: broadcast::Sender<String>,
}

impl Waveforms {
    /// `analyzer` is `None` when ffmpeg isn't available.
    pub fn new(db: Arc<Database>, analyzer: Option<Analyzer>) -> Waveforms {
        Self::with_streams(db, analyzer, None)
    }

    /// `stream_analyzer` is `None` when ffmpeg or yt-dlp isn't available.
    pub fn with_streams(
        db: Arc<Database>,
        analyzer: Option<Analyzer>,
        stream_analyzer: Option<StreamAnalyzer>,
    ) -> Waveforms {
        let (ready, _) = broadcast::channel(64);
        let (stream_ready, _) = broadcast::channel(64);
        Waveforms {
            inner: Arc::new(Inner {
                db,
                analyzer,
                stream_analyzer,
                running: Mutex::default(),
                running_streams: Mutex::default(),
                failed_streams: Mutex::default(),
                measured_again: Mutex::default(),
                ready,
                stream_ready,
            }),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<i64> {
        self.inner.ready.subscribe()
    }

    pub fn subscribe_streams(&self) -> broadcast::Receiver<String> {
        self.inner.stream_ready.subscribe()
    }

    /// A stream's cached waveform, or `Computing` while the engine measures
    /// it. Never starts any work: only the engine does, for what's playing.
    pub fn get_stream(&self, url: &str) -> Lookup {
        if let Some((w, _)) = self.stream_cached(url) {
            return Lookup::Ready(w);
        }
        if self.streams_running().contains(url) {
            return Lookup::Computing;
        }
        if let Some(e) = self.streams_failed().get(url) {
            return Lookup::Failed(e.clone());
        }
        Lookup::Unavailable("this stream hasn't been measured".into())
    }

    /// Measures a playing stream in the background, unless it's cached.
    pub fn prepare_stream(&self, url: &str) {
        let Some(analyzer) = self.inner.stream_analyzer.clone() else {
            return;
        };
        let done = self.stream_cached(url).is_some_and(|(_, current)| current);
        if done || !self.streams_running().insert(url.to_string()) {
            return;
        }
        // A new start forgets an earlier failure.
        self.streams_failed().remove(url);
        let this = self.clone();
        let url = url.to_string();
        tokio::spawn(async move {
            // YouTube sometimes turns the second fetch away for a while (a
            // bot check, a dropped connection); it's asked again, waiting
            // longer each time, before giving up.
            let mut result = analyzer(url.clone()).await;
            for wait in STREAM_RETRIES {
                let Err(e) = &result else { break };
                // A protected (DRM) song never works; asking again won't help.
                let why = format!("{e:#}");
                if is_protected(&why) || was_abandoned(&why) {
                    break;
                }
                tracing::info!(url = %url, "measuring the stream failed, trying again: {e:#}");
                tokio::time::sleep(*wait).await;
                result = analyzer(url.clone()).await;
            }
            match result {
                Ok(a) => {
                    let conn = this.inner.db.conn();
                    let stored = conn
                        .execute(
                            "INSERT INTO playback_stream_waveforms
                                (url, duration, loudness, peaks, bass, treble, measured_at, mid, shape)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, strftime('%s', 'now'), ?7, ?8)
                             ON CONFLICT (url) DO UPDATE SET
                                duration = excluded.duration, loudness = excluded.loudness,
                                peaks = excluded.peaks, bass = excluded.bass, treble = excluded.treble, mid = excluded.mid,
                                measured_at = excluded.measured_at, shape = excluded.shape",
                            params![url, a.duration, a.loudness, a.peaks, a.bass, a.treble, a.mid, SHAPE],
                        )
                        .and_then(|_| {
                            conn.execute(
                                "DELETE FROM playback_stream_waveforms WHERE url NOT IN
                                 (SELECT url FROM playback_stream_waveforms
                                  ORDER BY measured_at DESC, rowid DESC LIMIT ?1)",
                                params![STREAM_CACHE],
                            )
                        });
                    if let Err(e) = stored {
                        tracing::warn!(url = %url, "couldn't save stream waveform: {e}");
                    }
                }
                // Moved on from before it could start: nothing went wrong.
                Err(e) if was_abandoned(&format!("{e:#}")) => {}
                Err(e) => {
                    tracing::warn!(url = %url, "couldn't measure stream: {e:#}");
                    this.streams_failed().insert(url.clone(), format!("{e:#}"));
                }
            }
            this.streams_running().remove(&url);
            let _ = this.inner.stream_ready.send(url);
        });
    }

    /// Whether the site serves this stream DRM-protected, so it can't be
    /// played or measured (known once measuring it has failed).
    pub fn stream_protected(&self, url: &str) -> bool {
        self.streams_failed()
            .get(url)
            .is_some_and(|e| is_protected(e))
    }

    fn streams_failed(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<String, String>> {
        self.inner
            .failed_streams
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn streams_running(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.inner
            .running_streams
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// The cached row, and whether it was measured the current way.
    fn stream_cached(&self, url: &str) -> Option<(Waveform, bool)> {
        self.inner
            .db
            .conn()
            .query_row(
                "SELECT duration, loudness, peaks, bass, treble, mid, shape
                 FROM playback_stream_waveforms WHERE url = ?1",
                params![url],
                |r| {
                    let current = r.get::<_, i64>(6)? >= SHAPE;
                    let w = Waveform {
                        track_id: 0,
                        url: Some(url.to_string()),
                        duration: r.get(0)?,
                        loudness: r.get(1)?,
                        peaks: r.get(2)?,
                        bass: r.get::<_, Option<Vec<u8>>>(3)?.unwrap_or_default(),
                        treble: r.get::<_, Option<Vec<u8>>>(4)?.unwrap_or_default(),
                        mid: r.get::<_, Option<Vec<u8>>>(5)?.unwrap_or_default(),
                    };
                    Ok((w, current))
                },
            )
            .optional()
            .ok()
            .flatten()
    }

    /// The cached waveform if it's still valid; otherwise starts computing it.
    pub fn get(&self, track_id: i64) -> Lookup {
        let file = match self.file_of(track_id) {
            Ok(Some(f)) => f,
            Ok(None) => return Lookup::Unavailable("this track has no file".into()),
            Err(e) => return Lookup::Unavailable(e.to_string()),
        };
        if let Some((w, current)) = self.cached(track_id, &file) {
            // One measured the old way shows as it was until the new one is in.
            if !current
                && self
                    .inner
                    .measured_again
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(track_id)
            {
                self.start(track_id, file);
            }
            return Lookup::Ready(w);
        }
        if self.inner.analyzer.is_none() {
            return Lookup::Unavailable(
                "waveforms need ffmpeg, which wasn't found; install it or set its path under [playback]"
                    .into(),
            );
        }
        self.start(track_id, file);
        Lookup::Computing
    }

    /// The cached waveform only, without starting any work.
    pub fn ready(&self, track_id: i64) -> Option<Waveform> {
        let file = self.file_of(track_id).ok()??;
        self.cached(track_id, &file).map(|(w, _)| w)
    }

    /// Computes in the background if not cached. Used to get loudness for
    /// songs that are about to play.
    pub fn prepare(&self, track_id: i64) {
        let _ = self.get(track_id);
    }

    fn file_of(&self, track_id: i64) -> Result<Option<FileKey>> {
        let track = merge::resolve(&self.inner.db.conn(), track_id)?;
        let Some(path) = track.and_then(|t| t.file_path) else {
            return Ok(None);
        };
        Ok(FileKey::of(Path::new(&path)))
    }

    fn cached(&self, track_id: i64, file: &FileKey) -> Option<(Waveform, bool)> {
        let conn = self.inner.db.conn();
        conn.query_row(
            "SELECT duration, loudness, peaks, bass, treble, mid, shape FROM playback_waveforms
             WHERE track_id = ?1 AND file_size = ?2 AND file_mtime = ?3",
            params![track_id, file.size, file.mtime],
            |r| {
                let current = r.get::<_, i64>(6)? >= SHAPE;
                let w = Waveform {
                    track_id,
                    url: None,
                    duration: r.get(0)?,
                    loudness: r.get(1)?,
                    peaks: r.get(2)?,
                    bass: r.get::<_, Option<Vec<u8>>>(3)?.unwrap_or_default(),
                    treble: r.get::<_, Option<Vec<u8>>>(4)?.unwrap_or_default(),
                    mid: r.get::<_, Option<Vec<u8>>>(5)?.unwrap_or_default(),
                };
                Ok((w, current))
            },
        )
        .optional()
        .ok()
        .flatten()
    }

    fn start(&self, track_id: i64, file: FileKey) {
        let Some(analyzer) = self.inner.analyzer.clone() else {
            return;
        };
        if !self
            .inner
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(track_id)
        {
            return;
        }
        let this = self.clone();
        tokio::spawn(async move {
            let result = analyzer(file.path.clone()).await;
            match result {
                Ok(a) => {
                    let stored = this.inner.db.conn().execute(
                        "INSERT INTO playback_waveforms
                            (track_id, file_size, file_mtime, duration, loudness, peaks, bass, treble, mid, shape)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                         ON CONFLICT (track_id) DO UPDATE SET
                            file_size = excluded.file_size, file_mtime = excluded.file_mtime,
                            duration = excluded.duration, loudness = excluded.loudness,
                            peaks = excluded.peaks, bass = excluded.bass, treble = excluded.treble, mid = excluded.mid,
                            shape = excluded.shape",
                        params![track_id, file.size, file.mtime, a.duration, a.loudness, a.peaks, a.bass, a.treble, a.mid, SHAPE],
                    );
                    if let Err(e) = stored {
                        tracing::warn!(track_id, "couldn't save waveform: {e}");
                    }
                }
                Err(e) => tracing::warn!(track_id, "couldn't compute waveform: {e:#}"),
            }
            this.inner
                .running
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&track_id);
            let _ = this.inner.ready.send(track_id);
        });
    }
}

struct FileKey {
    path: PathBuf,
    size: i64,
    mtime: i64,
}

impl FileKey {
    fn of(path: &Path) -> Option<FileKey> {
        let meta = std::fs::metadata(path).ok()?;
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        Some(FileKey {
            path: path.to_path_buf(),
            size: meta.len() as i64,
            mtime,
        })
    }
}

/// The real analyzer: ffmpeg decodes to 32-bit float stereo at [`RATE`] on
/// its standard output, read as it comes so long files never sit in memory.
pub fn ffmpeg_analyzer(ffmpeg: PathBuf) -> Analyzer {
    Arc::new(move |path: PathBuf| {
        let ffmpeg = ffmpeg.clone();
        Box::pin(async move { run_ffmpeg(&ffmpeg, &path).await })
    })
}

async fn run_ffmpeg(ffmpeg: &Path, path: &Path) -> Result<Analysis> {
    // `file:` keeps ffmpeg from reading anything in the name as a protocol.
    let mut input = std::ffi::OsString::from("file:");
    input.push(path);
    decode(ffmpeg, &input, Stdio::null()).await
}

/// yt-dlp's answer for a song the site serves DRM-protected. Murmur never
/// tries to get around that; it only says so.
pub fn is_protected(error: &str) -> bool {
    error.contains("DRM protected")
}

fn was_abandoned(error: &str) -> bool {
    error.ends_with(ABANDONED)
}

/// The pauses before measuring a stream again after a failure, longer each
/// time: four tries over about half a minute.
#[cfg(not(test))]
const STREAM_RETRIES: &[std::time::Duration] = &[
    std::time::Duration::from_secs(2),
    std::time::Duration::from_secs(8),
    std::time::Duration::from_secs(20),
];
#[cfg(test)]
const STREAM_RETRIES: &[std::time::Duration] = &[
    std::time::Duration::from_millis(5),
    std::time::Duration::from_millis(5),
    std::time::Duration::from_millis(5),
];

/// How long measuring one stream may take before it's given up.
const STREAM_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// The real stream analyzer: yt-dlp fetches the audio of a cleaned page link
/// and pipes it into ffmpeg. Tools are looked up on each run, since yt-dlp
/// updates itself. `tools` gives (ffmpeg, yt-dlp, yt-dlp's `--js-runtimes`).
pub fn stream_analyzer(
    addresses: Arc<Addresses>,
    tools: impl Fn() -> Option<(PathBuf, PathBuf, Option<std::ffi::OsString>)> + Send + Sync + 'static,
) -> StreamAnalyzer {
    let tools = Arc::new(tools);
    Arc::new(move |url: String| {
        let (tools, addresses) = (tools.clone(), addresses.clone());
        Box::pin(async move {
            // The same lookup playing it needs, so the site is asked once.
            let found = addresses
                .get(&url)
                .await
                .map_err(|e| anyhow::anyhow!("yt-dlp failed: {e}"))?;
            let (ffmpeg, yt_dlp, js) = tools().context("ffmpeg or yt-dlp isn't available")?;
            tokio::time::timeout(
                STREAM_TIMEOUT,
                run_stream(&ffmpeg, &yt_dlp, js.as_deref(), &found.json),
            )
            .await
            .context("measuring the stream took too long")?
        })
    })
}

/// yt-dlp's arguments for writing a stream's audio to standard output. It
/// starts from its own earlier answer, which comes on standard input.
pub fn stream_args(js_runtime: Option<&std::ffi::OsStr>) -> Vec<std::ffi::OsString> {
    let mut a: Vec<std::ffi::OsString> = [
        "--ignore-config",
        "--no-playlist",
        "--no-colors",
        "--no-warnings",
        "--no-progress",
        "--quiet",
        "--format",
        "bestaudio/best",
        "--output",
        "-",
    ]
    .into_iter()
    .map(Into::into)
    .collect();
    if let Some(js) = js_runtime {
        a.push("--js-runtimes".into());
        a.push(js.into());
    }
    a.push("--load-info-json".into());
    a.push("-".into());
    a
}

async fn run_stream(
    ffmpeg: &Path,
    yt_dlp: &Path,
    js_runtime: Option<&std::ffi::OsStr>,
    info: &[u8],
) -> Result<Analysis> {
    let mut cmd = tokio::process::Command::new(yt_dlp);
    cmd.args(stream_args(js_runtime))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    hide_window(&mut cmd);
    let mut fetch = cmd.spawn().context("starting yt-dlp")?;
    let mut stdin = fetch.stdin.take().context("yt-dlp's input")?;
    // One that stopped early says why itself.
    let _ = stdin.write_all(info).await;
    drop(stdin);
    let audio: Stdio = fetch
        .stdout
        .take()
        .context("yt-dlp output")?
        .try_into()
        .context("piping yt-dlp into ffmpeg")?;
    let mut err = fetch.stderr.take().context("yt-dlp errors")?;
    let err_task = tokio::spawn(async move {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s).await;
        s
    });
    let decoded = decode(ffmpeg, std::ffi::OsStr::new("pipe:0"), audio).await;
    let status = fetch.wait().await?;
    let errors = err_task.await.unwrap_or_default();
    if !status.success() {
        // Its ERROR line if it wrote one, else whatever it said last.
        let said = errors.lines().map(str::trim).filter(|l| !l.is_empty());
        bail!(
            "yt-dlp failed ({status}): {}",
            said.clone()
                .rev()
                .find(|l| l.contains("ERROR"))
                .or_else(|| said.clone().next_back())
                .unwrap_or("no message")
        );
    }
    decoded
}

/// Runs ffmpeg on `input` (fed `stdin`) and measures what it decodes.
async fn decode(ffmpeg: &Path, input: &std::ffi::OsStr, stdin: Stdio) -> Result<Analysis> {
    let mut cmd = tokio::process::Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(input)
        .args([
            "-map",
            "0:a:0",
            "-vn",
            "-ac",
            "2",
            "-ar",
            &RATE.to_string(),
            "-f",
            "f32le",
            "-",
        ])
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    hide_window(&mut cmd);
    let mut child = cmd.spawn().context("starting ffmpeg")?;
    let mut out = child.stdout.take().context("ffmpeg output")?;
    let mut err = child.stderr.take().context("ffmpeg errors")?;
    let err_task = tokio::spawn(async move {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s).await;
        s
    });

    let mut meter = Meter::new(RATE);
    let mut buf = vec![0u8; 64 * 1024];
    let mut carry: Vec<u8> = Vec::new();
    loop {
        let n = out.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        carry.extend_from_slice(&buf[..n]);
        let whole = carry.len() / 8 * 8;
        let (frames, _) = carry[..whole].as_chunks::<8>();
        for frame in frames {
            let l = f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]);
            let r = f32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]);
            meter.push(l as f64, r as f64);
        }
        carry.drain(..whole);
    }
    let status = child.wait().await?;
    let errors = err_task.await.unwrap_or_default();
    if !status.success() {
        bail!(
            "ffmpeg failed: {}",
            errors.lines().last().unwrap_or("no message")
        );
    }
    if meter.frames == 0 {
        bail!("no audio decoded");
    }
    Ok(meter.finish())
}

/// Peaks and BS.1770 loudness from a stream of stereo samples.
pub struct Meter {
    rate: u32,
    frames: u64,
    shape: Shape,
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
            left: KWeighting::new(rate as f64),
            right: KWeighting::new(rate as f64),
            steps: Vec::new(),
            step_sum: 0.0,
            step_len: 0,
            step_frames: (rate as u64 / 10).max(1),
            bass_centre: Centre::new(rate),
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

    pub fn push(&mut self, l: f64, r: f64) {
        self.frames += 1;
        self.shape.push(l, r);
        // A low-pass lets an offset straight through, so it's taken out first.
        let mono = (l + r) / 2.0;
        let mut centre = std::mem::take(&mut self.bass_centre);
        centre.push(mono, mono, |v, _| self.add_bass(v));
        self.bass_centre = centre;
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
        self.step_sum += kl * kl + kr * kr;
        self.step_len += 1;
        if self.step_len == self.step_frames {
            self.steps.push(self.step_sum / self.step_len as f64);
            self.step_sum = 0.0;
            self.step_len = 0;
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
        Analysis {
            duration: self.frames as f64 / self.rate as f64,
            loudness: integrated(&self.steps),
            peaks: self.shape.finish(),
            bass: bass_levels(&self.bass_steps),
            treble: bass_levels(&self.treble_steps),
            mid: bass_levels(&self.mid_steps),
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use murmur_core::tracks;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn sine(meter: &mut Meter, amp: f64, freq: f64, secs: f64) {
        let rate = meter.rate as f64;
        for i in 0..(secs * rate) as usize {
            let s = amp * (2.0 * std::f64::consts::PI * freq * i as f64 / rate).sin();
            meter.push(s, s);
        }
    }

    #[test]
    fn an_offset_changes_neither_loudness_nor_the_bass() {
        // A quiet-bass stretch, then one with no bass sitting far off centre.
        let measure = |offset: f64| {
            let mut m = Meter::new(RATE);
            sine(&mut m, 0.2, 60.0, 4.0);
            for i in 0..RATE * 4 {
                let t = f64::from(i) / f64::from(RATE);
                let s = 0.2 * (std::f64::consts::TAU * 1000.0 * t).sin() + offset;
                m.push(s, s);
            }
            m.finish()
        };
        let (plain, off) = (measure(0.0), measure(-0.4));
        let (a, b) = (plain.loudness.unwrap(), off.loudness.unwrap());
        assert!((a - b).abs() < 0.2, "{a} {b}");
        // Past the jump itself, the second stretch stands to the first as before.
        let ratio = |v: &[u8]| {
            let mean = |p: &[u8]| p.iter().map(|x| f64::from(*x)).sum::<f64>() / p.len() as f64;
            let n = v.len();
            mean(&v[n * 5 / 8..n * 7 / 8]) / mean(&v[n / 8..n * 3 / 8])
        };
        let (p, o) = (ratio(&plain.peaks), ratio(&off.peaks));
        assert!((p - o).abs() < 0.05, "peaks {p} {o}");
        // The second stretch has no bass, with an offset or without.
        assert!(ratio(&off.bass) < 0.05, "bass {}", ratio(&off.bass));
    }

    #[test]
    fn a_1khz_tone_measures_as_the_standard_says() {
        // BS.1770: a 0 dBFS 1 kHz sine in one channel reads -3.01 LUFS,
        // so the same tone at -20 dBFS in both channels reads about -20.
        let mut m = Meter::new(RATE);
        sine(&mut m, 0.1, 997.0, 5.0);
        let a = m.finish();
        let l = a.loudness.unwrap();
        assert!((l - -20.0).abs() < 0.3, "measured {l}");
        assert!((a.duration - 5.0).abs() < 0.01);
        assert_eq!(a.peaks.len(), PEAKS);
        assert!(
            a.peaks.iter().all(|p| *p >= 200),
            "a steady tone is a near-flat bar at the track's own loudest level"
        );
    }

    #[test]
    fn silence_has_no_loudness_and_quiet_tracks_get_limited_boost() {
        let mut m = Meter::new(RATE);
        for _ in 0..RATE * 2 {
            m.push(0.0, 0.0);
        }
        assert_eq!(m.finish().loudness, None);
        let w = Waveform {
            track_id: 1,
            url: None,
            duration: 1.0,
            loudness: Some(-50.0),
            peaks: vec![],
            bass: vec![],
            treble: vec![],
            mid: vec![],
        };
        assert_eq!(w.gain_db(), Some(MAX_BOOST_DB));
        let loud = Waveform {
            loudness: Some(-8.0),
            ..w
        };
        assert_eq!(loud.gain_db(), Some(-10.0));
    }

    #[test]
    fn peaks_follow_the_shape_of_the_track() {
        let mut m = Meter::new(RATE);
        sine(&mut m, 0.2, 440.0, 2.0);
        sine(&mut m, 0.8, 440.0, 2.0);
        let p = m.finish().peaks;
        assert!(
            p[200] < 60 && p[1800] > 190,
            "quiet first half, loud second"
        );
    }

    #[test]
    fn loud_masters_still_have_a_shape() {
        // A verse near full scale, then a chorus that clips: peaks would be
        // a solid block, RMS keeps the two apart.
        let mut m = Meter::new(RATE);
        sine(&mut m, 0.7, 440.0, 2.0);
        sine(&mut m, 1.0, 440.0, 2.0);
        let p = m.finish().peaks;
        assert!(p[1800] >= 245);
        assert!(
            p[200] < 180,
            "verse at {} should sit clearly below the chorus",
            p[200]
        );
    }

    fn library_track(db: &Database, dir: &Path, name: &str) -> (i64, PathBuf) {
        let path = dir.join(name);
        std::fs::write(&path, b"audio").unwrap();
        let (t, _) = tracks::insert_or_get(
            &db.conn(),
            &tracks::NewTrack {
                source: "local".into(),
                source_id: Some(name.into()),
                title: name.into(),
                file_path: Some(path.display().to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        (t.id, path)
    }

    #[tokio::test]
    async fn waveforms_are_computed_once_and_cached_until_the_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
        crate::store::migrate(&db).unwrap();
        let (id, path) = library_track(&db, dir.path(), "a.flac");

        let runs = Arc::new(AtomicUsize::new(0));
        let counter = runs.clone();
        let analyzer: Analyzer = Arc::new(move |_p| {
            counter.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {
                Ok(Analysis {
                    duration: 12.0,
                    loudness: Some(-11.0),
                    peaks: vec![7; PEAKS],
                    bass: vec![],
                    treble: vec![],
                    mid: vec![],
                })
            })
        });
        let w = Waveforms::new(db.clone(), Some(analyzer));
        let mut ready = w.subscribe();

        assert!(matches!(w.get(id), Lookup::Computing));
        assert!(matches!(w.get(id), Lookup::Computing), "not started twice");
        assert_eq!(ready.recv().await.unwrap(), id);
        let Lookup::Ready(got) = w.get(id) else {
            panic!("should be cached")
        };
        assert_eq!(got.duration, 12.0);
        assert_eq!(got.gain_db(), Some(-7.0));
        assert_eq!(runs.load(Ordering::SeqCst), 1);

        // One measured the old way is shown while it's measured again, once.
        db.conn()
            .execute("UPDATE playback_waveforms SET shape = 0", [])
            .unwrap();
        assert!(matches!(w.get(id), Lookup::Ready(_)));
        assert_eq!(ready.recv().await.unwrap(), id);
        assert!(matches!(w.get(id), Lookup::Ready(_)));
        assert_eq!(runs.load(Ordering::SeqCst), 2);

        // A changed file is analyzed again.
        std::fs::write(&path, b"different audio").unwrap();
        assert!(matches!(w.get(id), Lookup::Computing));
        assert_eq!(ready.recv().await.unwrap(), id);
        assert_eq!(runs.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn streams_are_measured_once_only_when_the_engine_asks() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
        crate::store::migrate(&db).unwrap();
        let runs = Arc::new(AtomicUsize::new(0));
        let counter = runs.clone();
        let analyzer: StreamAnalyzer = Arc::new(move |_url| {
            counter.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                Ok(Analysis {
                    duration: 200.0,
                    loudness: Some(-7.0),
                    peaks: vec![9; PEAKS],
                    bass: vec![],
                    treble: vec![],
                    mid: vec![],
                })
            })
        });
        let w = Waveforms::with_streams(db.clone(), None, Some(analyzer));
        let mut ready = w.subscribe_streams();
        let url = "https://soundcloud.com/a/b";

        // A request alone never fetches anything.
        assert!(matches!(w.get_stream(url), Lookup::Unavailable(_)));
        assert_eq!(runs.load(Ordering::SeqCst), 0);

        w.prepare_stream(url);
        w.prepare_stream(url);
        assert!(matches!(w.get_stream(url), Lookup::Computing));
        assert_eq!(ready.recv().await.unwrap(), url);
        let Lookup::Ready(got) = w.get_stream(url) else {
            panic!("should be cached")
        };
        assert_eq!(got.url.as_deref(), Some(url));
        assert_eq!(got.peaks.len(), PEAKS);

        // Playing it again uses the cache.
        w.prepare_stream(url);
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_stream_that_fails_once_is_measured_again() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
        crate::store::migrate(&db).unwrap();
        let runs = Arc::new(AtomicUsize::new(0));
        let counter = runs.clone();
        let analyzer: StreamAnalyzer = Arc::new(move |_url| {
            let n = counter.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                if n == 0 {
                    anyhow::bail!("yt-dlp failed: ERROR: Sign in to confirm you're not a bot");
                }
                Ok(Analysis {
                    duration: 200.0,
                    loudness: Some(-7.0),
                    peaks: vec![9; PEAKS],
                    bass: vec![],
                    treble: vec![],
                    mid: vec![],
                })
            })
        });
        let w = Waveforms::with_streams(db, None, Some(analyzer));
        let mut ready = w.subscribe_streams();
        let url = "https://soundcloud.com/a/b";
        w.prepare_stream(url);
        // Still measuring between the two tries, so the UI keeps waiting.
        assert!(matches!(w.get_stream(url), Lookup::Computing));
        assert_eq!(ready.recv().await.unwrap(), url);
        assert!(matches!(w.get_stream(url), Lookup::Ready(_)));
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_stream_that_keeps_failing_says_so_and_can_be_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
        crate::store::migrate(&db).unwrap();
        let runs = Arc::new(AtomicUsize::new(0));
        let counter = runs.clone();
        let analyzer: StreamAnalyzer = Arc::new(move |_url| {
            let n = counter.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                if n < 1 + STREAM_RETRIES.len() {
                    anyhow::bail!("yt-dlp failed: ERROR: Sign in to confirm you're not a bot");
                }
                Ok(Analysis {
                    duration: 200.0,
                    loudness: None,
                    peaks: vec![9; PEAKS],
                    bass: vec![],
                    treble: vec![],
                    mid: vec![],
                })
            })
        });
        let w = Waveforms::with_streams(db, None, Some(analyzer));
        let mut ready = w.subscribe_streams();
        let url = "https://soundcloud.com/a/b";
        w.prepare_stream(url);
        assert_eq!(ready.recv().await.unwrap(), url);
        assert_eq!(runs.load(Ordering::SeqCst), 1 + STREAM_RETRIES.len());
        assert!(matches!(w.get_stream(url), Lookup::Failed(m) if m.contains("bot")));
        // Asked again (a retry, or the song played again): it works this time.
        w.prepare_stream(url);
        assert!(matches!(w.get_stream(url), Lookup::Computing));
        assert_eq!(ready.recv().await.unwrap(), url);
        assert!(matches!(w.get_stream(url), Lookup::Ready(_)));
    }

    #[tokio::test]
    async fn a_protected_stream_is_not_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
        crate::store::migrate(&db).unwrap();
        let runs = Arc::new(AtomicUsize::new(0));
        let counter = runs.clone();
        let analyzer: StreamAnalyzer = Arc::new(move |_url| {
            counter.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                anyhow::bail!(
                    "yt-dlp failed: ERROR: [soundcloud] 2422437192: This video is DRM protected"
                )
            })
        });
        let w = Waveforms::with_streams(db, None, Some(analyzer));
        let mut ready = w.subscribe_streams();
        let url = "https://soundcloud.com/four4444/play-the-game-on-atm";
        w.prepare_stream(url);
        assert_eq!(ready.recv().await.unwrap(), url);
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        assert!(w.stream_protected(url));
    }

    #[test]
    fn a_stream_is_fetched_from_the_answer_already_there() {
        let a = stream_args(None);
        let n = a.len();
        assert_eq!(a[n - 2..], ["--load-info-json", "-"]);
        assert!(a.windows(2).any(|w| w == ["--output", "-"]));
    }

    #[tokio::test]
    async fn without_ffmpeg_waveforms_are_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
        crate::store::migrate(&db).unwrap();
        let (id, _) = library_track(&db, dir.path(), "a.mp3");
        let w = Waveforms::new(db, None);
        assert!(matches!(w.get(id), Lookup::Unavailable(m) if m.contains("ffmpeg")));
        assert!(matches!(w.get(9999), Lookup::Unavailable(_)));
    }

    #[tokio::test]
    async fn ffmpeg_decodes_a_real_file() {
        let Some(ffmpeg) = murmur_core::process::find_program("ffmpeg") else {
            eprintln!("ffmpeg not installed; skipping");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("tone.wav");
        crate::testing::write_wav(&wav, 3.0, 0.1);
        let a = run_ffmpeg(&ffmpeg, &wav).await.unwrap();
        assert!((a.duration - 3.0).abs() < 0.05, "{}", a.duration);
        let l = a.loudness.unwrap();
        assert!((l - -20.0).abs() < 0.5, "{l}");
    }

    #[test]
    fn the_mid_envelope_hears_a_voice_and_not_the_bass() {
        let mut meter = Meter::new(RATE);
        sine(&mut meter, 0.8, 50.0, 1.0);
        sine(&mut meter, 0.4, 800.0, 1.0);
        let a = meter.finish();
        // 20 ms steps: the first second is bass, the second a voice's range.
        assert!(
            a.mid[25] < 20 && a.mid[75] > 200,
            "{} {}",
            a.mid[25],
            a.mid[75]
        );
    }

    #[test]
    fn the_bass_envelope_hears_kicks_and_not_hats() {
        let mut m = Meter::new(RATE);
        let rate = RATE as f64;
        // Two seconds: a 60 Hz thump every half second (0.1 s long), and a
        // steady 5 kHz tone as loud as the thump all the way through.
        for i in 0..(2.0 * rate) as usize {
            let t = i as f64 / rate;
            let kick = if t % 0.5 < 0.1 {
                (2.0 * std::f64::consts::PI * 60.0 * t).sin()
            } else {
                0.0
            };
            let hat = (2.0 * std::f64::consts::PI * 5000.0 * t).sin();
            m.push(kick + hat, kick + hat);
        }
        let a = m.finish();
        assert_eq!(a.bass.len(), 100, "20 ms steps over 2 s");
        // The step in the middle of a kick is far louder than one between kicks.
        assert!(a.bass[2] > 150, "kick {}", a.bass[2]);
        // The highs are the steady tone: about as loud in a kick step as between kicks.
        assert!(
            a.treble[2] > 200 && a.treble[15] > 200,
            "{} {}",
            a.treble[2],
            a.treble[15]
        );
        assert!(a.bass[15] < 40, "between kicks, hat only: {}", a.bass[15]);
    }
}
