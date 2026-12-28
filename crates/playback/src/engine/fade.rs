//! Crossfade: the next song comes in while this one goes out.
//!
//! One mpv plays one song, so it takes a second one. Once a song is under way
//! a standby mpv opens the next one, paused and silent. With the fade's length
//! left it becomes the player, the old one keeps sounding while their volumes
//! cross, and then the old one quits.
//!
//! Anything the user does (pause, seek, skip, another song) ends a running
//! fade: the song going out stops at once. A pause or a seek keeps the
//! standby, so seeking close to the end still fades. If the standby hasn't opened the song in
//! time, the song ends as it always does. With crossfade off, no second mpv
//! is ever started.

use super::*;
use crate::addresses;
use crate::waveform::{Lookup, Waveform};

/// The standby opens the next song once this much of the current one has
/// played, so it's ready after a seek to the very end. Not sooner, or skipping
/// through songs would open each one's successor.
const SETTLED: f64 = 5.0;
/// Or this long before the fade, for a song that's short or started late.
const LEAD: f64 = 15.0;
/// A fade shorter than this isn't worth starting.
const SHORTEST: f64 = 1.0;
/// mpv's loudness filter, on streams being evened out, reads three seconds
/// ahead: mpv is done with such a song that long before it's heard out, and
/// moves on by itself. Its fade has to have started by then.
const LOOKAHEAD: f64 = 3.5;
/// How long a stream may wait in the standby before it's opened afresh: the
/// address a site hands out runs out, so one held through a long pause may
/// not play when its turn comes.
const STALE: Duration = Duration::from_secs(10 * 60);
/// After a next song that wouldn't open, how long until it's tried again,
/// doubling each time up to [`LONGEST_WAIT`].
const RETRY: Duration = Duration::from_secs(5);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// The stretch at a song's end and start that says whether two songs of an
/// album run into each other, in seconds.
const EDGE: f64 = 0.25;
/// Below this (a waveform bar, out of 255 for the song's loudest) a song is
/// as good as silent: it has faded or stopped.
const QUIET: u8 = 20;
const STEP: Duration = Duration::from_millis(50);

#[derive(Default)]
pub(super) struct Fade {
    standby: Option<Standby>,
    /// The song before, still going out.
    outgoing: Option<Arc<Mpv>>,
    /// The song going out, to go back to it if the user seeks in it.
    previous: Option<Previous>,
    /// How long the running fade takes.
    seconds: f64,
    /// Which volume ramp is running; a newer number ends an older one.
    ramp: u64,
    /// The playing and next song that aren't to be crossfaded: two that run
    /// into each other on their album.
    skip: Option<(Uid, Uid)>,
    /// The next song the standby last couldn't open.
    failed: Option<Failed>,
    /// Stands in for [`STALE`] in tests.
    stale: Option<Duration>,
}

struct Previous {
    uid: Uid,
    generation: u64,
    entry: i64,
    duration: Option<f64>,
    listen: Option<plays::Listen>,
}

struct Standby {
    /// The song it has open, and the one it was opened to follow.
    uid: Uid,
    after: Uid,
    generation: u64,
    /// `None` while mpv is still starting.
    mpv: Option<Arc<Mpv>>,
    entry: i64,
    /// Where it was opened to start.
    start: f64,
    ready: bool,
    duration: Option<f64>,
    opened: Instant,
}

struct Failed {
    pair: (Uid, Uid),
    at: Instant,
    times: u32,
}

impl Failed {
    /// Whether it's too soon to try again.
    fn waiting(&self) -> bool {
        let wait = RETRY.saturating_mul(1 << (self.times - 1).min(4));
        self.at.elapsed() < wait.min(LONGEST_WAIT)
    }
}

impl Fade {
    fn open_failed(&mut self, pair: (Uid, Uid)) {
        let before = self.failed.as_ref().filter(|f| f.pair == pair);
        self.failed = Some(Failed {
            pair,
            at: Instant::now(),
            times: before.map_or(0, |f| f.times) + 1,
        });
    }

    /// Two songs are sounding.
    pub(super) fn active(&self) -> bool {
        self.outgoing.is_some()
    }

    /// The running fade's length in seconds, for the UI to blend along.
    pub(super) fn length(&self) -> Option<f64> {
        self.outgoing.as_ref().map(|_| self.seconds)
    }
}

/// Volumes `t` of the way through a fade (0 to 1), for the song coming in and
/// the one going out. The power stays level, and mpv's volume is cubic.
fn volumes(volume: f64, t: f64) -> (f64, f64) {
    let angle = t.clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2;
    (
        volume * angle.sin().max(0.0).cbrt(),
        volume * angle.cos().max(0.0).cbrt(),
    )
}

