//! Music and pictures for phone apps.
//!
//! A song with a file is sent as it is, from any place in it, or converted
//! on the way when the app asks for a smaller one. Library files are only
//! opened for reading. A song without a file is fetched from its link into a
//! folder of its own in Murmur's data folder, which is kept small and
//! emptied when phone access is turned off.

use std::collections::HashMap;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::body::{Body, Bytes};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use futures_util::{stream, Stream};
use murmur_core::process::hide_window;
use murmur_core::source_url;
use murmur_core::tools::Tool;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt};
use tokio::sync::Semaphore;

use crate::catalog::{Catalog, Song};
use crate::params::Params;
use crate::playlists;
use crate::reply::Fail;
use crate::{lock, Subsonic};

/// What fetched songs may take up together.
const KEEP_BYTES: u64 = 1 << 30;
const FETCH_TIME: Duration = Duration::from_secs(300);
/// Pictures kept in memory, and for how long.
const COVER_BYTES: usize = 48 << 20;
const COVER_TIME: Duration = Duration::from_secs(600);
/// "No picture" is asked again sooner: the site may just not have answered.
const NO_COVER_TIME: Duration = Duration::from_secs(60);
/// The largest picture read from a site.
const MAX_PICTURE: usize = 12 << 20;

pub fn mime(ext: &str) -> &'static str {
    match ext {
        "mp3" => "audio/mpeg",
        "m4a" | "mp4" | "m4b" | "alac" => "audio/mp4",
        "aac" => "audio/aac",
        "opus" => "audio/opus",
        "ogg" | "oga" => "audio/ogg",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "aif" | "aiff" => "audio/aiff",
        "webm" => "audio/webm",
        "wma" => "audio/x-ms-wma",
        "ape" => "audio/x-ape",
        "wv" => "audio/x-wavpack",
        _ => "application/octet-stream",
    }
}

type Picture = Option<(String, Bytes)>;

pub struct Media {
    /// Where songs without a file are fetched to.
    dir: PathBuf,
    converting: Arc<Semaphore>,
    fetching: Arc<Semaphore>,
    drawing: Semaphore,
    /// One fetch per song at a time; others asking for it wait for that one.
    songs: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    covers: Mutex<HashMap<String, (Instant, Picture)>>,
    http: reqwest::Client,
}

impl Media {
    pub fn new(dir: PathBuf) -> Media {
        Media {
            dir,
            converting: Arc::new(Semaphore::new(4)),
            fetching: Arc::new(Semaphore::new(2)),
            drawing: Semaphore::new(4),
            songs: Default::default(),
            covers: Default::default(),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(15))
                .build()
                .unwrap_or_default(),
        }
    }

    /// Removes the songs that were fetched for phones.
    pub async fn forget(&self) {
        // Only ever this module's own folder.
        let _ = tokio::fs::remove_dir_all(&self.dir).await;
        lock(&self.covers).clear();
    }
}

// ---- Sending a file ----

#[derive(Debug, PartialEq)]
enum Part {
    Whole,
    /// First and last byte.
    Bytes(u64, u64),
    /// Past the end.
    Outside,
}

/// Reads a `Range` header for a file `size` long. Several ranges at once
/// aren't used by music apps: they get the whole file, as the rules allow.
fn part(range: Option<&str>, size: u64) -> Part {
    let Some(spec) = range.and_then(|r| r.trim().strip_prefix("bytes=")) else {
        return Part::Whole;
    };
    if spec.contains(',') {
        return Part::Whole;
    }
    let Some((from, to)) = spec.split_once('-') else {
        return Part::Whole;
    };
    let (from, to) = (from.trim(), to.trim());
    if from.is_empty() {
        return match to.parse::<u64>() {
            Ok(0) => Part::Outside,
            Ok(_) if size == 0 => Part::Outside,
            Ok(n) => Part::Bytes(size.saturating_sub(n), size - 1),
            Err(_) => Part::Whole,
        };
    }
    let Ok(from) = from.parse::<u64>() else {
        return Part::Whole;
    };
    let last = match to {
        "" => u64::MAX,
        t => match t.parse() {
            Ok(n) => n,
            Err(_) => return Part::Whole,
        },
    };
    if last < from {
        return Part::Whole;
    }
    if from >= size {
        return Part::Outside;
    }
    Part::Bytes(from, last.min(size - 1))
}

