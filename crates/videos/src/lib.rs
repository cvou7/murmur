//! Videos module: a song's official music video, in full screen.
//!
//! A song is looked up only when it's on screen, on YouTube Music, and the
//! answer is kept. The video plays with its own sound: nothing here touches
//! the library, the queue, plays or scrobbles.
//!
//! Depends only on `murmur-core`.

pub mod about;
pub mod align;
pub mod find;
mod proxy;
pub mod resolve;
mod routes;
pub mod store;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use murmur_core::audio;
use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::tools::Tool;
use murmur_core::ytmusic::{self, Site, VIDEOS};
use murmur_core::{CoreContext, Database, Module, Tools};
use serde_json::{json, Value};

use crate::about::{About, OEmbed};
use crate::align::Segment;
use crate::find::Song;
use crate::resolve::{Resolver, Streams, VideosConfig, YtDlp};

pub const NAME: &str = "videos";

/// After a question YouTube Music didn't answer, none is asked for this long.
const REST: Duration = Duration::from_secs(5 * 60);
/// Videos opened lately whose addresses are kept.
const OPEN: usize = 4;
/// The most uploads of one search whose real titles are read.
const CHECKS: usize = 4;
/// The most of a song or video that's listened to, in seconds and bytes.
const LISTEN: u32 = 20 * 60;
const MOST_BYTES: u64 = 200 * 1024 * 1024;

/// A song to find a video for.
#[derive(Debug, Clone)]
pub struct Wanted {
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    /// Its link, cleaned, when it has one.
    pub url: Option<String>,
    /// Its file on this PC, when it has one.
    pub file: Option<PathBuf>,
}

impl Wanted {
    fn key(&self) -> String {
        format!(
            "{}\n{}\n{}",
            self.url.as_deref().unwrap_or(""),
            self.title.to_lowercase(),
            self.artist.as_deref().unwrap_or("").to_lowercase(),
        )
    }

    /// The song's video id on YouTube, when its link is one.
    fn youtube_id(&self) -> Option<String> {
        let clean = murmur_core::source_url::clean(self.url.as_deref()?).ok()?;
        (clean.site.source() == "youtube")
            .then_some(clean.source_id)
            .flatten()
    }
}

#[derive(Clone)]
pub struct Videos {
    pub(crate) db: Arc<Database>,
    tools: Arc<Tools>,
    site: Arc<dyn Site>,
    about: Arc<dyn About>,
    resolver: Arc<dyn Resolver>,
    pub(crate) http: reqwest::Client,
    /// One song is asked about at a time.
    asking: Arc<tokio::sync::Mutex<()>>,
    resting: Arc<Mutex<Option<Instant>>>,
    open: Arc<Mutex<VecDeque<Open>>>,
    /// One video is lined up at a time.
    listening: Arc<tokio::sync::Mutex<()>>,
    /// Waveforms of videos heard lately, by video id.
    waveforms: Arc<Mutex<Kept>>,
}

/// Video ids and their waveforms, newest first.
type Kept = VecDeque<(String, Vec<u8>)>;

/// How many videos' waveforms are kept in memory.
const WAVEFORMS: usize = 10;

/// A temporary file this module made, removed when done with.
struct Fetched(PathBuf);

impl Drop for Fetched {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct Open {
    token: String,
    video_id: String,
    streams: Streams,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Videos {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Videos> {
        let config: VideosConfig = ctx.config.module_section(NAME)?;
        let resolver = YtDlp {
            tools: ctx.tools.clone(),
            config,
        };
        Self::with(
            ctx.db.clone(),
            ctx.tools.clone(),
            Arc::new(ytmusic::Live::new()?),
            Arc::new(OEmbed::new()?),
            Arc::new(resolver),
        )
    }

    pub fn with(
        db: Arc<Database>,
        tools: Arc<Tools>,
        site: Arc<dyn Site>,
        about: Arc<dyn About>,
        resolver: Arc<dyn Resolver>,
    ) -> anyhow::Result<Videos> {
        db.migrate(NAME, store::MIGRATIONS)?;
        Ok(Videos {
            db,
            tools,
            site,
            about,
            resolver,
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(15))
                .read_timeout(Duration::from_secs(30))
                .build()?,
            asking: Default::default(),
            resting: Default::default(),
            open: Default::default(),
            listening: Default::default(),
            waveforms: Default::default(),
        })
    }