fn quit(mpv: Arc<Mpv>) {
    tokio::spawn(async move { mpv.quit().await });
}

impl Engine {
    /// Whether two songs are sounding, for tests.
    #[doc(hidden)]
    pub async fn is_crossfading(&self) -> bool {
        self.state.lock().await.fade.active()
    }

    #[doc(hidden)]
    pub async fn set_standby_lifetime(&self, lifetime: Duration) {
        self.state.lock().await.fade.stale = Some(lifetime);
    }

    /// Called after each of the player's events: opens the next song when the
    /// end is near, and starts the fade when it's time.
    pub(super) async fn fade_tick(&self, st: &mut State) {
        if st.fade.active() {
            return;
        }
        let secs = self.fade_secs(st);
        let Some((current, next)) = fade_pair(st, secs) else {
            drop_standby(st);
            return;
        };
        if st
            .fade
            .standby
            .as_ref()
            .is_some_and(|s| (s.after, s.uid) != (current, next))
        {
            drop_standby(st);
        }
        // Opened again below, or on a later tick.
        let lifetime = st.fade.stale.unwrap_or(STALE);
        if st.fade.standby.as_ref().is_some_and(|s| {
            s.opened.elapsed() > lifetime
                && st
                    .queue
                    .items()
                    .iter()
                    .any(|i| i.uid == s.uid && self.plays_a_stream(i))
        }) {
            // With a fresh address, not the one that has been waiting.
            let held = st.fade.standby.as_ref().map(|s| s.uid);
            if let Some(uid) = held {
                self.forget_address(st, uid);
            }
            drop_standby(st);
        }
        if !st.playing || st.loading || st.buffering {
            return;
        }
        let Some(duration) = st.duration else {
            return;
        };
        // A song cut off at its highlight fades out there.
        let cut = self.cut_short(st);
        let end = cut.map_or(duration, |c| c.0);
        let left = (end - st.position) / st.sound.speed;
        let looks_ahead = st
            .queue
            .current()
            .is_some_and(|i| self.plays_a_stream(i) && self.normalizing(&st.sound));
        let shortest = if looks_ahead {
            LOOKAHEAD / st.sound.speed
        } else {
            SHORTEST
        };
        // Never more than half of a short part.
        let secs = cut.map_or(secs, |c| secs.min(c.1 / (2.0 * st.sound.speed)));
        let secs = secs.max(shortest + 0.5);
        match &st.fade.standby {
            None => {
                let due = st.position >= SETTLED || left <= secs + LEAD;
                let pair = (current, next);
                let wait = st.fade.failed.as_ref();
                if due
                    && left > shortest
                    && st.fade.skip != Some(pair)
                    && !wait.is_some_and(|f| f.pair == pair && f.waiting())
                {
                    self.prepare_standby(st, current, next);
                }
            }
            Some(s) => {
                if s.ready && left <= secs && left >= shortest {
                    if cut.is_none() && self.runs_on(st, next) {
                        st.fade.skip = Some((current, next));
                        drop_standby(st);
                    } else {
                        self.start_fade(st, left).await;
                    }
                }
            }
        }
    }

    fn prepare_standby(&self, st: &mut State, current: Uid, next: Uid) {
        // Measured ahead, to tell whether it starts straight out of this one.
        let track = st.queue.items().iter().find(|i| i.uid == next);
        if let Some(id) = track.and_then(|i| i.track_id()) {
            self.shared.waveforms.prepare(id);
        }
        st.spawned += 1;
        let generation = st.spawned;
        st.fade.standby = Some(Standby {
            uid: next,
            after: current,
            generation,
            mpv: None,
            entry: 0,
            start: 0.0,
            ready: false,
            duration: None,
            opened: Instant::now(),
        });
        let launch = self.launch(st, 0.0);
        // A stream's address, looked up once and shared with the engine.
        let link = st.queue.items().iter().find(|i| i.uid == next);
        let link = link.and_then(|i| match &i.source {
            Source::Stream { url } => Some(url.clone()),
            Source::Track { .. } => None,
        });
        let sound = st.sound.clone();
        let engine = self.clone();
        tokio::spawn(async move {
            // Looked up and started without the lock: both take a moment.
            let lookup = async {
                match &link {
                    Some(url) => Some(engine.shared.addresses.get(url).await),
                    None => None,
                }
            };
            let start = async {
                match launch.await {
                    Ok(launch) => {
                        Mpv::start(&launch, engine.shared.mpv_events.clone(), generation).await
                    }
                    Err(e) => Err(anyhow::anyhow!(e.to_string())),
                }
            };
            let (found, started) = tokio::join!(lookup, start);
            let mpv = match started {
                Ok(mpv) => {
                    let mpv = Arc::new(mpv);
                    engine.apply_device(&mpv).await;
                    engine.apply_launch_sound(&mpv, &sound).await;
                    Some(mpv)
                }
                Err(e) => {
                    tracing::warn!("couldn't start a second mpv for the crossfade: {e:#}");
                    None
                }
            };
            let mut st = engine.state.lock().await;
            let found = match found {
                Some(Err(why)) => {
                    if let Some(mpv) = mpv {
                        quit(mpv);
                    }
                    engine.lookup_failed(&mut st, generation, &why);
                    return;
                }
                Some(Ok(found)) => Some(found),
                None => None,
            };
            engine
                .open_on_standby(&mut st, generation, mpv, found)
                .await;
        });
    }