/// Reads `r` to its end in pieces. `keep` lives as long as the reading does.
fn pieces<R: AsyncRead + Unpin + Send + 'static, K: Send + 'static>(
    r: R,
    keep: K,
) -> impl Stream<Item = std::io::Result<Bytes>> + Send + 'static {
    stream::unfold(Some((r, keep)), |st| async move {
        let (mut r, keep) = st?;
        let mut buf = vec![0u8; 64 * 1024];
        match r.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok(Bytes::from(buf)), Some((r, keep))))
            }
            Err(e) => Some((Err(e), None)),
        }
    })
}

fn header_of(h: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    h.get(name)?.to_str().ok()
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

async fn send_file(path: &Path, req: &HeaderMap, head: bool) -> std::io::Result<Response> {
    let mut file = tokio::fs::File::open(path).await?;
    let meta = file.metadata().await?;
    let size = meta.len();
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let tag = format!("\"{size:x}-{modified:x}\"");
    // "Only if it's still the same file": otherwise all of it.
    let same = header_of(req, header::IF_RANGE).is_none_or(|v| v == tag);
    let range = header_of(req, header::RANGE).filter(|_| same);
    let mut r = Response::builder()
        .header(header::CONTENT_TYPE, mime(&ext_of(path)))
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, tag)
        .header(header::CACHE_CONTROL, "private, no-cache");
    let (from, len) = match part(range, size) {
        Part::Whole => (0, size),
        Part::Bytes(a, b) => {
            r = r
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_RANGE, format!("bytes {a}-{b}/{size}"));
            (a, b - a + 1)
        }
        Part::Outside => {
            return r
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{size}"))
                .body(Body::empty())
                .map_err(std::io::Error::other)
        }
    };
    r = r.header(header::CONTENT_LENGTH, len);
    let body = if head {
        Body::empty()
    } else {
        file.seek(SeekFrom::Start(from)).await?;
        Body::from_stream(pieces(file.take(len), ()))
    };
    r.body(body).map_err(std::io::Error::other)
}

// ---- Converting ----

#[derive(Debug, Clone, Copy, PartialEq)]
enum Codec {
    Mp3,
    Opus,
    Vorbis,
    Aac,
}

impl Codec {
    fn named(format: &str) -> Option<Codec> {
        Some(match format.to_ascii_lowercase().as_str() {
            "mp3" => Codec::Mp3,
            "opus" => Codec::Opus,
            "ogg" | "oga" => Codec::Vorbis,
            "aac" | "m4a" => Codec::Aac,
            _ => return None,
        })
    }

    /// Whether a file with this extension is this format already.
    fn is(self, ext: &str) -> bool {
        match self {
            Codec::Mp3 => ext == "mp3",
            Codec::Opus => ext == "opus",
            Codec::Vorbis => matches!(ext, "ogg" | "oga"),
            Codec::Aac => matches!(ext, "aac" | "m4a"),
        }
    }

    fn mime(self) -> &'static str {
        match self {
            Codec::Mp3 => mime("mp3"),
            Codec::Opus => mime("opus"),
            Codec::Vorbis => mime("ogg"),
            Codec::Aac => mime("aac"),
        }
    }

    /// The encoder and container for ffmpeg, and the bitrate when the app
    /// names none.
    fn how(self) -> (&'static str, &'static str, u32) {
        match self {
            Codec::Mp3 => ("libmp3lame", "mp3", 256),
            Codec::Opus => ("libopus", "opus", 160),
            Codec::Vorbis => ("libvorbis", "ogg", 192),
            Codec::Aac => ("aac", "adts", 192),
        }
    }
}

#[derive(Debug, PartialEq)]
struct Convert {
    to: Codec,
    /// kbit/s.
    rate: u32,
    /// Seconds in.
    from: f64,
}