    /// The song's video id, or None when it has none (or the site can't say
    /// right now, which isn't kept).
    pub async fn find(&self, wanted: Wanted) -> anyhow::Result<Option<String>> {
        let key = wanted.key();
        let _one = self.asking.lock().await;
        if let Some(known) = store::get(&self.db.conn(), &key)? {
            return Ok(known);
        }
        if lock(&self.resting).is_some_and(|t| t.elapsed() < REST) {
            return Ok(None);
        }
        match self.ask(&wanted).await {
            Ok(found) => {
                store::put(&self.db.conn(), &key, found.as_deref())?;
                Ok(found)
            }
            Err(e) => {
                tracing::warn!("videos: {e:#}");
                *lock(&self.resting) = Some(Instant::now());
                Ok(None)
            }
        }
    }

    async fn ask(&self, wanted: &Wanted) -> anyhow::Result<Option<String>> {
        let mut song = Song {
            title: wanted.title.clone(),
            artist: wanted.artist.clone(),
            duration: wanted.duration,
            pages: Vec::new(),
        };
        if let Some(id) = wanted.youtube_id() {
            let answer: Value = self.site.player(id.clone()).await?;
            if let Some(p) = ytmusic::read_player(&answer, &id) {
                song.pages = p.pages;
            }
            // The saved link is the official video itself.
            if ytmusic::kind_of(&answer, &id) == Some("MUSIC_VIDEO_TYPE_OMV")
                && self.genuine(&id, &song).await?
            {
                return Ok(Some(id));
            }
        }
        let first_artist = song
            .artist
            .as_deref()
            .and_then(|a| a.split([';', ',']).next())
            .unwrap_or("")
            .trim()
            .to_string();
        if song.title.trim().is_empty() || first_artist.is_empty() {
            return Ok(None);
        }
        let query = format!("{} {first_artist}", song.title);
        // The top result is often the video; the Videos search finds others.
        for filter in [None, Some(VIDEOS)] {
            let answer = self.site.search(query.clone(), filter).await?;
            if !find::answered(&answer) {
                anyhow::bail!("the search found nothing at all");
            }
            for id in find::candidates(&answer, &song).into_iter().take(CHECKS) {
                if self.genuine(&id, &song).await? {
                    return Ok(Some(id));
                }
            }
        }
        Ok(None)
    }

    async fn genuine(&self, id: &str, song: &Song) -> anyhow::Result<bool> {
        Ok(self
            .about
            .about(id.to_string())
            .await?
            .is_some_and(|(title, channel)| find::genuine(&title, &channel, song)))
    }

    /// Reads the video's addresses and returns the token they're served by,
    /// and whether the sound is apart from the picture.
    pub async fn open(&self, video_id: &str) -> anyhow::Result<(String, bool)> {
        let streams = match self.resolver.streams(video_id.to_string()).await {
            Ok(s) => s,
            Err(e) => {
                store::forget(&self.db.conn(), video_id)?;
                return Err(e);
            }
        };
        let apart = streams.audio.is_some();
        // Not guessable by a web page that might ask this server for it.
        let seed = format!(
            "{}{video_id}{:?}",
            streams.video.url,
            std::time::SystemTime::now()
        );
        let token = format!("{:x}", md5::compute(seed));
        let mut open = lock(&self.open);
        open.push_back(Open {
            token: token.clone(),
            video_id: video_id.to_string(),
            streams,
        });
        while open.len() > OPEN {
            open.pop_front();
        }
        Ok((token, apart))
    }

