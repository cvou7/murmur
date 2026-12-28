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
use murmur_core::process::hide_window;
use murmur_core::{merge, Database};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::broadcast;

use crate::addresses::{Addresses, ABANDONED};

pub use murmur_core::audio::PEAKS;
pub use murmur_core::audio::{Analysis, Meter, BASS_CUTOFF, BASS_STEP_MS, MID_BAND, TREBLE_CUTOFF};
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
    /// `peaks` measured the other ways ([`Measure`]). Empty for songs measured
    /// before these were kept, until one is asked for.
    #[serde(skip)]
    pub tops: Vec<u8>,
    #[serde(skip)]
    pub heard: Vec<u8>,
}

/// What the height of the drawn waveform stands for (the user's choice).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Measure {
    /// The average level of each part.
    #[default]
    Level,
    /// The highest points the sound reaches.
    Tops,
    /// How loud each part seems to ears (BS.1770's K-weighting).
    Heard,
}

impl Waveform {
    /// The gain that brings this track to the reference level, in dB.
    pub fn gain_db(&self) -> Option<f64> {
        self.loudness
            .map(|l| (REFERENCE_LUFS - l).min(MAX_BOOST_DB))
    }

    /// Puts another measure in `peaks`. False, with nothing changed, when this
    /// song hasn't been measured that way.
    fn show(&mut self, measure: Measure) -> bool {
        let other = match measure {
            Measure::Level => return true,
            Measure::Tops => &mut self.tops,
            Measure::Heard => &mut self.heard,
        };
        if other.is_empty() {
            return false;
        }
        self.peaks = std::mem::take(other);
        true
    }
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
    /// Songs (track ids and links) measured again this run for a [`Measure`]
    /// they lacked. Once each, so one that fails isn't asked for forever.
    measured_again: Mutex<HashSet<String>>,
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

    /// [`Self::get_stream`] with `measure` as its peaks. A stream measured before
    /// that was kept shows as it was, and is measured again if it's `playing`.
    pub fn get_stream_as(&self, url: &str, measure: Measure, playing: bool) -> Lookup {
        let mut found = self.get_stream(url);
        if let Lookup::Ready(w) = &mut found {
            if !w.show(measure) && playing && self.first_time(url) {
                self.measure_stream(url);
            }
        }
        found
    }

    /// Whether a song hasn't been measured again yet this run.
    fn first_time(&self, song: &str) -> bool {
        self.inner
            .measured_again
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(song.to_string())
    }

    /// Measures a playing stream in the background, unless it's cached.
    pub fn prepare_stream(&self, url: &str) {
        // One measured the old way is measured again.
        if !self.stream_cached(url).is_some_and(|(_, current)| current) {
            self.measure_stream(url);
        }
    }