/// What to do to a file for this request, or nothing to send it as it is.
fn convert(p: &Params, ext: &str, bitrate: Option<u32>) -> Option<Convert> {
    let format = p.get("format").unwrap_or("");
    if format.eq_ignore_ascii_case("raw") {
        return None;
    }
    let most = p
        .num("maxBitRate")
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n > 0);
    let from = p.num("timeOffset").unwrap_or(0).max(0) as f64;
    let asked = Codec::named(format);
    let too_big = most.is_some_and(|m| bitrate.is_none_or(|b| b > m));
    if asked.is_none_or(|c| c.is(ext)) && !too_big && from == 0.0 {
        return None;
    }
    let to = asked.unwrap_or(Codec::Mp3);
    let rate = most.unwrap_or(to.how().2).clamp(32, 320);
    // Never "better" than the file it comes from, as long as it's lossy.
    let rate = match bitrate {
        Some(b) if b < 320 => rate.min(b.max(32)),
        _ => rate,
    };
    Some(Convert { to, rate, from })
}

/// ffmpeg's arguments: read one file, write sound to standard output.
fn ffmpeg_args(path: &Path, c: &Convert) -> Vec<std::ffi::OsString> {
    let (encoder, container, _) = c.to.how();
    let mut a: Vec<std::ffi::OsString> = ["-nostdin", "-hide_banner", "-loglevel", "error"]
        .map(Into::into)
        .into();
    if c.from > 0.0 {
        a.push("-ss".into());
        a.push(c.from.to_string().into());
    }
    // "file:", so a name can never be taken for another kind of address.
    let mut input = std::ffi::OsString::from("file:");
    input.push(path);
    a.push("-i".into());
    a.push(input);
    let rate = format!("{}k", c.rate);
    for x in [
        "-map",
        "0:a:0",
        "-map_metadata",
        "-1",
        "-vn",
        "-ac",
        "2",
        "-c:a",
        encoder,
        "-b:a",
        &rate,
        "-f",
        container,
        "pipe:1",
    ] {
        a.push(x.into());
    }
    a
}

impl Subsonic {
    /// `stream` and `download`: the song's sound.
    pub(crate) async fn send_song(
        &self,
        song: &Song,
        p: &Params,
        req: &HeaderMap,
        head: bool,
        original: bool,
    ) -> Result<Response, Fail> {
        let path = match (&song.path, &song.url) {
            (Some(path), _) => PathBuf::from(path),
            (None, Some(url)) => self.fetched(song.id, url).await.map_err(|e| {
                tracing::warn!(song = song.id, "phone apps: couldn't fetch the song: {e}");
                Fail::generic("Murmur couldn't get this song from its site. Try again later.")
            })?,
            _ => return Err(Fail::not_found("This song's file")),
        };
        if !original {
            let bitrate = song.fact.bitrate.or_else(|| {
                let size = std::fs::metadata(&path).ok()?.len() as f64;
                let secs = song.duration.filter(|d| *d > 0.0)?;
                Some((size * 8.0 / secs / 1000.0).round() as u32)
            });
            if let Some(c) = convert(p, &ext_of(&path), bitrate) {
                match self.converted(&path, &c, head).await {
                    Ok(r) => return Ok(r),
                    // No ffmpeg: the file itself is better than silence.
                    Err(e) => tracing::warn!("phone apps: not converting: {e}"),
                }
            }
        }
        send_file(&path, req, head).await.map_err(|e| {
            tracing::warn!(song = song.id, "phone apps: couldn't read the song: {e}");
            Fail::not_found("This song's file")
        })
    }

