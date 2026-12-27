//! What is being listened to, told to any module that cares.
//!
//! Playback publishes here; a module like Last.fm subscribes. Neither knows
//! the other exists, so either can be switched off without the other noticing.
//! Events are only for things happening now: nothing is replayed to a
//! subscriber that starts late, and one that falls behind skips ahead.

use tokio::sync::broadcast;

/// A song as it was listened to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListenSong {
    /// Its library entry, when it has one.
    pub track_id: Option<i64>,
    /// `local`, `youtube` or `soundcloud`.
    pub source: String,
    pub url: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    /// A stream's own picture link (YouTube or SoundCloud thumbnail), for
    /// songs with no saved cover.
    pub cover_url: Option<String>,
    /// Unix seconds when it started playing.
    pub started: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ListenEvent {
    /// A song started and its names are known.
    NowPlaying(ListenSong),
    /// A song has been listened to for long enough to count as a play.
    Played(ListenSong),
    /// The song playing was paused (it stays the song playing).
    Paused,
    /// It plays on, `position` seconds in.
    Resumed { position: f64 },
    /// Nothing is playing any more (the song ended, or the user moved on).
    Stopped,
}

#[derive(Clone)]
pub struct ListenBus {
    tx: broadcast::Sender<ListenEvent>,
}

impl Default for ListenBus {
    fn default() -> Self {
        let (tx, _) = broadcast::channel(256);
        ListenBus { tx }
    }
}

impl ListenBus {
    pub fn publish(&self, e: ListenEvent) {
        // No subscribers is fine: the module that listens may be off.
        let _ = self.tx.send(e);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ListenEvent> {
        self.tx.subscribe()
    }
}