    /// Where the open video's sound has the song, so the muted picture can
    /// follow it. Empty when it can't be told (or the song has no sound to
    /// compare with: a stream that isn't from YouTube). None when `token`
    /// is no open video.
    pub async fn timing(
        &self,
        token: &str,
        wanted: Wanted,
    ) -> anyhow::Result<Option<Vec<Segment>>> {
        let opened = lock(&self.open)
            .iter()
            .find(|o| o.token == token)
            .map(|o| (o.video_id.clone(), o.streams.clone()));
        let Some((video_id, streams)) = opened else {
            return Ok(None);
        };
        let key = wanted.key();
        let _one = self.listening.lock().await;
        if let Some(had) = store::timing(&self.db.conn(), &key, &video_id)? {
            return Ok(Some(serde_json::from_str(&had)?));
        }
        let file = wanted.file.clone().filter(|f| f.is_file());
        let song_stream = match (&file, wanted.youtube_id()) {
            (Some(_), _) => None,
            (None, Some(id)) => {
                let s = self.resolver.streams(id).await?;
                Some(s.audio.unwrap_or(s.video))
            }
            (None, None) => return Ok(Some(Vec::new())),
        };
        let ffmpeg = self
            .tools
            .find(Tool::Ffmpeg, None)
            .map_err(anyhow::Error::msg)?
            .path;
        let video_stream = streams.audio.unwrap_or(streams.video);
        let fetched = self.fetch(&video_stream).await?;
        let video = audio::decode(&ffmpeg, &fetched.0, align::RATE, LISTEN).await?;
        // The same download draws the waveform; failing that only costs the
        // shape, and it's asked for again on its own.
        if let Ok(shape) = audio::waveform(&ffmpeg, &fetched.0).await {
            self.keep_waveform(&video_id, shape);
        }
        drop(fetched);
        let song = match (file, song_stream) {
            (Some(f), _) => audio::decode(&ffmpeg, &f, align::RATE, LISTEN).await?,
            (None, Some(s)) => self.listen_to(&ffmpeg, &s).await?,
            (None, None) => Vec::new(),
        };
        let segments = tokio::task::spawn_blocking(move || {
            anyhow::Ok(align::align(&align::print(&song)?, &align::print(&video)?))
        })
        .await??;
        store::put_timing(
            &self.db.conn(),
            &key,
            &video_id,
            &serde_json::to_string(&segments)?,
        )?;
        Ok(Some(segments))
    }

    /// The open video's own waveform, or None when it's closed. Lining it up
    /// already hears it; otherwise it's heard now.
    pub async fn waveform(&self, token: &str) -> anyhow::Result<Option<Vec<u8>>> {
        let opened = lock(&self.open)
            .iter()
            .find(|o| o.token == token)
            .map(|o| (o.video_id.clone(), o.streams.clone()));
        let Some((video_id, streams)) = opened else {
            return Ok(None);
        };
        let _one = self.listening.lock().await;
        let had = lock(&self.waveforms)
            .iter()
            .find(|(id, _)| *id == video_id)
            .map(|(_, p)| p.clone());
        if let Some(had) = had {
            return Ok(Some(had));
        }
        let ffmpeg = self
            .tools
            .find(Tool::Ffmpeg, None)
            .map_err(anyhow::Error::msg)?
            .path;
        let stream = streams.audio.unwrap_or(streams.video);
        let fetched = self.fetch(&stream).await?;
        let heard = audio::waveform(&ffmpeg, &fetched.0).await?;
        self.keep_waveform(&video_id, heard.clone());
        Ok(Some(heard))
    }

    fn keep_waveform(&self, video_id: &str, peaks: Vec<u8>) {
        let mut kept = lock(&self.waveforms);
        kept.retain(|(id, _)| id != video_id);
        kept.push_front((video_id.to_owned(), peaks));
        kept.truncate(WAVEFORMS);
    }

    /// Fetches a stream's sound to a file of its own, deleted when dropped.
    async fn fetch(&self, stream: &resolve::Stream) -> anyhow::Result<Fetched> {
        let name = format!(
            "murmur-video-{:x}",
            md5::compute(format!("{}{:?}", stream.url, Instant::now()))
        );
        let file = Fetched(std::env::temp_dir().join(name));
        proxy::save(&self.http, stream, &file.0, MOST_BYTES).await?;
        Ok(file)
    }

    async fn listen_to(&self, ffmpeg: &Path, stream: &resolve::Stream) -> anyhow::Result<Vec<i16>> {
        let file = self.fetch(stream).await?;
        audio::decode(ffmpeg, &file.0, align::RATE, LISTEN).await
    }

    pub(crate) fn stream(&self, token: &str, part: &str) -> Option<resolve::Stream> {
        let open = lock(&self.open);
        let s = &open.iter().find(|o| o.token == token)?.streams;
        match part {
            "video" => Some(s.video.clone()),
            "audio" => s.audio.clone(),
            _ => None,
        }
    }
}

impl Module for Videos {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let yt_dlp = self.tools.find(Tool::YtDlp, None);
            ModuleHealth {
                ok: yt_dlp.is_ok(),
                details: json!({ "yt_dlp": yt_dlp.err() }),
            }
        })
    }
}
