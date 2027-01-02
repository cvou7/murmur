//! Between the playlists module and the one that shares playlists.
//!
//! Playlists puts itself here so its lists can be read and written; sharing
//! says which lists the user can't change, and is told when one was changed.
//! Neither knows the other, and with either off the slot does nothing.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

use rusqlite::Connection;
use tokio::sync::Notify;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listing {
    pub name: String,
    pub description: Option<String>,
    /// Library songs, in order, each once.
    pub tracks: Vec<i64>,
}

/// A song as somebody else describes it. Nothing here can name a file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SongRef {
    /// A YouTube or SoundCloud link; none for a song that's only a file there.
    pub link: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Seconds.
    pub duration: Option<f64>,
}

/// Every call works inside the caller's transaction and touches only the
/// playlist it names.
pub trait Playlists: Send + Sync {
    fn read(&self, conn: &Connection, id: i64) -> anyhow::Result<Option<Listing>>;
    fn create(&self, conn: &Connection, name: &str) -> anyhow::Result<i64>;
    fn set_details(
        &self,
        conn: &Connection,
        id: i64,
        name: &str,
        description: Option<&str>,
    ) -> anyhow::Result<()>;
    fn set_songs(&self, conn: &Connection, id: i64, tracks: &[i64]) -> anyhow::Result<()>;
    /// Each song's library entry, in the same order: the one already there,
    /// a new streaming one, or a line that only shows its name.
    fn songs(&self, conn: &Connection, songs: &[SongRef]) -> anyhow::Result<Vec<i64>>;
}

/// What the user can't change in a playlist, and why (shown to them).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Limits {
    pub songs: Option<String>,
    pub details: Option<String>,
}

#[derive(Default)]
struct Inner {
    playlists: OnceLock<Arc<dyn Playlists>>,
    limits: RwLock<HashMap<i64, Limits>>,
    changed: Notify,
}

#[derive(Clone, Default)]
pub struct SharedListsSlot(Arc<Inner>);

impl SharedListsSlot {
    /// The first to provide wins.
    pub fn provide(&self, playlists: Arc<dyn Playlists>) {
        let _ = self.0.playlists.set(playlists);
    }

    pub fn playlists(&self) -> Option<Arc<dyn Playlists>> {
        self.0.playlists.get().cloned()
    }

    pub fn set_limits(&self, limits: HashMap<i64, Limits>) {
        *self.0.limits.write().unwrap_or_else(|p| p.into_inner()) = limits;
    }

    pub fn limits(&self, playlist: i64) -> Limits {
        self.0
            .limits
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .get(&playlist)
            .cloned()
            .unwrap_or_default()
    }

    /// The user changed some playlist.
    pub fn changed(&self) {
        self.0.changed.notify_one();
    }

    /// Resolves once something changed since the last time it did.
    pub async fn wait(&self) {
        self.0.changed.notified().await
    }
}
