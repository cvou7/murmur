//! Highlights: a song with marked parts starts at the first one, jumps
//! over what's between them, and after the last goes to the next song (or
//! plays on, as the user chose).
//!
//! Seeking outside the parts hands the song back: it plays whole for the
//! rest of that play. So dragging to the start is how to hear all of it.
//! With no module keeping parts, nothing here ever does anything.

use super::*;
use murmur_core::parts::{PartsSlot, Plan};

/// The setting that keeps "only highlights" across a restart.
pub(super) const ONLY_KEY: &str = "playback.highlights_only";
/// Highlights played one after another fade over at least this many seconds.
const BETWEEN: f64 = 3.0;

/// A seek this close before a part counts as in it.
const SLACK: f64 = 0.5;
/// A part ending this close to the song's end is left to end with the song.
const AT_END: f64 = 1.0;

/// The playing song's parts, while they're being followed.
pub(super) struct Following {
    uid: Uid,
    plan: Plan,
    /// The part being played, or about to be.
    index: usize,
}

/// Which part `position` is in.
fn part_at(plan: &Plan, position: f64) -> Option<usize> {
    plan.parts
        .iter()
        .position(|&(start, end)| position >= start - SLACK && position < end)
}

impl Engine {
    /// Jumps as `slot` says, now and whenever the marks change.
    pub async fn follow_parts(&self, slot: &PartsSlot) {
        self.state.lock().await.parts = Some(slot.clone());
        let mut rx = slot.subscribe();
        rx.borrow_and_update();
        let e = self.clone();
        tokio::spawn(async move {
            while rx.changed().await.is_ok() {
                e.parts_changed().await;
            }
        });
    }