    async fn converted(&self, path: &Path, c: &Convert, head: bool) -> Result<Response, String> {
        let r = Response::builder()
            .header(header::CONTENT_TYPE, c.to.mime())
            .header(header::ACCEPT_RANGES, "none")
            .header(header::CACHE_CONTROL, "no-store");
        if head {
            return r.body(Body::empty()).map_err(|e| e.to_string());
        }
        let ffmpeg = self
            .inner
            .ctx
            .tools
            .find(Tool::Ffmpeg, self.inner.cfg.ffmpeg.as_deref())?;
        let slot = self
            .inner
            .media
            .converting
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| e.to_string())?;
        let mut cmd = tokio::process::Command::new(&ffmpeg.path);
        cmd.args(ffmpeg_args(path, c))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        hide_window(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| e.to_string())?;
        let mut out = child.stdout.take().ok_or("no output from ffmpeg")?;
        // The first piece shows whether it can read the file at all.
        let mut first = vec![0u8; 16 * 1024];
        let n = out.read(&mut first).await.map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("ffmpeg gave no sound".into());
        }
        first.truncate(n);
        // Dropped with the connection, which stops ffmpeg.
        let rest = pieces(out, (child, slot));
        let first = stream::iter([Ok::<_, std::io::Error>(Bytes::from(first))]);
        r.body(Body::from_stream(futures_util::StreamExt::chain(
            first, rest,
        )))
        .map_err(|e| e.to_string())
    }

    /// The file of a song that has none here, fetched from its link once and
    /// kept for a while.
    async fn fetched(&self, id: i64, url: &str) -> Result<PathBuf, String> {
        // Cleaned again here, right before it's handed to yt-dlp.
        let url = source_url::clean(url).map_err(|e| e.to_string())?.url;
        let name = format!("{id}-{:x}", md5::compute(&url));
        let one = lock(&self.inner.media.songs)
            .entry(name.clone())
            .or_default()
            .clone();
        let me = self.clone();
        // On its own, so an app that gives up waiting and asks again finds it
        // further along instead of starting over.
        tokio::spawn(async move {
            let _one = one.lock().await;
            let dir = me.inner.media.dir.clone();
            if let Some(p) = find(&dir, &name) {
                // Used now, so it's among the last to be removed.
                if let Ok(f) = std::fs::File::options().append(true).open(&p) {
                    let _ = f.set_modified(SystemTime::now());
                }
                return Ok(p);
            }
            let _slot = me.inner.media.fetching.acquire().await;
            let got = me.fetch(&dir, &name, &url).await;
            lock(&me.inner.media.songs).remove(&name);
            match &got {
                Ok(p) => tidy(&dir, p, KEEP_BYTES),
                Err(_) => {
                    let _ = std::fs::remove_dir_all(dir.join("work").join(&name));
                }
            }
            got
        })
        .await
        .map_err(|e| e.to_string())?
    }

    async fn fetch(&self, dir: &Path, name: &str, url: &str) -> Result<PathBuf, String> {
        let tools = &self.inner.ctx.tools;
        let cfg = &self.inner.cfg;
        let yt_dlp = tools.find(Tool::YtDlp, cfg.yt_dlp.as_deref())?;
        // Made in a folder of its own and moved when it's whole: one that was
        // stopped halfway must never be taken for the song.
        let work = dir.join("work").join(name);
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let mut cmd = tokio::process::Command::new(&yt_dlp.path);
        cmd.args([
            "--ignore-config",
            "--no-playlist",
            "--no-colors",
            "--no-warnings",
            "--no-progress",
            "--quiet",
            "--no-mtime",
            // Formats every phone plays come first.
            "-f",
            "bestaudio[ext=m4a]/bestaudio[ext=mp3]/bestaudio/best",
            "-x",
            "-o",
        ])
        .arg(format!("{name}.%(ext)s"))
        .arg("-P")
        .arg(&work);
        if let Ok(ffmpeg) = tools.find(Tool::Ffmpeg, cfg.ffmpeg.as_deref()) {
            cmd.arg("--ffmpeg-location").arg(ffmpeg.path);
        }
        if let Ok(js) = tools.js_runtime(cfg.node.as_deref()) {
            cmd.arg("--js-runtimes").arg(js.js_runtime_arg());
        }
        cmd.arg("--")
            .arg(url)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        hide_window(&mut cmd);
        let out = tokio::time::timeout(FETCH_TIME, cmd.output())
            .await
            .map_err(|_| "it took too long".to_string())?
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let line = err
                .lines()
                .rev()
                .find(|l| l.contains("ERROR"))
                .or(err.lines().last())
                .unwrap_or("yt-dlp failed")
                .to_string();
            tools.yt_dlp_failed(&yt_dlp.path, &line);
            return Err(line);
        }
        let made = find(&work, name).ok_or("yt-dlp left no file")?;
        let done = dir.join(made.file_name().ok_or("yt-dlp left no file")?);
        std::fs::rename(&made, &done).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_dir_all(&work);
        Ok(done)
    }
}

/// A finished file with this name, whatever its extension.
fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let p = e.path();
        // "name.m4a", but not "name.m4a.part" or "name.temp.m4a".
        let done =
            p.file_stem()?.to_str()? == name && !matches!(&*ext_of(&p), "part" | "ytdl" | "");
        done.then_some(p)
    })
}

