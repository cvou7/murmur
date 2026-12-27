//! Artists and releases on the sites, asked of whichever module can look them
//! up.
//!
//! Discovery asks; search answers. As with [`crate::related`], neither knows
//! the other: search puts itself in the [`CatalogSlot`] when it starts, and
//! with search off there's nothing to ask.

use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

use crate::module::BoxFuture;
use crate::related::RelatedSong;

/// An artist's page on a site.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CatalogArtist {
    /// `youtube` or `soundcloud`.
    pub site: String,
    pub id: String,
    pub name: String,
    pub image: Option<String>,
    /// "501K monthly audience", "29.9K followers".
    pub audience: Option<String>,
}

/// Something an artist put out: an album, EP or single, or a loose upload.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CatalogRelease {
    pub site: String,
    /// The release page's ID; empty for a loose upload.
    #[serde(default)]
    pub id: String,
    /// The song's link, for a loose upload.
    pub url: Option<String>,
    pub title: String,
    /// `album`, `ep`, `single` or `track` (a loose upload).
    pub kind: String,
    pub year: Option<u16>,
    /// `YYYY-MM-DD`, when the site says. Never guessed.
    pub date: Option<String>,
    pub cover_url: Option<String>,
}

pub trait Catalog: Send + Sync {
    /// The page of the artist called exactly `name` on `site`. `song_url`,
    /// a song of theirs on that site, points to the right one among
    /// namesakes. `None` when there's no page that surely is theirs.
    fn find_artist<'a>(
        &'a self,
        name: &'a str,
        site: &'a str,
        song_url: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<Option<CatalogArtist>>>;

    /// Artists the site puts beside this one.
    fn related_artists<'a>(
        &'a self,
        site: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Vec<CatalogArtist>>>;

    /// The artist's most played songs.
    fn top_songs<'a>(
        &'a self,
        site: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Vec<RelatedSong>>>;

    /// What the artist has put out, newest first.
    fn releases<'a>(
        &'a self,
        site: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Vec<CatalogRelease>>>;

    /// The day a release came out, when [`Catalog::releases`] gave only its
    /// year.
    fn release_date<'a>(
        &'a self,
        site: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Option<String>>>;
}

/// Where the module that looks up artists puts itself.
#[derive(Clone, Default)]
pub struct CatalogSlot(Arc<OnceLock<Arc<dyn Catalog>>>);

impl CatalogSlot {
    /// The first to provide wins.
    pub fn provide(&self, source: Arc<dyn Catalog>) {
        let _ = self.0.set(source);
    }

    pub fn get(&self) -> Option<Arc<dyn Catalog>> {
        self.0.get().cloned()
    }
}
