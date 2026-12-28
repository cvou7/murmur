//! Where each library song goes when a list is sorted by artist: under its
//! album's main artist, with the album's songs together in track order.
//! The module that knows which songs make an album provides it.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use rusqlite::Connection;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    /// The album's main artist; a song on no album has its own first one.
    pub artist: String,
    /// The album's name; a song on no album has its title.
    pub album: String,
    /// Tells apart two albums of one name.
    pub group: usize,
    /// Position in the album.
    pub at: usize,
}

type Places = dyn Fn(&Connection) -> rusqlite::Result<HashMap<i64, Place>> + Send + Sync;

#[derive(Clone, Default)]
pub struct ArtistOrderSlot(Arc<OnceLock<Box<Places>>>);

impl ArtistOrderSlot {
    /// The first to provide wins.
    pub fn provide(
        &self,
        places: impl Fn(&Connection) -> rusqlite::Result<HashMap<i64, Place>> + Send + Sync + 'static,
    ) {
        let _ = self.0.set(Box::new(places));
    }

    /// Every song's place; none when no module says.
    pub fn places(&self, conn: &Connection) -> rusqlite::Result<HashMap<i64, Place>> {
        self.0.get().map_or_else(|| Ok(HashMap::new()), |f| f(conn))
    }
}
