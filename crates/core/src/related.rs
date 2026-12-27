//! Songs related to a song, asked of whichever module can find them.
//!
//! Playback asks (Autoplay); search answers. Neither knows the other: search
//! puts itself in the [`RelatedSlot`] when it starts, and with search off the
//! slot stays empty, so there's nothing to ask.

use std::sync::{Arc, OnceLock};

use crate::module::BoxFuture;

/// The song to find others like.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seed {
    pub title: Option<String>,
    pub artist: Option<String>,
    /// Its page on YouTube, YouTube Music or SoundCloud, when it has one.
    pub url: Option<String>,
    /// Seconds.
    pub duration: Option<f64>,
}

/// An artist's or release's page on a site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRef {
    /// `youtube` or `soundcloud`.
    pub site: String,
    pub id: String,
}

/// A song that's like the seed, to stream.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RelatedSong {
    /// A cleaned song link (see [`crate::source_url`]).
    pub url: String,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    pub cover_url: Option<String>,
    pub artist_page: Option<PageRef>,
    pub release_page: Option<PageRef>,
    /// The artist line piece by piece, each linked name with its page.
    pub credits: Vec<(String, Option<PageRef>)>,
}

pub trait Related: Send + Sync {
    /// Songs like `seed`, best first. Empty when there's nothing sure to go
    /// on; an error when the sites couldn't be asked.
    fn related<'a>(&'a self, seed: &'a Seed) -> BoxFuture<'a, anyhow::Result<Vec<RelatedSong>>>;
}

/// Where the module that finds related songs puts itself.
#[derive(Clone, Default)]
pub struct RelatedSlot(Arc<OnceLock<Arc<dyn Related>>>);

impl RelatedSlot {
    /// The first to provide wins.
    pub fn provide(&self, source: Arc<dyn Related>) {
        let _ = self.0.set(source);
    }

    pub fn get(&self) -> Option<Arc<dyn Related>> {
        self.0.get().cloned()
    }
}