    /// The next stream's address couldn't be had. A lookup that was called
    /// off isn't a failure: that song just isn't wanted any more.
    fn lookup_failed(&self, st: &mut State, generation: u64, why: &str) {
        let Some(s) = st
            .fade
            .standby
            .as_ref()
            .filter(|s| s.generation == generation)
        else {
            return;
        };
        let pair = (s.after, s.uid);
        st.fade.standby = None;
        if why != addresses::ABANDONED {
            st.fade.open_failed(pair);
        }
    }

    /// Forgets the address of a stream that wouldn't open with it.
    fn forget_address(&self, st: &State, uid: Uid) {
        let item = st.queue.items().iter().find(|i| i.uid == uid);
        if let Some(Source::Stream { url }) = item.map(|i| &i.source) {
            self.shared.addresses.forget(url);
        }
    }

    /// Loads the next song into the standby mpv that just started.
    async fn open_on_standby(
        &self,
        st: &mut State,
        generation: u64,
        mpv: Option<Arc<Mpv>>,
        found: Option<Arc<Found>>,
    ) {
        let wanted = st
            .fade
            .standby
            .as_ref()
            .filter(|s| s.generation == generation)
            .map(|s| (s.after, s.uid));
        let Some((after, uid)) = wanted else {
            // Dropped while it was starting.
            if let Some(mpv) = mpv {
                quit(mpv);
            }
            return;
        };
        let item = st.queue.items().iter().find(|i| i.uid == uid).cloned();
        let from = item.as_ref().map_or(0.0, |i| self.start_of(st, i));
        let entry = match (&mpv, item) {
            (Some(mpv), Some(item)) => match self.source(st, &item, found.as_deref(), from) {
                Ok((target, options)) => match mpv.set("pause", json!(true)).await {
                    Ok(()) => mpv.load(&target, false, &options).await.ok(),
                    Err(_) => None,
                },
                Err(_) => None,
            },
            _ => None,
        };
        match (entry, st.fade.standby.as_mut()) {
            (Some(entry), Some(s)) => {
                s.mpv = mpv;
                s.entry = entry;
                s.start = from;
            }
            _ => {
                if let Some(mpv) = mpv {
                    quit(mpv);
                }
                st.fade.standby = None;
                self.forget_address(st, uid);
                st.fade.open_failed((after, uid));
            }
        }
    }

    /// What the standby mpv says. Other players' events (an earlier one, or
    /// the song going out) are of no interest.
    pub(super) fn on_standby_event(&self, st: &mut State, generation: u64, ev: Event) {
        let Some(s) = st
            .fade
            .standby
            .as_mut()
            .filter(|s| s.generation == generation)
        else {
            return;
        };
        match ev {
            Event::FileLoaded => s.ready = true,
            Event::Property { name, value } if name == "duration" => {
                s.duration = value.as_f64().filter(|d| *d > 0.0);
            }
            // It couldn't open the song: the usual way, with its retries and
            // skips, takes it from the end of this one.
            Event::EndFile { .. } | Event::Gone => {
                let pair = (s.after, s.uid);
                drop_standby(st);
                self.forget_address(st, pair.1);
                st.fade.open_failed(pair);
            }
            _ => {}
        }
    }

