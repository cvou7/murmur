//! Shuffle with similar songs: an opt-in third setting of the shuffle button
//! that mixes related songs into a playlist as it plays. They're marked in Up
//! next and live only in the queue: the playlist itself is never touched.

use crate::engine::{Engine, State};

/// The settings key.
pub const KEY: &str = "playback.shuffle_similar";

/// One suggestion after this many of the playlist's own songs.
const EVERY: usize = 3;
/// How many suggestions wait at most.
const AHEAD: usize = 4;
/// More are asked for once fewer than this many are waiting.
const LOW: usize = 2;

impl State {
    /// Whether this queue is one to mix similar songs into.
    pub(crate) fn can_mix(&self) -> bool {
        self.plays_playlist()
            && self
                .queue
                .current()
                .is_some_and(|i| !self.is_preview(i.uid))
    }

    fn mixing(&self) -> bool {
        self.similar && self.queue.shuffle() && self.can_mix()
    }
}

impl Engine {
    /// Asks for suggestions when there's room for some and few are waiting.
    pub(crate) fn suggest(&self, st: &mut State) {
        if !st.mixing() {
            return;
        }
        let (waiting, after) = st.queue.suggested_ahead();
        if waiting >= LOW || after == 0 || (waiting > 0 && after < EVERY) {
            return;
        }
        // Like what's playing, or the last of the playlist's songs before it.
        let Some(c) = st.queue.current_index() else {
            return;
        };
        let items = st.queue.items();
        let from = items[..=c].iter().rev().find(|i| !i.suggested);
        let seed = self.seed(from.unwrap_or(&items[c]));
        if seed.title.is_some() || seed.url.is_some() {
            self.fetch(st, seed);
        }
    }

    /// Puts the songs that were found into what's coming.
    pub(crate) async fn mix_in(
        &self,
        st: &mut State,
        found: Vec<murmur_core::related::RelatedSong>,
    ) {
        if !st.mixing() {
            return;
        }
        let want = AHEAD.saturating_sub(st.queue.suggested_ahead().0);
        let items = crate::autoplay::pick(&self.shared.db.conn(), st, found, want);
        if items.is_empty() {
            return;
        }
        st.queue.add_suggested(items, EVERY);
        self.queue_changed(st);
        self.fetch_stream_info(st);
        if let Err(e) = self.preload(st).await {
            tracing::warn!("couldn't preload the suggested song: {e}");
        }
        self.publish_player(st);
    }
}
