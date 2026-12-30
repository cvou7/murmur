//! Duplicates module: Find duplicates.
//!
//! Lists songs that are in the library more than once, sure copies apart
//! from maybes, for the user to merge into one song (core `merge`: plays,
//! rating, playlist places and links stay; a copy's file only goes to the
//! Recycle Bin when they ask for that) or to say they're different songs. When asked, it also listens to the files
//! ([`sound`]) and looks for the song behind each saved music video
//! ([`video`]). Nothing is merged or swapped on its own, and everything can
//! be undone.
//!
//! Depends only on `murmur-core`.

pub mod matching;
mod routes;
pub mod sound;
pub mod store;
pub mod video;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::tools::Tool;
use murmur_core::tracks::{self, Track};
use murmur_core::{tags, CoreContext, Database, Module, Tools};
use serde::Serialize;

use crate::matching::{Certainty, Reason, Sound};

pub const NAME: &str = "duplicates";

/// Files listened to at once: enough to be quick, few enough to keep
/// playing music smoothly meanwhile.
const LISTENERS: usize = 2;
/// The pause between questions to YouTube Music.
const VIDEO_GAP: Duration = Duration::from_secs(1);
/// This many failed questions in a row end the check.
const VIDEO_FAILURES: usize = 3;

/// A background job, as the page shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Progress {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    /// Why the last run ended early.
    pub error: Option<String>,
}

#[derive(Default)]
struct Job {
    progress: Mutex<Progress>,
    stop: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Job {
    /// Claims the job; false when it's running already.
    fn begin(&self, total: usize) -> bool {
        let mut p = lock(&self.progress);
        if p.running {
            return false;
        }
        self.stop.store(false, Ordering::SeqCst);
        *p = Progress {
            running: true,
            total,
            ..Default::default()
        };
        true
    }
    fn step(&self) {
        lock(&self.progress).done += 1;
    }
    fn end(&self, error: Option<String>) {
        let mut p = lock(&self.progress);
        p.running = false;
        p.error = error;
    }
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
    fn now(&self) -> Progress {
        lock(&self.progress).clone()
    }
}

/// What a file is, for choosing between copies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct FileFacts {
    pub size_bytes: Option<i64>,
    pub bitrate_kbps: Option<u32>,
    pub lossless: bool,
}

type Stamp = (i64, i64);

/// A song in a group.
#[derive(Debug, Clone, Serialize)]
pub struct Copy {
    pub track: Track,
    #[serde(flatten)]
    pub file: FileFacts,
    /// Saved by its music video rather than the song itself.
    pub is_video: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub certainty: Certainty,
    pub reason: Reason,
    /// The copy Murmur would keep: the user can pick another.
    pub keep: i64,
    pub songs: Vec<Copy>,
}