    async fn start_fade(&self, st: &mut State, seconds: f64) {
        let Some(standby) = st.fade.standby.take() else {
            return;
        };
        let (Some(incoming), Some(outgoing)) = (standby.mpv, st.mpv.clone()) else {
            return;
        };
        let secs = self.fade_secs(st);
        if standby.duration.is_some_and(|d| d < 2.0 * secs) {
            st.fade.skip = Some((standby.after, standby.uid));
            quit(incoming);
            return;
        }
        // So the song going out doesn't move on by itself.
        let cleared = outgoing.command(json!(["playlist-clear"])).await;
        if cleared.is_err() || incoming.set("pause", json!(false)).await.is_err() {
            st.fade.skip = Some((standby.after, standby.uid));
            quit(incoming);
            st.preloaded = None;
            let _ = self.preload(st).await;
            return;
        }
        // It ended by itself, as far as the play log goes: never a skip. Kept
        // in case the user seeks back into it.
        st.fade.previous = st
            .queue
            .current()
            .zip(st.loaded)
            .map(|(item, entry)| Previous {
                uid: item.uid,
                generation: st.generation,
                entry,
                duration: st.duration,
                listen: st.listen.clone(),
            });
        self.end_listen(st, true);
        st.mpv = Some(incoming);
        st.generation = standby.generation;
        st.fade.outgoing = Some(outgoing);
        st.fade.seconds = seconds;
        st.fade.ramp += 1;
        st.fade.skip = None;
        st.queue.jump(standby.uid);
        st.picked = None;
        st.loaded = Some(standby.entry);
        st.preloaded = None;
        st.position = standby.start;
        self.follow_from(st, standby.start);
        st.duration = standby
            .duration
            .or_else(|| st.queue.current().and_then(|i| i.duration));
        st.awaiting_start = false;
        st.buffering = false;
        st.core_idle = true;
        st.error = None;
        if let Some(Source::Stream { url }) = st.queue.current().map(|i| &i.source) {
            self.shared.waveforms.prepare_stream(url);
        }
        self.queue_changed(st);
        // The song has started, with all that goes with that.
        self.on_mpv_event(st, Event::FileLoaded).await;
        if let Err(e) = self.preload(st).await {
            tracing::warn!("couldn't preload the next song: {e}");
        }
        self.save_position(st);
        self.run_ramp(st.fade.ramp, seconds);
    }

    fn run_ramp(&self, ramp: u64, seconds: f64) {
        let engine = self.clone();
        tokio::spawn(async move {
            let began = Instant::now();
            loop {
                tokio::time::sleep(STEP).await;
                let mut st = engine.state.lock().await;
                if st.fade.ramp != ramp {
                    return;
                }
                let t = began.elapsed().as_secs_f64() / seconds;
                if t >= 1.0 {
                    engine.cut_outgoing(&mut st).await;
                    return;
                }
                let (up, down) = volumes(st.volume, t);
                if let Some(mpv) = &st.mpv {
                    let _ = mpv.set("volume", json!(up)).await;
                }
                if let Some(mpv) = &st.fade.outgoing {
                    let _ = mpv.set("volume", json!(down)).await;
                }
            }
        });
    }

    /// Whether `uid` is the song that's fading out.
    pub(super) fn is_fading_out(&self, st: &State, uid: Uid) -> bool {
        st.fade.previous.as_ref().is_some_and(|p| p.uid == uid)
    }

    /// Goes back to the song that's fading out, which is still open in its
    /// mpv, and seeks in it; the one coming in is dropped.
    pub(super) async fn take_back(&self, st: &mut State, position: f64) -> Result<(), PlayError> {
        let (Some(outgoing), Some(previous)) = (st.fade.outgoing.take(), st.fade.previous.take())
        else {
            return Ok(());
        };
        st.fade.ramp += 1;
        drop_standby(st);
        if let Some(incoming) = st.mpv.replace(outgoing.clone()) {
            quit(incoming);
        }
        st.generation = previous.generation;
        st.loaded = Some(previous.entry);
        st.preloaded = None;
        st.duration = previous.duration;
        st.core_idle = false;
        st.buffering = false;
        // The one coming in is forgotten, not skipped. Told again as playing.
        st.listen = previous.listen.map(|mut l| {
            l.announced = false;
            l
        });
        st.queue.jump(previous.uid);
        self.queue_changed(st);
        let _ = outgoing.set("volume", json!(st.volume)).await;
        if self.seek_locked(st, position).await.is_err() {
            // It had already come to its end: opened again.
            return self.load_current(st, position, st.playing).await;
        }
        if let Err(e) = self.preload(st).await {
            tracing::warn!("couldn't preload the next song: {e}");
        }
        Ok(())
    }

    /// Forgets the standby, so it's opened again.
    pub(super) fn drop_waiting(&self, st: &mut State) {
        drop_standby(st);
    }