    /// "Only highlights" for the queue: every song plays just its marked
    /// parts, fading into the next, and a song with none plays in full. Turned
    /// on in the middle of a song, it moves straight on to the part ahead.
    pub async fn set_highlights_only(&self, on: bool) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        if st.only_highlights == on {
            return Ok(());
        }
        self.keep_only(&mut st, on);
        let position = st.position;
        self.follow_from(&mut st, position);
        if on && st.following.is_none() && st.loaded.is_some() && !st.loading {
            let ahead = st.queue.current().and_then(|item| {
                let plan = self.plan_for(&st, item)?;
                let index = plan.parts.iter().position(|p| p.0 > position)?;
                Some(Following {
                    uid: item.uid,
                    plan,
                    index,
                })
            });
            if let Some(f) = ahead {
                let start = f.plan.parts[f.index].0;
                st.following = Some(f);
                self.cut_outgoing(&mut st).await;
                self.jump_within(&mut st, start).await;
            }
        }
        self.reopen_waiting(&mut st).await;
        self.publish_player(&st);
        Ok(())
    }

    pub(super) fn keep_only(&self, st: &mut State, on: bool) {
        st.only_highlights = on;
        if let Err(e) = murmur_core::settings::set(&self.shared.db.conn(), ONLY_KEY, &on) {
            tracing::error!("couldn't save the highlights switch: {e}");
        }
    }

    /// How long songs fade into each other; 0 is not at all.
    pub(super) fn fade_secs(&self, st: &State) -> f64 {
        let chosen = st.sound.crossfade;
        let highlights = st.only_highlights && st.parts.as_ref().is_some_and(PartsSlot::provided);
        if highlights {
            chosen.max(BETWEEN)
        } else {
            chosen
        }
    }

    /// The song waiting after this one is opened again: it may start elsewhere.
    async fn reopen_waiting(&self, st: &mut State) {
        self.drop_waiting(st);
        st.preloaded = None;
        if let Err(e) = self.preload(st).await {
            tracing::warn!("couldn't preload the next song: {e}");
        }
    }

    /// The marks or switches changed. A song already following its parts
    /// takes the new ones; one that was playing whole stays whole, so
    /// marking a part never yanks the song being listened to. The song
    /// waiting after it is opened again, to start in the right place.
    async fn parts_changed(&self) {
        let mut st = self.state.lock().await;
        if st.following.is_some() {
            let at = st.position;
            self.follow_from(&mut st, at);
        }
        self.reopen_waiting(&mut st).await;
    }

    fn plan_for(&self, st: &State, item: &Item) -> Option<Plan> {
        // A battle preview picks its own place in the song.
        if st.is_preview(item.uid) {
            return None;
        }
        let slot = st.parts.as_ref()?;
        match &item.source {
            Source::Track { track_id } => slot.plan(Some(*track_id), None, st.only_highlights),
            Source::Stream { url } => slot.plan(None, Some(url), st.only_highlights),
        }
    }

    /// Where a song starts from the top: its first part, or 0.
    pub(super) fn start_of(&self, st: &State, item: &Item) -> f64 {
        self.plan_for(st, item)
            .and_then(|p| p.parts.first().map(|p| p.0))
            .unwrap_or(0.0)
    }

    /// The current song is at `position`: follow its parts from there when
    /// that's inside one of them, else play it whole.
    pub(super) fn follow_from(&self, st: &mut State, position: f64) {
        st.following = st.queue.current().and_then(|item| {
            let plan = self.plan_for(st, item)?;
            let index = part_at(&plan, position)?;
            Some(Following {
                uid: item.uid,
                plan,
                index,
            })
        });
    }

    fn following<'a>(&self, st: &'a State) -> Option<&'a Following> {
        let current = st.queue.current()?.uid;
        st.following.as_ref().filter(|f| f.uid == current)
    }

    /// How far into the current song "previous" should measure from: a song
    /// following its parts begins at the first one.
    pub(super) fn begins_at(&self, st: &State) -> f64 {
        self.following(st).map_or(0.0, |f| f.plan.parts[0].0)
    }

    /// Where the song will be cut off and the next one come in, when that's
    /// before its own end: for the crossfade. With its length in seconds.
    pub(super) fn cut_short(&self, st: &State) -> Option<(f64, f64)> {
        let f = self.following(st)?;
        if f.plan.keep_playing || f.index + 1 != f.plan.parts.len() {
            return None;
        }
        let (start, end) = f.plan.parts[f.index];
        st.duration
            .is_none_or(|d| end < d - AT_END)
            .then_some((end, end - start))
    }

    /// Called on each position report: at a part's end, on to what's next.
    pub(super) async fn follow_tick(&self, st: &mut State) {
        if !st.playing || st.loading || st.awaiting_start {
            return;
        }
        let Some(f) = self.following(st) else {
            return;
        };
        let (_, end) = f.plan.parts[f.index];
        if st.position < end {
            return;
        }
        if let Some(&(start, _)) = f.plan.parts.get(f.index + 1) {
            if let Some(f) = st.following.as_mut() {
                f.index += 1;
            }
            self.jump_within(st, start).await;
            return;
        }
        let over = f.plan.keep_playing || st.duration.is_some_and(|d| end >= d - AT_END);
        st.following = None;
        if over {
            return;
        }
        let Some(mpv) = st.mpv.clone() else {
            return;
        };
        if st.preloaded.is_some() {
            // The same move mpv makes by itself at a song's end.
            if let Err(e) = mpv.command(json!(["playlist-next"])).await {
                tracing::warn!("couldn't go on to the next song: {e}");
            }
        } else {
            let _ = mpv.command(json!(["stop"])).await;
            self.song_over(st, None).await;
        }
    }

    /// Skips ahead in the same song. Not the user's seek: the parts stay on.
    async fn jump_within(&self, st: &mut State, position: f64) {
        st.position = position;
        if let Some(l) = st.listen.as_mut() {
            l.jumped();
        }
        if let Some(mpv) = st.mpv.clone() {
            if let Err(e) = mpv.command(json!(["seek", position, "absolute"])).await {
                tracing::warn!("couldn't skip to the next part: {e}");
            }
        }
        self.publish_position(st);
    }
}