/// Removes the songs used longest ago until the folder is small enough.
fn tidy(dir: &Path, keep: &Path, most: u64) {
    let Ok(all) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = all
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (_, size, path) in files {
        if total <= most {
            break;
        }
        if path != keep && std::fs::remove_file(&path).is_ok() {
            total -= size;
        }
    }
}

// ---- Pictures ----

/// Whose picture is asked for.
enum Of {
    /// The first of these songs that has one.
    Songs(Vec<i64>),
    /// Four songs' pictures in one.
    Four(Vec<i64>),
}

/// Four pictures in a square, as Murmur draws a playlist's cover.
fn four(all: &[image::DynamicImage]) -> image::DynamicImage {
    const HALF: u32 = 300;
    let mut out = image::RgbImage::new(HALF * 2, HALF * 2);
    for (i, p) in all.iter().take(4).enumerate() {
        let p = p
            .resize_to_fill(HALF, HALF, image::imageops::FilterType::Triangle)
            .to_rgb8();
        let (x, y) = ((i as u32 % 2) * HALF, (i as u32 / 2) * HALF);
        image::imageops::replace(&mut out, &p, x.into(), y.into());
    }
    out.into()
}

fn jpeg(p: &image::DynamicImage) -> Option<(String, Bytes)> {
    let mut out = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88);
    p.to_rgb8().write_with_encoder(enc).ok()?;
    Some(("image/jpeg".into(), out.into()))
}

fn decode(data: &[u8]) -> Option<image::DynamicImage> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8000);
    limits.max_image_height = Some(8000);
    r.limits(limits);
    r.decode().ok()
}

/// The picture at the size asked for, never enlarged. A video's wide
/// picture is cut to a square, as Murmur shows it. One that can't be read
/// is sent as it is.
fn fit(mime: String, data: Bytes, size: Option<u32>) -> (String, Bytes) {
    let Some(p) = decode(&data) else {
        return (mime, data);
    };
    let (w, h) = (p.width(), p.height());
    let (short, long) = (w.min(h), w.max(h));
    let wide = long * 10 > short * 13;
    let smaller = size.is_some_and(|s| s < if wide { short } else { long });
    if !wide && !smaller {
        return (mime, data);
    }
    let filter = image::imageops::FilterType::CatmullRom;
    let p = match (wide, size) {
        (true, s) => {
            let s = s.unwrap_or(short).min(short);
            p.resize_to_fill(s, s, filter)
        }
        (false, s) => {
            let s = s.unwrap_or(long);
            p.resize(s, s, filter)
        }
    };
    jpeg(&p).unwrap_or((mime, data))
}

impl Subsonic {
    /// `getCoverArt`: a song's, album's, artist's or playlist's picture.
    pub(crate) async fn cover(&self, c: &Catalog, id: &str, size: Option<u32>) -> Picture {
        let key = format!("{id} {}", size.unwrap_or(0));
        if let Some((at, p)) = lock(&self.inner.media.covers).get(&key) {
            if fresh(at, p) {
                return p.clone();
            }
        }
        let _slot = self.inner.media.drawing.acquire().await;
        let found = self.picture(c, id).await;
        let picture = match found {
            Some((mime, data)) => tokio::task::spawn_blocking(move || fit(mime, data, size))
                .await
                .ok(),
            None => None,
        };
        let mut kept = lock(&self.inner.media.covers);
        kept.retain(|_, (at, p)| fresh(at, p));
        let total: usize = kept
            .values()
            .filter_map(|(_, p)| Some(p.as_ref()?.1.len()))
            .sum();
        if total > COVER_BYTES {
            kept.clear();
        }
        kept.insert(key, (Instant::now(), picture.clone()));
        picture
    }