    /// Stops the song going out, if there is one, and forgets the standby:
    /// for whatever changes what plays next or how it should sound.
    pub(super) async fn end_fade(&self, st: &mut State) {
        drop_standby(st);
        self.cut_outgoing(st).await;
    }

    /// Stops the song going out, if there is one, leaving the player at the
    /// user's volume.
    pub(super) async fn cut_outgoing(&self, st: &mut State) {
        st.fade.previous = None;
        if let Some(outgoing) = st.fade.outgoing.take() {
            st.fade.ramp += 1;
            quit(outgoing);
            if let Some(mpv) = &st.mpv {
                let _ = mpv.set("volume", json!(st.volume)).await;
            }
            self.publish_player(st);
        }
    }

    /// Whether the next song carries straight on from this one, so a fade
    /// would blur a join the album made: they're in order on one album, this
    /// one is still sounding at its very end, and the next isn't known to
    /// start from silence. Without this song's waveform, it's assumed to.
    fn runs_on(&self, st: &State, next: Uid) -> bool {
        if !self.same_album(st, next) {
            return false;
        }
        let waveform = |i: &Item| match &i.source {
            Source::Track { track_id } => self.shared.waveforms.ready(*track_id),
            Source::Stream { url } => match self.shared.waveforms.get_stream(url) {
                Lookup::Ready(w) => Some(w),
                _ => None,
            },
        };
        let ends_loud = st.queue.current().and_then(waveform);
        let next = st.queue.items().iter().find(|i| i.uid == next);
        let starts_loud = next.and_then(waveform);
        ends_loud.is_none_or(|w| sounds(&w, true)) && starts_loud.is_none_or(|w| sounds(&w, false))
    }

    /// Whether the next song belongs right after this one on an album: the
    /// same album, played in its own order. Those keep their gapless join.
    fn same_album(&self, st: &State, next: Uid) -> bool {
        if st.queue.shuffle() {
            return false;
        }
        let (Some(a), Some(b)) = (
            st.queue.current(),
            st.queue.items().iter().find(|i| i.uid == next),
        ) else {
            return false;
        };
        let release = |i: &Item| i.pages.as_ref().and_then(|p| p.release.clone());
        if release(a).is_some() && release(a) == release(b) {
            return true;
        }
        let album = |i: &Item| {
            self.song_for_log(i)
                .album
                .map(|a| a.trim().to_lowercase())
                .filter(|a| !a.is_empty())
        };
        album(a).is_some() && album(a) == album(b)
    }
}

/// Whether there's sound in the last (or first) moment of a song.
fn sounds(w: &Waveform, at_end: bool) -> bool {
    if w.peaks.is_empty() || w.duration <= 0.0 {
        return true;
    }
    let bars = (EDGE / w.duration * w.peaks.len() as f64).ceil() as usize;
    let bars = bars.clamp(1, w.peaks.len());
    let edge = if at_end {
        &w.peaks[w.peaks.len() - bars..]
    } else {
        &w.peaks[..bars]
    };
    edge.iter().any(|p| *p >= QUIET)
}

/// The playing song and the one to fade into, when everything about them
/// allows a crossfade.
fn fade_pair(st: &State, secs: f64) -> Option<(Uid, Uid)> {
    if secs <= 0.0 || super::halts(st) || st.loaded.is_none() || st.queue.repeat == Repeat::One {
        return None;
    }
    let current = st.queue.current()?;
    let next = &st.queue.items()[st.queue.follow_on()?];
    let short = |d: Option<f64>| d.is_some_and(|d| d < 2.0 * secs);
    let preview = st.previews.contains(&current.uid) || st.previews.contains(&next.uid);
    if next.uid == current.uid || preview || short(st.duration) || short(next.duration) {
        return None;
    }
    Some((current.uid, next.uid))
}

fn drop_standby(st: &mut State) {
    if let Some(mpv) = st.fade.standby.take().and_then(|s| s.mpv) {
        quit(mpv);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_volumes_cross_at_level_power() {
        assert_eq!(volumes(80.0, 0.0), (0.0, 80.0));
        let (up, down) = volumes(80.0, 1.0);
        assert!((up - 80.0).abs() < 1e-6 && down < 0.1, "{up} {down}");
        // Halfway: mpv plays the cube of its volume, so the two powers add up
        // to the one song's.
        let (up, down) = volumes(80.0, 0.5);
        let power = (up / 80.0).powi(6) + (down / 80.0).powi(6);
        assert!((power - 1.0).abs() < 1e-9, "{power}");
    }
}
