//! Translating a song in the background: one song at a time, on a few threads
//! that give way to everything else, and only while someone keeps asking how
//! far it is. Asking never waits for it: the app's window has few connections
//! to the backend, and held ones keep everything else in it from loading.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::Serialize;

/// Lines a thread takes at a time. More would be a little quicker in all, but
/// the first ones would show later.
const BATCH: usize = 4;
const THREADS: usize = 4;
/// Not asked about for this long, the song has changed or the lyrics were
/// closed. A hidden window still asks every second.
const UNWATCHED: Duration = Duration::from_secs(3);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A line to translate, wherever it's sung.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub text: String,
    /// How many of the route's models it doesn't need.
    pub skip: usize,
    /// The shown lines it's the text of.
    pub at: Vec<usize>,
}

/// How far a song's translation is.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Progress {
    /// Which run it is, to ask again by.
    pub id: u64,
    /// `working`, `ready` or `failed`.
    pub state: &'static str,
    /// One per shown line, empty while it isn't done or needs nothing.
    pub lines: Vec<String>,
    pub done: usize,
    pub total: usize,
    pub error: Option<String>,
}

struct Job {
    id: u64,
    /// What it translates into what: the same again joins it.
    key: String,
    progress: Mutex<Progress>,
    asked: Mutex<Instant>,
    stopped: AtomicBool,
}

impl Job {
    /// Someone wants to know, so it goes on. `None` once it was stopped.
    fn ask(&self) -> Option<Progress> {
        let mut asked = lock(&self.asked);
        if self.stopped.load(Ordering::Relaxed) {
            return None;
        }
        *asked = Instant::now();
        Some(lock(&self.progress).clone())
    }

    fn goes_on(&self, unwatched: Duration) -> bool {
        let asked = lock(&self.asked);
        if asked.elapsed() > unwatched {
            self.stopped.store(true, Ordering::Relaxed);
        }
        !self.stopped.load(Ordering::Relaxed)
    }

    fn fail(&self, error: String) {
        let mut p = lock(&self.progress);
        p.state = "failed";
        p.error.get_or_insert(error);
    }

    fn work(&self, items: &[Item], unwatched: Duration, run: &Run) {
        let next = AtomicUsize::new(0);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let threads = (cores / 2)
            .clamp(1, THREADS)
            .min(items.len().div_ceil(BATCH));
        let work = || {
            give_way();
            while self.goes_on(unwatched) && lock(&self.progress).state == "working" {
                let from = next.fetch_add(BATCH, Ordering::Relaxed);
                let Some(batch) = items.get(from..).filter(|b| !b.is_empty()) else {
                    break;
                };
                let batch = &batch[..batch.len().min(BATCH)];
                match run(batch) {
                    Ok(lines) => {
                        let mut p = lock(&self.progress);
                        for (item, line) in batch.iter().zip(lines) {
                            for &i in &item.at {
                                p.lines[i].clone_from(&line);
                            }
                        }
                        p.done += batch.len();
                    }
                    Err(e) => self.fail(format!("{e:#}")),
                }
            }
        };
        let broken = std::thread::scope(|s| {
            let threads: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
            threads.into_iter().filter_map(|t| t.join().err()).count()
        });
        if broken > 0 {
            self.fail("the translation stopped unexpectedly".into());
        }
        let mut p = lock(&self.progress);
        if p.state == "working" && p.done == p.total {
            p.state = "ready";
        }
        if let Some(e) = &p.error {
            tracing::warn!(error = %e, "couldn't translate the lyrics");
        }
    }
}

/// Translates a few lines: one for each, in their order.
pub type Run = dyn Fn(&[Item]) -> Result<Vec<String>> + Send + Sync;

/// The song being translated, if any.
#[derive(Clone)]
pub struct Jobs {
    current: Arc<Mutex<Option<Arc<Job>>>>,
    ids: Arc<AtomicU64>,
    unwatched: Duration,
}

impl Default for Jobs {
    fn default() -> Jobs {
        Jobs {
            current: Default::default(),
            ids: Default::default(),
            unwatched: UNWATCHED,
        }
    }
}

