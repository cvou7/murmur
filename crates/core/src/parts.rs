//! Highlights: the parts of a song the user marked as the ones they like.
//!
//! The `highlights` module keeps the marks and answers for them;
//! playback asks and jumps to them. Neither knows the other: with the module
//! off the [`PartsSlot`] stays empty and every song plays whole.

use std::sync::{Arc, OnceLock};

use tokio::sync::watch;

/// How to play one song's marked parts.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// `(start, end)` in seconds, in order, never overlapping or empty.
    pub parts: Vec<(f64, f64)>,
    /// Play on after the last part, instead of going to the next song.
    pub keep_playing: bool,
}

pub trait Highlights: Send + Sync {
    /// The plan for a library song (`track_id`) or a stream (`url`). `None`
    /// plays the whole song: nothing marked, or skipping is switched off.
    ///
    /// `only` is "only highlights" for what's playing: it holds whatever the
    /// switches say, and after the last part comes the next song.
    fn plan(&self, track_id: Option<i64>, url: Option<&str>, only: bool) -> Option<Plan>;
}

/// Where the module that keeps the parts puts itself.
#[derive(Clone)]
pub struct PartsSlot {
    source: Arc<OnceLock<Arc<dyn Highlights>>>,
    changed: Arc<watch::Sender<u64>>,
}

impl Default for PartsSlot {
    fn default() -> Self {
        PartsSlot {
            source: Default::default(),
            changed: Arc::new(watch::Sender::new(0)),
        }
    }
}

impl PartsSlot {
    /// The first to provide wins.
    pub fn provide(&self, source: Arc<dyn Highlights>) {
        let _ = self.source.set(source);
    }

    pub fn plan(&self, track_id: Option<i64>, url: Option<&str>, only: bool) -> Option<Plan> {
        self.source.get()?.plan(track_id, url, only)
    }

    /// Whether anything keeps highlights (the module is on).
    pub fn provided(&self) -> bool {
        self.source.get().is_some()
    }

    /// Marks or switches changed: whoever plays looks again.
    pub fn changed(&self) {
        self.changed.send_modify(|n| *n += 1);
    }

    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }
}