    async fn picture(&self, c: &Catalog, id: &str) -> Picture {
        let of = if let Some(p) = playlists::parse(id) {
            let path = match p {
                playlists::Id::Own(n) => format!("/api/playlists/{n}/picture"),
                playlists::Id::Auto(n) => format!("/api/autoplaylists/{n}/picture"),
            };
            if let Some(own) = self.read_picture(&path).await {
                return Some(own);
            }
            let list = self.playlist(c, p).await.ok()?;
            // One song from each album, so the four differ.
            let mut albums: Vec<&str> = Vec::new();
            let mut songs = Vec::new();
            for s in list.songs.iter().filter_map(|id| c.song(*id)) {
                if !albums.contains(&s.album_id.as_str()) {
                    albums.push(&s.album_id);
                    songs.push(s.id);
                }
                if songs.len() == 8 {
                    break;
                }
            }
            Of::Four(songs)
        } else if let Some(a) = c.album(id) {
            Of::Songs(a.songs.iter().take(3).map(|&i| c.songs[i].id).collect())
        } else if let Some(a) = c.artist(id) {
            // Their newest releases first.
            let mut albums: Vec<_> = a.albums.iter().map(|&i| &c.albums[i]).collect();
            albums.sort_by(|x, y| y.released.cmp(&x.released));
            let first = albums.iter().filter_map(|al| al.songs.first());
            Of::Songs(first.take(3).map(|&i| c.songs[i].id).collect())
        } else {
            let id = crate::methods::song_id(id)?;
            Of::Songs(vec![c.song(id)?.id])
        };
        match of {
            Of::Songs(ids) => {
                for id in ids {
                    if let Some(p) = self.song_picture(id).await {
                        return Some(p);
                    }
                }
                None
            }
            Of::Four(ids) => {
                let mut found = Vec::new();
                for id in ids {
                    if let Some(p) = self.song_picture(id).await {
                        found.push(p);
                    }
                    if found.len() == 4 {
                        break;
                    }
                }
                if found.len() < 4 {
                    return found.into_iter().next();
                }
                tokio::task::spawn_blocking(move || {
                    let all: Vec<_> = found.iter().filter_map(|(_, d)| decode(d)).collect();
                    match all.len() {
                        4 => jpeg(&four(&all)),
                        _ => found.into_iter().next(),
                    }
                })
                .await
                .ok()?
            }
        }
    }

    async fn song_picture(&self, id: i64) -> Picture {
        self.read_picture(&format!("/api/tracks/{id}/cover")).await
    }

    /// Reads a picture from one of Murmur's routes, or from the site it
    /// points to.
    async fn read_picture(&self, path: &str) -> Picture {
        let mut path = path.to_string();
        for _ in 0..3 {
            let r = self.call("GET", &path, None).await.ok()?;
            if r.status().is_redirection() {
                let to = header_of(r.headers(), header::LOCATION)?.to_string();
                if to.starts_with("/api/") {
                    path = to;
                    continue;
                }
                return self.site_picture(&to).await;
            }
            if !r.status().is_success() {
                return None;
            }
            let mime = header_of(r.headers(), header::CONTENT_TYPE)?.to_string();
            let data = axum::body::to_bytes(r.into_body(), usize::MAX).await.ok()?;
            return picture_only(mime, data);
        }
        None
    }

    async fn site_picture(&self, url: &str) -> Picture {
        if !url.starts_with("https://") {
            return None;
        }
        let mut r = self.inner.media.http.get(url).send().await.ok()?;
        if !r.status().is_success() {
            return None;
        }
        let mime = header_of(r.headers(), header::CONTENT_TYPE)?.to_string();
        let mut data = Vec::new();
        while let Some(piece) = r.chunk().await.ok()? {
            data.extend_from_slice(&piece);
            if data.len() > MAX_PICTURE {
                return None;
            }
        }
        picture_only(mime, data.into())
    }
}

fn fresh(at: &Instant, p: &Picture) -> bool {
    at.elapsed()
        < match p {
            Some(_) => COVER_TIME,
            None => NO_COVER_TIME,
        }
}

