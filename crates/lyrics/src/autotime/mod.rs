//! Timing lyrics automatically: for a song with a file and words
//! but no times, this PC takes the singing out, listens to it and gives each
//! line the moment it starts. Lines it isn't sure of get none.
//!
//! Nothing here runs or downloads on its own: the user asks, for one song at
//! a time. Nothing is saved either: the times go back to the lyrics editor,
//! which the user saves.

pub mod align;
pub mod files;
pub mod run;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use murmur_core::tools::{Tool, Tools};
use serde::Serialize;

pub use align::Hearing;
pub use files::{catalog, Files, FilesInfo};

/// The song being timed, for showing outside its editor.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct About {
    pub track_id: Option<i64>,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Current {
    pub song: About,
    /// `running`, `done` or `failed`.
    pub state: &'static str,
    /// 0 to 1.
    pub progress: f32,
}

/// One song being timed, or just done.
struct Job {
    number: u64,
    /// The song's key.
    song: String,
    about: About,
    /// The words it's timing, so the times can't land on other ones.
    lines: Vec<String>,
    stop: Arc<AtomicBool>,
    progress: f32,
    /// The times, or why there are none; `None` while it runs.
    result: Option<Result<Vec<Option<f64>>, String>>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct JobInfo {
    /// `running`, `done` or `failed`.
    pub state: &'static str,
    /// 0 to 1.
    pub progress: f32,
    pub lines: Vec<String>,
    /// One per line, `null` where it isn't sure.
    pub times: Vec<Option<f64>>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Status {
    pub files: FilesInfo,
    /// Another song is being timed.
    pub busy: bool,
    /// This song's run, if it has one.
    pub job: Option<JobInfo>,
}

#[derive(Clone)]
pub struct AutoTiming {
    pub files: Files,
    /// Finds ffmpeg; `None` when there's nothing to run with (tests).
    tools: Option<Arc<Tools>>,
    job: Arc<Mutex<Option<Job>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl AutoTiming {
    pub fn new(files: Files, tools: Option<Arc<Tools>>) -> AutoTiming {
        AutoTiming {
            files,
            tools,
            job: Default::default(),
        }
    }

    /// Off: nowhere to keep files, nothing to run.
    pub fn none() -> AutoTiming {
        AutoTiming::new(Files::new(None, catalog()), None)
    }

    pub fn status(&self, song: &str) -> Status {
        let job = lock(&self.job);
        let running = |j: &Job| j.result.is_none();
        Status {
            files: self.files.info(None),
            busy: job.as_ref().is_some_and(|j| running(j) && j.song != song),
            job: job.as_ref().filter(|j| j.song == song).map(|j| {
                let (state, times, error) = match &j.result {
                    None => ("running", Vec::new(), None),
                    Some(Ok(t)) => ("done", t.clone(), None),
                    Some(Err(e)) => ("failed", Vec::new(), Some(e.clone())),
                };
                JobInfo {
                    state,
                    progress: j.progress,
                    lines: j.lines.clone(),
                    times,
                    error,
                }
            }),
        }
    }

    /// The run there is, running or waiting to be looked at.
    pub fn current(&self) -> Option<Current> {
        lock(&self.job).as_ref().map(|j| Current {
            song: j.about.clone(),
            state: match j.result {
                None => "running",
                // A run that was sure of no line timed nothing.
                Some(Ok(ref t)) if t.iter().all(Option::is_none) => "failed",
                Some(Ok(_)) => "done",
                Some(Err(_)) => "failed",
            },
            progress: j.progress,
        })
    }

    /// Starts timing a song's lines in the background.
    pub fn start(
        &self,
        song: String,
        about: About,
        file: PathBuf,
        lines: Vec<String>,
    ) -> Result<(), String> {
        let words: Vec<&str> = lines.iter().map(String::as_str).collect();
        if !self.files.installed(Hearing::of(&words)) {
            return Err("download what it needs first".into());
        }
        if !file.is_file() {
            return Err("the song's file isn't there".into());
        }
        let ffmpeg = self
            .tools
            .as_ref()
            .ok_or("nothing to run it with")?
            .find(Tool::Ffmpeg, None)?
            .path;
        let mut job = lock(&self.job);
        if job.as_ref().is_some_and(|j| j.result.is_none()) {
            return Err("a song is already being timed".into());
        }
        let number = job.as_ref().map_or(1, |j| j.number + 1);
        let stop = Arc::new(AtomicBool::new(false));
        *job = Some(Job {
            number,
            song,
            about,
            lines: lines.clone(),
            stop: stop.clone(),
            progress: 0.0,
            result: None,
        });
        drop(job);
        let me = self.clone();
        std::thread::Builder::new()
            .name("auto-timing".into())
            .spawn(move || {
                let progress = |done: f32| {
                    if let Some(j) = lock(&me.job).as_mut().filter(|j| j.number == number) {
                        j.progress = done;
                    }
                };
                let watch = run::Watch {
                    stop: &stop,
                    progress: &progress,
                };
                let words: Vec<&str> = lines.iter().map(String::as_str).collect();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run::time_lines(&me.files, &ffmpeg, &file, &words, &watch)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("something broke while timing")));
                let result = result.map_err(|e| {
                    tracing::info!(error = %format!("{e:#}"), "auto-timing ended");
                    format!("{e:#}")
                });
                if let Some(j) = lock(&me.job).as_mut().filter(|j| j.number == number) {
                    j.progress = 1.0;
                    j.result = Some(result);
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Stops the song's run, or forgets its result. A stopped run finishes
    /// its current piece first; until then another can't start.
    pub fn stop(&self, song: &str) {
        let mut job = lock(&self.job);
        match job.as_mut() {
            Some(j) if j.song == song && j.result.is_none() => {
                j.stop.store(true, Ordering::Relaxed);
                // Kept until it ends, under no song.
                j.song.clear();
            }
            Some(j) if j.song == song => *job = None,
            _ => {}
        }
    }

    /// Stops any run and deletes the downloaded files.
    pub fn remove_files(&self) -> anyhow::Result<()> {
        if let Some(j) = lock(&self.job).as_ref() {
            j.stop.store(true, Ordering::Relaxed);
        }
        self.files.remove()
    }
}