/// A saved music video and the song it could be swapped for.
#[derive(Debug, Clone, Serialize)]
pub struct VideoItem {
    pub track: Track,
    pub song: video::Suggestion,
    /// The song is in the library too: the two can be merged instead.
    pub have: Option<Track>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SoundStatus {
    #[serde(flatten)]
    pub progress: Progress,
    /// False without ffmpeg.
    pub available: bool,
    /// Files not listened to yet.
    pub waiting: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct VideoStatus {
    #[serde(flatten)]
    pub progress: Progress,
    /// Saved YouTube links not checked yet.
    pub waiting: usize,
}

#[derive(Clone)]
pub struct Duplicates {
    pub(crate) db: Arc<Database>,
    tools: Arc<Tools>,
    site: Arc<dyn video::Site>,
    /// Where copies' files go when the user asks for that with a merge.
    pub(crate) bin: Arc<dyn murmur_core::files::Bin>,
    listening: Arc<Job>,
    checking: Arc<Job>,
    /// Facts about files already read, while they don't change.
    facts: Arc<Mutex<HashMap<PathBuf, (Stamp, FileFacts)>>>,
}

fn lossless(path: &Path, props: &tags::AudioProps) -> bool {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext.as_deref() {
        Some("flac" | "wav" | "aiff" | "aif") => true,
        // ALAC in an .m4a has a bit depth; AAC doesn't.
        Some("m4a") => props.bit_depth.is_some_and(|b| b > 0),
        _ => false,
    }
}

/// The copy to keep: the one with a file, else one that can stream, the better file, the song rather
/// than its video, the one that knows its album, then the first one added.
fn pick(songs: &[Copy]) -> i64 {
    songs
        .iter()
        .max_by_key(|s| {
            let has_file = s.track.file_path.is_some() && !s.track.file_missing;
            (
                has_file,
                // No file, and no link or one its site took down: it can't play.
                has_file || (s.track.source_url.is_some() && !s.track.source_gone),
                s.file.lossless,
                s.file.bitrate_kbps.unwrap_or(0),
                !s.is_video,
                s.track
                    .album
                    .as_deref()
                    .is_some_and(|a| !a.trim().is_empty()),
                std::cmp::Reverse(s.track.id),
            )
        })
        .map_or(0, |s| s.track.id)
}

impl Duplicates {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Duplicates> {
        Self::with_site(
            ctx.db.clone(),
            ctx.tools.clone(),
            Arc::new(video::Live::new()?),
        )
    }

    pub fn with_site(
        db: Arc<Database>,
        tools: Arc<Tools>,
        site: Arc<dyn video::Site>,
    ) -> anyhow::Result<Duplicates> {
        db.migrate(NAME, store::MIGRATIONS)?;
        Ok(Duplicates {
            db,
            tools,
            site,
            bin: Arc::new(murmur_core::files::SystemBin),
            listening: Default::default(),
            checking: Default::default(),
            facts: Default::default(),
        })
    }

    /// Another bin (tests).
    pub fn with_bin(mut self, bin: Arc<dyn murmur_core::files::Bin>) -> Duplicates {
        self.bin = bin;
        self
    }

    fn ffmpeg(&self) -> Result<PathBuf, String> {
        self.tools.find(Tool::Ffmpeg, None).map(|l| l.path)
    }

    fn facts(&self, track: &Track) -> FileFacts {
        let Some(path) = track.file_path.as_deref().map(PathBuf::from) else {
            return FileFacts::default();
        };
        let Some(stamp) = store::stamp(&path) else {
            return FileFacts::default();
        };
        if let Some((s, f)) = lock(&self.facts).get(&path) {
            if *s == stamp {
                return *f;
            }
        }
        let props = tags::audio_props(&path).unwrap_or_default();
        let f = FileFacts {
            size_bytes: Some(stamp.0),
            bitrate_kbps: props.bitrate_kbps,
            lossless: lossless(&path, &props),
        };
        lock(&self.facts).insert(path, (stamp, f));
        f
    }

    /// Every group of copies. Reads files' properties: run it off the async
    /// threads.
    pub fn groups(&self) -> rusqlite::Result<Vec<Group>> {
        let (songs, dismissed, sounds, videos) = {
            let conn = self.db.conn();
            let songs = store::songs(&conn)?;
            let sounds = store::sounds(&conn, &songs)?;
            (
                songs,
                store::dismissed(&conn)?,
                sounds,
                store::video_songs(&conn)?,
            )
        };
        // Fingerprints of the songs that are compared, read when needed. One
        // made from a file that has changed since says nothing.
        let prints: RefCell<HashMap<i64, Option<Vec<u32>>>> = Default::default();
        let load = |s: &matching::Song| {
            if prints.borrow().contains_key(&s.id) {
                return;
            }
            let print = s.print.as_ref().and_then(|_| {
                let now = store::stamp(Path::new(s.file_path.as_deref()?))?;
                store::print_of(&self.db.conn(), s.id, now).ok().flatten()
            });
            prints.borrow_mut().insert(s.id, print);
        };
        let compare = |a: &matching::Song, b: &matching::Song| {
            load(a);
            load(b);
            let p = prints.borrow();
            let d = match (&p[&a.id], &p[&b.id]) {
                (Some(x), Some(y)) => sound::difference(x, y),
                _ => None,
            };
            match d {
                Some(d) if d <= sound::SAME => Sound::Same,
                Some(d) if d >= sound::DIFFERENT => Sound::Different,
                _ => Sound::Unknown,
            }
        };
        let found = matching::find(&songs, &dismissed, &sounds, compare);
        let mut out = Vec::with_capacity(found.len());
        for g in found {
            let mut copies = Vec::with_capacity(g.ids.len());
            for id in &g.ids {
                let track = tracks::get(&self.db.conn(), *id)?;
                if let Some(track) = track {
                    copies.push(Copy {
                        file: self.facts(&track),
                        is_video: videos.contains(id),
                        track,
                    });
                }
            }
            if copies.len() > 1 {
                out.push(Group {
                    certainty: g.certainty,
                    reason: g.reason,
                    keep: pick(&copies),
                    songs: copies,
                });
            }
        }
        Ok(out)
    }

    /// Files that still need listening to: (id, path, stamp).
    fn unheard(&self) -> rusqlite::Result<Vec<(i64, PathBuf, Stamp)>> {
        let files = store::files(&self.db.conn())?;
        Ok(files
            .into_iter()
            .filter_map(|(id, path, had)| {
                let path = PathBuf::from(path);
                let now = store::stamp(&path)?;
                (had != Some(now)).then_some((id, path, now))
            })
            .collect())
    }

    pub fn sound_status(&self) -> rusqlite::Result<SoundStatus> {
        let progress = self.listening.now();
        // While it runs, what's left is in the progress.
        let waiting = if progress.running {
            progress.total - progress.done.min(progress.total)
        } else {
            self.unheard()?.len()
        };
        Ok(SoundStatus {
            progress,
            available: self.ffmpeg().is_ok(),
            waiting,
        })
    }

    pub fn video_status(&self) -> rusqlite::Result<VideoStatus> {
        Ok(VideoStatus {
            progress: self.checking.now(),
            waiting: store::unchecked_videos(&self.db.conn())?.len(),
        })
    }

    /// Listens to every file that hasn't been, in the background, then notes
    /// which hold the same recording. Files are only read.
    pub async fn listen(&self) -> Result<(), String> {
        let ffmpeg = self.ffmpeg()?;
        let me = self.clone();
        let files = tokio::task::spawn_blocking(move || me.unheard())
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        if !self.listening.begin(files.len()) {
            return Ok(());
        }
        let me = self.clone();
        tokio::spawn(async move {
            let queue = Arc::new(Mutex::new(VecDeque::from(files)));
            let workers: Vec<_> = (0..LISTENERS)
                .map(|_| {
                    let (me, queue, ffmpeg) = (me.clone(), queue.clone(), ffmpeg.clone());
                    tokio::spawn(async move {
                        while !me.listening.stopping() {
                            let Some((id, path, stamp)) = lock(&queue).pop_front() else {
                                break;
                            };
                            let print = sound::listen(&ffmpeg, &path).await.unwrap_or_else(|e| {
                                // Kept as "nothing to compare", until the file changes.
                                tracing::debug!(file = %path.display(), "not fingerprinted: {e:#}");
                                Vec::new()
                            });
                            if let Err(e) = store::save_print(&me.db.conn(), id, stamp, &print) {
                                tracing::warn!("couldn't save a fingerprint: {e}");
                            }
                            me.listening.step();
                        }
                    })
                })
                .collect();
            for w in workers {
                let _ = w.await;
            }
            let him = me.clone();
            let compared = tokio::task::spawn_blocking(move || him.compare_all()).await;
            let error = match compared {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(e.to_string()),
                Err(e) => Some(e.to_string()),
            };
            if let Some(e) = &error {
                tracing::warn!("couldn't compare fingerprints: {e}");
            }
            me.listening.end(error);
        });
        Ok(())
    }

    /// Finds the fingerprints that are the same recording, among songs of
    /// about the same length.
    fn compare_all(&self) -> rusqlite::Result<()> {
        let prints = store::prints(&self.db.conn())?;
        let mut pairs = Vec::new();
        for (i, a) in prints.iter().enumerate() {
            for b in &prints[i + 1..] {
                if b.duration - a.duration > matching::LOOSE_LENGTH {
                    break;
                }
                if sound::same(&a.print, &b.print) {
                    pairs.push((a.hash.clone(), b.hash.clone()));
                }
            }
        }
        store::save_sounds(&self.db.conn(), &pairs)
    }

    pub fn stop_listening(&self) {
        self.listening.stop.store(true, Ordering::SeqCst);
    }

    /// Asks YouTube Music about every saved YouTube link not asked about
    /// yet, one at a time in the background.
    pub fn check_videos(&self) -> Result<(), String> {
        let todo = store::unchecked_videos(&self.db.conn()).map_err(|e| e.to_string())?;
        if !self.checking.begin(todo.len()) {
            return Ok(());
        }
        let me = self.clone();
        tokio::spawn(async move {
            let mut failed = 0;
            let mut error = None;
            for (id, video_id) in todo {
                if me.checking.stopping() {
                    break;
                }
                // Removed since the check began: nothing to ask.
                let here = tracks::get(&me.db.conn(), id).ok().flatten().is_some();
                if here {
                    let r = video::check(me.site.as_ref(), &video_id).await;
                    match r {
                        Ok(c) => {
                            failed = 0;
                            if let Err(e) = store::save_video(&me.db.conn(), id, &video_id, &c) {
                                tracing::warn!("couldn't save a checked video: {e}");
                            }
                        }
                        Err(e) => {
                            tracing::warn!("couldn't check a saved video: {e:#}");
                            failed += 1;
                            if failed >= VIDEO_FAILURES {
                                error = Some(
                                    "YouTube Music isn't answering. Try again later; what's checked is kept."
                                        .to_string(),
                                );
                                break;
                            }
                        }
                    }
                }
                me.checking.step();
                tokio::time::sleep(VIDEO_GAP).await;
            }
            me.checking.end(error);
        });
        Ok(())
    }

    pub fn stop_checking(&self) {
        self.checking.stop.store(true, Ordering::SeqCst);
    }

    pub fn videos(&self) -> rusqlite::Result<Vec<VideoItem>> {
        let conn = self.db.conn();
        let mut out = Vec::new();
        for (id, song) in store::suggestions(&conn)? {
            let Some(track) = tracks::get(&conn, id)? else {
                continue;
            };
            let have = tracks::find_song(&conn, "youtube", Some(&song.video_id), Some(&song.url))?
                .filter(|t| t.id != id);
            out.push(VideoItem { track, song, have });
        }
        Ok(out)
    }
}

impl Module for Duplicates {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async {
            ModuleHealth {
                ok: true,
                details: serde_json::json!({ "can_listen": self.ffmpeg().is_ok() }),
            }
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            self.stop_listening();
            self.stop_checking();
        })
    }
}