/// Only what is a picture: never a page, whatever a site or a tag says.
fn picture_only(mime: String, data: Bytes) -> Picture {
    let ok = mime.starts_with("image/")
        && !mime.contains("svg")
        && !data.is_empty()
        && HeaderValue::from_str(&mime).is_ok();
    ok.then_some((mime, data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(part(None, 100), Part::Whole);
        assert_eq!(part(Some("bytes=0-"), 100), Part::Bytes(0, 99));
        assert_eq!(part(Some("bytes=10-19"), 100), Part::Bytes(10, 19));
        assert_eq!(part(Some("bytes=90-500"), 100), Part::Bytes(90, 99));
        assert_eq!(part(Some("bytes=-10"), 100), Part::Bytes(90, 99));
        assert_eq!(part(Some("bytes=-500"), 100), Part::Bytes(0, 99));
        assert_eq!(part(Some("bytes=100-"), 100), Part::Outside);
        assert_eq!(part(Some("bytes=0-"), 0), Part::Outside);
        assert_eq!(part(Some("bytes=-5"), 0), Part::Outside);
        for odd in [
            "bytes=5-1",
            "bytes=a-b",
            "items=0-1",
            "bytes=0-1,5-6",
            "bytes=5",
        ] {
            assert_eq!(part(Some(odd), 100), Part::Whole, "{odd}");
        }
    }

    fn how(query: &str, ext: &str, bitrate: Option<u32>) -> Option<(Codec, u32)> {
        convert(&Params::parse(Some(query), None), ext, bitrate).map(|c| (c.to, c.rate))
    }

    #[test]
    fn converts_only_when_asked() {
        assert_eq!(how("", "flac", Some(900)), None);
        assert_eq!(how("maxBitRate=0", "flac", Some(900)), None);
        assert_eq!(how("format=raw&maxBitRate=96", "flac", Some(900)), None);
        assert_eq!(how("format=mp3", "mp3", Some(320)), None);
        assert_eq!(how("maxBitRate=320", "mp3", Some(192)), None);
        assert_eq!(
            how("maxBitRate=128", "mp3", Some(192)),
            Some((Codec::Mp3, 128))
        );
        assert_eq!(
            how("format=opus&maxBitRate=96", "flac", Some(900)),
            Some((Codec::Opus, 96))
        );
        // Not above what the file has.
        assert_eq!(
            how("format=mp3", "opus", Some(130)),
            Some((Codec::Mp3, 130))
        );
        // A format it can't make: the file as it is.
        assert_eq!(how("format=flac", "wav", Some(1411)), None);
        assert!(how("timeOffset=30", "mp3", Some(192)).is_some());
        assert_eq!(how("maxBitRate=-5", "mp3", Some(192)), None);
    }

    #[test]
    fn ffmpeg_reads_only_a_file() {
        let c = Convert {
            to: Codec::Mp3,
            rate: 128,
            from: 0.0,
        };
        let a = ffmpeg_args(Path::new("-y http:x.mp3"), &c);
        let i = a.iter().position(|x| x == "-i").unwrap();
        assert_eq!(a[i + 1], "file:-y http:x.mp3");
    }

    #[test]
    fn fetched_songs_are_found_and_kept_few() {
        let d = tempfile::tempdir().unwrap();
        let at = |n: &str| d.path().join(n);
        for (i, n) in ["1-a.m4a", "2-b.m4a", "3-c.m4a"].iter().enumerate() {
            std::fs::write(at(n), [0u8; 100]).unwrap();
            let f = std::fs::File::options().append(true).open(at(n)).unwrap();
            f.set_modified(UNIX_EPOCH + Duration::from_secs(1000 * i as u64))
                .unwrap();
        }
        std::fs::write(at("4-d.m4a.part"), b"x").unwrap();
        assert_eq!(find(d.path(), "1-a"), Some(at("1-a.m4a")));
        assert_eq!(find(d.path(), "4-d"), None);
        assert_eq!(find(d.path(), "1"), None);
        tidy(d.path(), &at("1-a.m4a"), 210);
        assert!(at("1-a.m4a").exists(), "the one just asked for stays");
        assert!(!at("2-b.m4a").exists());
        assert!(at("3-c.m4a").exists());
    }

    #[test]
    fn pictures_fit() {
        let wide = jpeg(&image::RgbImage::new(320, 180).into()).unwrap();
        let (_, d) = fit(wide.0.clone(), wide.1.clone(), None);
        let p = decode(&d).unwrap();
        assert_eq!((p.width(), p.height()), (180, 180));
        let square = jpeg(&image::RgbImage::new(500, 500).into()).unwrap();
        let (_, d) = fit(square.0.clone(), square.1.clone(), Some(100));
        assert_eq!(decode(&d).unwrap().width(), 100);
        let (_, d) = fit(square.0, square.1.clone(), Some(900));
        assert_eq!(d, square.1, "never enlarged");
        assert!(picture_only("text/html".into(), Bytes::from("x")).is_none());
    }
}