    fn measure_stream(&self, url: &str) {
        let Some(analyzer) = self.inner.stream_analyzer.clone() else {
            return;
        };
        if !self.streams_running().insert(url.to_string()) {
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
                                (url, duration, loudness, peaks, bass, treble, measured_at, mid, tops, heard, shape)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, strftime('%s', 'now'), ?7, ?8, ?9, ?10)
                             ON CONFLICT (url) DO UPDATE SET
                                duration = excluded.duration, loudness = excluded.loudness,
                                peaks = excluded.peaks, bass = excluded.bass, treble = excluded.treble, mid = excluded.mid,
                                tops = excluded.tops, heard = excluded.heard,
                                measured_at = excluded.measured_at, shape = excluded.shape",
                            params![url, a.duration, a.loudness, a.peaks, a.bass, a.treble, a.mid, a.tops, a.heard, SHAPE],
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
                "SELECT duration, loudness, peaks, bass, treble, mid, shape, tops, heard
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
                        tops: r.get::<_, Option<Vec<u8>>>(7)?.unwrap_or_default(),
                        heard: r.get::<_, Option<Vec<u8>>>(8)?.unwrap_or_default(),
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
                    .insert(track_id.to_string())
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

    /// [`Self::get`] with `measure` as its peaks. A song measured before that
    /// was kept shows as it was while it's measured again.
    pub fn get_as(&self, track_id: i64, measure: Measure) -> Lookup {
        let mut found = self.get(track_id);
        if let Lookup::Ready(w) = &mut found {
            if !w.show(measure) && self.first_time(&track_id.to_string()) {
                if let Ok(Some(file)) = self.file_of(track_id) {
                    self.start(track_id, file);
                }
            }
        }
        found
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
            "SELECT duration, loudness, peaks, bass, treble, mid, shape, tops, heard FROM playback_waveforms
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
                    tops: r.get::<_, Option<Vec<u8>>>(7)?.unwrap_or_default(),
                    heard: r.get::<_, Option<Vec<u8>>>(8)?.unwrap_or_default(),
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
                            (track_id, file_size, file_mtime, duration, loudness, peaks, bass, treble, mid, tops, heard, shape)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                         ON CONFLICT (track_id) DO UPDATE SET
                            file_size = excluded.file_size, file_mtime = excluded.file_mtime,
                            duration = excluded.duration, loudness = excluded.loudness,
                            peaks = excluded.peaks, bass = excluded.bass, treble = excluded.treble, mid = excluded.mid,
                            tops = excluded.tops, heard = excluded.heard, shape = excluded.shape",
                        params![track_id, file.size, file.mtime, a.duration, a.loudness, a.peaks, a.bass, a.treble, a.mid, a.tops, a.heard, SHAPE],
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
    if meter.frames() == 0 {
        bail!("no audio decoded");
    }
    Ok(meter.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use murmur_core::tracks;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn sine(meter: &mut Meter, amp: f64, freq: f64, secs: f64) {
        let rate = f64::from(meter.rate());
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
            tops: vec![],
            heard: vec![],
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
                    tops: vec![],
                    heard: vec![],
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

    #[test]
    fn the_other_measures_see_what_the_average_misses() {
        // A low rumble, then a 2 kHz tone just as strong: ears hear the tone louder.
        let mut m = Meter::new(RATE);
        sine(&mut m, 0.5, 50.0, 2.0);
        sine(&mut m, 0.5, 2000.0, 2.0);
        let a = m.finish();
        assert!(a.peaks[500].abs_diff(a.peaks[1500]) < 10);
        assert!(a.heard[500] < 150 && a.heard[1500] > 240);

        // Short clicks reach as high as the steady tone after them.
        let mut m = Meter::new(RATE);
        for i in 0..RATE * 2 {
            let s = if i % 220 == 0 { 0.8 } else { 0.0 };
            m.push(s, s);
        }
        sine(&mut m, 0.8, 440.0, 2.0);
        let a = m.finish();
        assert!(a.peaks[500] < 20);
        assert!(a.tops[500] > 200 && a.tops[1500] > 200);
    }

    #[tokio::test]
    async fn another_measure_is_only_made_when_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
        crate::store::migrate(&db).unwrap();
        let (id, _) = library_track(&db, dir.path(), "a.flac");
        let runs = Arc::new(AtomicUsize::new(0));
        let counter = runs.clone();
        let measured = move |other: Vec<u8>| Analysis {
            duration: 200.0,
            loudness: None,
            peaks: vec![9; PEAKS],
            bass: vec![],
            treble: vec![],
            mid: vec![],
            tops: other.clone(),
            heard: other,
        };
        // The first run is one from before the other measures were kept.
        let answer = move || {
            let n = counter.fetch_add(1, Ordering::SeqCst);
            measured(if n.is_multiple_of(2) {
                vec![]
            } else {
                vec![7; PEAKS]
            })
        };
        let (one, two) = (answer.clone(), answer);
        let files: Analyzer = Arc::new(move |_| {
            let a = one();
            Box::pin(async move { Ok(a) })
        });
        let streams: StreamAnalyzer = Arc::new(move |_| {
            let a = two();
            Box::pin(async move { Ok(a) })
        });
        let w = Waveforms::with_streams(db, Some(files), Some(streams));
        let peak = |l: Lookup| match l {
            Lookup::Ready(w) => w.peaks[0],
            other => panic!("{other:?}"),
        };

        let mut ready = w.subscribe();
        w.prepare(id);
        ready.recv().await.unwrap();
        assert_eq!(peak(w.get_as(id, Measure::Level)), 9);
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        // It keeps showing the usual shape until the new one is there.
        assert_eq!(peak(w.get_as(id, Measure::Tops)), 9);
        ready.recv().await.unwrap();
        assert_eq!(peak(w.get_as(id, Measure::Tops)), 7);
        assert_eq!(peak(w.get_as(id, Measure::Heard)), 7);
        assert_eq!(peak(w.get(id)), 9);
        assert_eq!(runs.load(Ordering::SeqCst), 2);

        let url = "https://soundcloud.com/a/b";
        let mut ready = w.subscribe_streams();
        w.prepare_stream(url);
        ready.recv().await.unwrap();
        // Not the song playing: nothing is fetched.
        assert_eq!(peak(w.get_stream_as(url, Measure::Heard, false)), 9);
        assert_eq!(runs.load(Ordering::SeqCst), 3);
        assert_eq!(peak(w.get_stream_as(url, Measure::Heard, true)), 9);
        ready.recv().await.unwrap();
        assert_eq!(peak(w.get_stream_as(url, Measure::Heard, true)), 7);
        assert_eq!(runs.load(Ordering::SeqCst), 4);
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
                    tops: vec![],
                    heard: vec![],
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
                    tops: vec![],
                    heard: vec![],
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
                    tops: vec![],
                    heard: vec![],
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