impl Jobs {
    /// Starts on these, instead of the song before; `lines` holds what's known
    /// already. The same song again joins the run it has.
    pub fn start(
        &self,
        key: String,
        lines: Vec<String>,
        items: Vec<Item>,
        run: Arc<Run>,
    ) -> Result<Progress> {
        let mut current = lock(&self.current);
        if let Some(job) = current.as_ref().filter(|j| j.key == key) {
            if let Some(p) = job.ask().filter(|p| p.state != "failed") {
                return Ok(p);
            }
        }
        let id = self.ids.fetch_add(1, Ordering::Relaxed) + 1;
        let progress = Progress {
            id,
            state: "working",
            lines,
            done: 0,
            total: items.len(),
            error: None,
        };
        let job = Arc::new(Job {
            id,
            key,
            progress: Mutex::new(progress.clone()),
            asked: Mutex::new(Instant::now()),
            stopped: AtomicBool::new(false),
        });
        if let Some(before) = current.replace(job.clone()) {
            before.stopped.store(true, Ordering::Relaxed);
        }
        let unwatched = self.unwatched;
        std::thread::Builder::new()
            .name("translate".into())
            .spawn(move || job.work(&items, unwatched, &*run))?;
        Ok(progress)
    }

    /// How far a run is; `None` when it was stopped, for another song or
    /// because nobody asked for a while.
    pub fn progress(&self, id: u64) -> Option<Progress> {
        let job = lock(&self.current).clone().filter(|j| j.id == id)?;
        job.ask()
    }
}

/// Playing, drawing and everything else on the PC goes before this thread.
fn give_way() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        // SAFETY: the handle is this thread's own and needs no closing. If it
        // fails, the thread stays as it was.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(n: usize) -> Vec<Item> {
        (0..n)
            .map(|i| Item {
                text: i.to_string(),
                skip: 0,
                at: vec![i],
            })
            .collect()
    }

    fn slow(times: Arc<AtomicUsize>) -> Arc<Run> {
        Arc::new(move |batch: &[Item]| {
            times.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(30));
            Ok(batch.iter().map(|i| format!("<{}>", i.text)).collect())
        })
    }

    fn until_settled(jobs: &Jobs, id: u64) -> Progress {
        for _ in 0..500 {
            let p = jobs.progress(id).expect("still going");
            if p.state != "working" {
                return p;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("never finished");
    }

    fn start(jobs: &Jobs, key: &str, n: usize, run: Arc<Run>) -> Progress {
        jobs.start(key.into(), vec![String::new(); n], items(n), run)
            .unwrap()
    }

    #[test]
    fn answers_at_once_and_finishes_while_asked_about() {
        let jobs = Jobs::default();
        let p = start(&jobs, "a", 10, slow(Default::default()));
        assert_eq!((p.state, p.done, p.total), ("working", 0, 10));
        let p = until_settled(&jobs, p.id);
        assert_eq!((p.state, p.done), ("ready", 10));
        assert_eq!(p.lines[9], "<9>");
    }

    #[test]
    fn the_same_song_joins_its_run_and_another_replaces_it() {
        let jobs = Jobs::default();
        let times = Arc::new(AtomicUsize::new(0));
        let a = start(&jobs, "a", 400, slow(times.clone()));
        assert_eq!(start(&jobs, "a", 400, slow(times.clone())).id, a.id);
        let b = start(&jobs, "b", 4, slow(Default::default()));
        assert!(jobs.progress(a.id).is_none(), "the song before is let go");
        assert_eq!(until_settled(&jobs, b.id).state, "ready");
        std::thread::sleep(Duration::from_millis(60));
        let then = times.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(times.load(Ordering::Relaxed), then, "and does no more work");
    }

    #[test]
    fn stops_when_nobody_asks() {
        let jobs = Jobs {
            unwatched: Duration::from_millis(50),
            ..Default::default()
        };
        let times = Arc::new(AtomicUsize::new(0));
        let p = start(&jobs, "a", 400, slow(times.clone()));
        std::thread::sleep(Duration::from_millis(250));
        assert!(jobs.progress(p.id).is_none());
        assert!(times.load(Ordering::Relaxed) < 40);
        // Asked for anew, it starts over.
        assert_ne!(start(&jobs, "a", 4, slow(times)).id, p.id);
    }

    #[test]
    fn a_failure_is_said_and_can_be_tried_again() {
        let jobs = Jobs::default();
        let p = start(&jobs, "a", 8, Arc::new(|_| anyhow::bail!("no model")));
        let p = until_settled(&jobs, p.id);
        assert_eq!((p.state, p.error.as_deref()), ("failed", Some("no model")));
        let p = start(&jobs, "a", 8, Arc::new(|_| panic!("broken")));
        assert_eq!(until_settled(&jobs, p.id).state, "failed");
        let p = start(&jobs, "a", 8, slow(Default::default()));
        assert_eq!(until_settled(&jobs, p.id).state, "ready");
    }
}
