//! The player: the queue, mirrored into mpv, with state for the UI.
//!
//! The queue is the source of truth. mpv only ever holds the current item
//! and the one after it, which is what gapless playback needs: when mpv moves
//! on to the preloaded item by itself, the engine advances the queue to match
//! and preloads the next one.
//!
//! All state sits behind one async lock. Commands take it, talk to mpv, and
//! publish what changed; mpv's events take the same lock in their own task.
//! Looking up a stream's address takes seconds and never holds it.

mod fade;
mod parts;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use murmur_core::listens::ListenEvent;
use murmur_core::module::BoxFuture;
use murmur_core::other_copy;
use murmur_core::related::RelatedSlot;
use murmur_core::sound::{Sound, SoundBus};
use murmur_core::tools::{Tool, Tools};
use murmur_core::{merge, source_url, track_sources, tracks, Database};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc, Mutex, OnceCell, Semaphore};
use tokio::task::AbortHandle;

use crate::addresses::{Addresses, Found, MpvOptions};
use crate::autoplay::{self, Autoplay};
use crate::config::PlaybackConfig;
use crate::effects;
use crate::mpv::{self, Event, Launch, Mpv};
use crate::plays::{self, Listen};
use crate::queue::{Item, Previous, Queue, Repeat, Rng, Source, Uid};
use crate::similar;
use crate::stream;
use crate::waveform::Waveforms;
use crate::{store, waveform};

/// The most songs prepared for one asking.
/// Seconds a stream is given to learn its artist before it's announced
/// without one.
const ARTIST_WAIT: f64 = 10.0;
const MOST_PREPARED: usize = 8;
/// How often position updates go out while playing.
const POSITION_EVERY: Duration = Duration::from_millis(250);
/// How often the position is saved while playing.
const SAVE_EVERY: Duration = Duration::from_secs(5);
/// One song to queue, as the UI sends it: a library track or a stream link.
/// Whether a queued song plays from its site and not from a file.
fn streams(item: &Item, t: &tracks::Track) -> bool {
    matches!(item.source, Source::Stream { .. })
        || t.file_path.is_none()
        || tracks::is_missing(t.file_path.as_deref())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemSpec {
    pub track_id: Option<i64>,
    pub url: Option<String>,
    /// What the UI already knows about a stream (from search), shown right
    /// away instead of waiting for yt-dlp to read the link.
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub cover_url: Option<String>,
    /// The artist and release pages the song links to (from search).
    #[serde(default)]
    pub pages: Option<crate::queue::Pages>,
    /// Puts one of Autoplay's songs back among Autoplay's (undo).
    #[serde(default)]
    pub autoplay: bool,
    /// Mixed into a shuffled playlist (undo puts it back as one).
    #[serde(default)]
    pub suggested: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum PlayError {
    #[error("{0}")]
    MpvMissing(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    #[error("mpv: {0:#}")]
    Mpv(anyhow::Error),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
}

/// Everything about the player except the queue's items.
#[derive(Debug, Clone, Serialize)]
pub struct PlayerView {
    pub current: Option<Item>,
    /// The current item's index in the queue.
    pub index: Option<usize>,
    pub position: f64,
    pub duration: Option<f64>,
    pub playing: bool,
    /// Opening a file or stream, or waiting on the network.
    pub loading: bool,
    /// The current song hasn't started yet: its position isn't known, so
    /// the seek bar shows that it's loading rather than a place in the song.
    pub starting: bool,
    /// Sound is really coming out. False while paused, starting, seeking or
    /// stalled, even if `playing`: anything that moves with the music waits.
    pub sounding: bool,
    pub volume: f64,
    pub muted: bool,
    pub shuffle: bool,
    /// Shuffle mixes similar songs into a playlist. Kept when it can't apply.
    pub similar: bool,
    /// The queue is one that similar songs can be mixed into.
    pub can_similar: bool,
    pub repeat: Repeat,
    pub has_next: bool,
    pub queue_length: usize,
    /// Changes whenever the queue's items or order change.
    pub queue_version: u64,
    /// The last thing that went wrong, in plain words.
    pub error: Option<String>,
    /// Playback stops when the current song ends (and the queue moves on
    /// to the next song, ready to play). Cleared once it has stopped, or
    /// when another song is played.
    pub stop_after: bool,
    /// Only highlights are played (see [`Engine::set_highlights_only`]).
    pub highlights_only: bool,
    /// The playback speed; 1.0 is normal.
    pub speed: f64,
    /// While one song fades into the next, how many seconds that takes.
    pub fade: Option<f64>,
    /// The sleep timer: when playback will pause, in seconds since 1970.
    /// Cleared once it has, and not kept across a restart.
    pub sleep_ends_at: Option<i64>,
    /// Where the queue was played from, as the UI described it (a screen
    /// and what it showed). Murmur never reads it; "Locate playing song"
    /// goes back there.
    pub from: Option<Value>,
    /// The current song is age-restricted on YouTube, and this is where the
    /// copy that plays comes from ("YouTube Music" or "SoundCloud").
    pub other_copy: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct QueueView {
    pub version: u64,
    pub index: Option<usize>,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FullState {
    #[serde(flatten)]
    pub player: PlayerView,
    pub queue: Vec<Item>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PositionView {
    pub position: f64,
    pub duration: Option<f64>,
}

/// What changed, for the event stream.
#[derive(Debug, Clone)]
pub enum Change {
    Player(Box<PlayerView>),
    Queue(QueueView),
    Position(PositionView),
    Waveform(i64),
    /// A stream's waveform is ready, by its page link.
    StreamWaveform(String),
    /// A song counted as a play and went into the play log.
    Played(PlayedView),
    /// A stream wouldn't start and playback moved on to the next song.
    Skipped(SkippedView),
}

/// The song playback moved past because it wouldn't start.
#[derive(Debug, Clone, Serialize)]
pub struct SkippedView {
    pub title: Option<String>,
    /// Skipped because it's age-restricted and there's no other copy.
    pub age_restricted: bool,
}

/// A play that was just logged, so lists can update their play counts.
#[derive(Debug, Clone, Serialize)]
pub struct PlayedView {
    pub track_id: Option<i64>,
    pub url: Option<String>,
}

#[derive(Clone)]
pub struct Engine {
    pub(crate) state: Arc<Mutex<State>>,
    pub(crate) shared: Arc<Shared>,
}

pub(crate) struct Shared {
    pub(crate) db: Arc<Database>,
    cfg: PlaybackConfig,
    tools: Arc<Tools>,
    waveforms: Waveforms,
    /// Where streams' audio is; also what the crossfade's standby opens.
    pub(crate) addresses: Arc<Addresses>,
    listens: murmur_core::listens::ListenBus,
    /// Where Autoplay's songs come from; empty while search is off.
    pub(crate) related: RelatedSlot,
    changes: broadcast::Sender<Change>,
    mpv_events: mpsc::UnboundedSender<(u64, Event)>,
    /// Whether mpv knows `--media-controls`, checked once.
    media_controls_option: OnceCell<bool>,
}

pub(crate) struct State {
    pub(crate) queue: Queue,
    rng: Rng,
    pub(crate) position: f64,
    duration: Option<f64>,
    pub(crate) playing: bool,
    pub(crate) loading: bool,
    /// A song was loaded by hand and mpv hasn't started it yet. Until it
    /// does, mpv may still report the previous song's position and length,
    /// which would make the seek bar jump about.
    awaiting_start: bool,
    /// The song's address is being looked up; mpv has nothing open meanwhile.
    opening: Option<Opening>,
    openings: u64,
    /// The song mpv should find the address of by itself, because the one
    /// Murmur found wouldn't open.
    by_page: Option<Uid>,
    /// Looking up the next song's address, over and over until it works.
    next_lookup: Option<NextLookup>,
    buffering: bool,
    /// mpv's `core-idle`: its playback isn't moving. Kept as mpv last said,
    /// since it only speaks up when this changes.
    core_idle: bool,
    volume: f64,
    muted: bool,
    error: Option<String>,
    mpv: Option<Arc<Mpv>>,
    generation: u64,
    /// mpv's playlist entry for the current item, while it's open in mpv.
    pub(crate) loaded: Option<i64>,
    /// The item preloaded after it, and its mpv entry.
    preloaded: Option<(Uid, i64)>,
    /// It waits there by its page link, its address not being known yet.
    preloaded_by_page: bool,
    queue_version: u64,
    last_position_sent: Instant,
    last_saved: Instant,
    /// The song playing now, for the play log.
    listen: Option<Listen>,
    /// Whether the listen bus was last told "paused" (not "resumed"), kept
    /// apart from `playing`, which pause() and play() flip before mpv answers.
    told_paused: bool,
    /// Queue items played as previews (battle mode): heard, not listened
    /// to, so they stay out of the play log as plays and as skips.
    previews: Vec<Uid>,
    /// Stop when the current song ends.
    stop_after: bool,
    /// The running sleep timer: its number (a newer one replaces it) and
    /// when it ends.
    sleep: Option<(u64, i64)>,
    sleeps: u64,
    /// The song played by itself ([`Engine::play_solo`]): while it's the
    /// current one, nothing follows it.
    solo: Option<Uid>,
    /// The song that already got its automatic retries (and how many) after failing to
    /// start (YouTube sometimes refuses a request once).
    retried: Option<(Uid, u8)>,
    /// The song the user picked by hand, until it starts: if it won't,
    /// playback stops on it instead of moving on to another.
    picked: Option<Uid>,
    /// How many songs in a row have failed to start.
    failed_in_row: u8,
    /// Where the queue was played from (see [`PlayerView::from`]).
    pub(crate) from: Option<Value>,
    /// The play whose list is still being read, as the UI numbered it: only
    /// its songs may join with `queue_rest`. Gone once something else plays
    /// or the queue is cleared.
    pub(crate) coming: Option<u64>,
    pub(crate) autoplay: Autoplay,
    /// The equalizer, speed and loudness chosen; the default changes nothing.
    sound: Sound,
    /// Per-song filters have been used with this mpv, so every song says its
    /// own from now on (none included).
    own_filters: bool,
    /// The crossfade's second mpv, when there is one.
    fade: fade::Fade,
    /// Every mpv started gets the next number, which tags its events.
    spawned: u64,
    pub(crate) similar: bool,
    /// Where highlights come from, when something keeps them.
    parts: Option<murmur_core::parts::PartsSlot>,
    /// The playing song's parts, while they're being followed.
    following: Option<parts::Following>,
    only_highlights: bool,
}

/// A song on its way to mpv.
struct Opening {
    number: u64,
    /// Its page link.
    url: String,
    task: AbortHandle,
}

/// The search for the next song's address.
struct NextLookup {
    uid: Uid,
    url: String,
    task: AbortHandle,
}

/// Why a song didn't start.
struct Failure {
    why: String,
    /// Looking up its address failed; mpv never got it.
    lookup: bool,
}

/// The longest description of where a queue was played from, in bytes.
pub const MAX_FROM: usize = 4096;

/// The settings key for the chosen output device (`null`: the system's).
pub const DEVICE_KEY: &str = "playback.audio_device";

/// An audio output device, as mpv names and describes it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Device {
    pub name: String,
    pub description: String,
}

/// The output devices there are now and the one chosen.
#[derive(Debug, Clone, Serialize)]
pub struct Devices {
    pub devices: Vec<Device>,
    /// The chosen device's name; `None` follows the system's default.
    pub chosen: Option<String>,
    /// The chosen device isn't connected now, so the system's default plays.
    pub missing: bool,
}

impl Engine {
    pub fn start(
        db: Arc<Database>,
        cfg: PlaybackConfig,
        tools: Arc<Tools>,
        waveforms: Waveforms,
        addresses: Arc<Addresses>,
        listens: murmur_core::listens::ListenBus,
        related: RelatedSlot,
    ) -> anyhow::Result<Engine> {
        store::migrate(&db)?;
        let saved = store::load(&db.conn())?;
        let (changes, _) = broadcast::channel(256);
        let autoplay_on = murmur_core::settings::get::<bool>(&db.conn(), autoplay::KEY)?
            .unwrap_or(autoplay::ON_BY_DEFAULT);
        let similar_on =
            murmur_core::settings::get::<bool>(&db.conn(), similar::KEY)?.unwrap_or(false);
        let only_on =
            murmur_core::settings::get::<bool>(&db.conn(), parts::ONLY_KEY)?.unwrap_or(false);
        let (mpv_events, mut mpv_rx) = mpsc::unbounded_channel();
        let engine = Engine {
            state: Arc::new(Mutex::new(State {
                queue: saved.queue,
                rng: Rng::from_time(),
                position: saved.position,
                duration: None,
                playing: false,
                loading: false,
                awaiting_start: false,
                opening: None,
                openings: 0,
                by_page: None,
                next_lookup: None,
                buffering: false,
                core_idle: true,
                volume: saved.volume,
                muted: saved.muted,
                error: None,
                mpv: None,
                generation: 0,
                loaded: None,
                preloaded: None,
                preloaded_by_page: false,
                queue_version: 1,
                last_position_sent: Instant::now(),
                last_saved: Instant::now(),
                listen: None,
                told_paused: false,
                previews: Vec::new(),
                stop_after: false,
                sleep: None,
                sleeps: 0,
                solo: None,
                retried: None,
                picked: None,
                failed_in_row: 0,
                from: saved.from,
                autoplay: Autoplay::new(autoplay_on),
                sound: Sound::default(),
                own_filters: false,
                fade: fade::Fade::default(),
                spawned: 0,
                similar: similar_on,
                parts: None,
                following: None,
                only_highlights: only_on,
                coming: None,
            })),
            shared: Arc::new(Shared {
                db,
                cfg,
                tools,
                waveforms,
                addresses,
                listens,
                related,
                changes,
                mpv_events,
                media_controls_option: OnceCell::new(),
            }),
        };
        {
            // Fill in the current track's length before anything plays.
            let mut st = engine.state.try_lock().expect("new engine");
            if let Some(id) = st.queue.current().and_then(Item::track_id) {
                if let Some(w) = engine.shared.waveforms.ready(id) {
                    st.duration = Some(w.duration);
                }
            }
        }

        let e = engine.clone();
        tokio::spawn(async move {
            while let Some((generation, ev)) = mpv_rx.recv().await {
                let mut st = e.state.lock().await;
                if generation == st.generation {
                    e.on_mpv_event(&mut st, ev).await;
                    e.fade_tick(&mut st).await;
                } else {
                    e.on_standby_event(&mut st, generation, ev);
                }
            }
        });
        let e = engine.clone();
        let mut ready = engine.shared.waveforms.subscribe();
        tokio::spawn(async move {
            loop {
                match ready.recv().await {
                    Ok(id) => e.on_waveform(id).await,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        let e = engine.clone();
        let mut ready = engine.shared.waveforms.subscribe_streams();
        tokio::spawn(async move {
            loop {
                match ready.recv().await {
                    Ok(url) => e.on_stream_waveform(url).await,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        Ok(engine)
    }

    /// Plays as `bus` says, now and whenever it changes.
    pub async fn follow_sound(&self, bus: &SoundBus) {
        let mut rx = bus.subscribe();
        let first = rx.borrow_and_update().clone();
        self.set_sound(first).await;
        let e = self.clone();
        tokio::spawn(async move {
            while rx.changed().await.is_ok() {
                let next = rx.borrow_and_update().clone();
                e.set_sound(next).await;
            }
        });
    }

    /// The equalizer, speed and loudness, applied to what's playing and to
    /// every song after it.
    pub async fn set_sound(&self, sound: Sound) {
        let mut st = self.state.lock().await;
        if st.sound == sound {
            return;
        }
        self.end_fade(&mut st).await;
        let before = std::mem::replace(&mut st.sound, sound);
        if let Some(mpv) = st.mpv.clone() {
            if let Err(e) = self.apply_sound(&mut st, &mpv, &before).await {
                tracing::warn!("couldn't change the sound: {e}");
            }
        }
        self.publish_player(&st);
    }

    fn normalizing(&self, sound: &Sound) -> bool {
        sound.normalize.unwrap_or(self.shared.cfg.normalize)
    }

    /// Tells a running mpv what changed since `before`. Only what differs is
    /// sent, so what was never turned on is never touched.
    async fn apply_sound(
        &self,
        st: &mut State,
        mpv: &Mpv,
        before: &Sound,
    ) -> Result<(), PlayError> {
        let now = st.sound.clone();
        let set = |name: &'static str, value: Value| async move {
            mpv.set(name, value).await.map_err(PlayError::Mpv)
        };
        if now.speed != before.speed {
            set("speed", json!(now.speed)).await?;
        }
        if now.keep_pitch != before.keep_pitch {
            set("audio-pitch-correction", json!(now.keep_pitch)).await?;
        }
        let (was_on, on) = (self.normalizing(before), self.normalizing(&now));
        let loudness = was_on != on || before.target_lufs != now.target_lufs;
        if loudness {
            set("replaygain", json!(if on { "track" } else { "no" })).await?;
            set("replaygain-preamp", json!(effects::target_offset(&now))).await?;
        }
        if !loudness && before.eq == now.eq {
            return Ok(());
        }
        st.own_filters = true;
        let current = st.queue.current().cloned().filter(|_| st.loaded.is_some());
        if let Some(item) = current {
            let stream = self.plays_a_stream(&item);
            set("af", json!(effects::chain(&now, on, stream))).await?;
            if loudness {
                set(
                    "replaygain-fallback",
                    json!(self.fallback_gain(&item, &now)),
                )
                .await?;
            }
            // The song waiting in mpv was opened with the old settings.
            if st.preloaded.take().is_some() {
                mpv.command(json!(["playlist-clear"]))
                    .await
                    .map_err(PlayError::Mpv)?;
            }
            self.preload(st).await?;
        }
        Ok(())
    }

    /// A newly started mpv gets the speed and target loudness, when they
    /// aren't the usual ones.
    async fn apply_launch_sound(&self, mpv: &Mpv, sound: &Sound) {
        let mut wanted = Vec::new();
        if sound.speed != 1.0 {
            wanted.push(("speed", json!(sound.speed)));
        }
        if !sound.keep_pitch {
            wanted.push(("audio-pitch-correction", json!(false)));
        }
        if effects::target_offset(sound) != 0.0 {
            wanted.push(("replaygain-preamp", json!(effects::target_offset(sound))));
        }
        for (name, value) in wanted {
            if let Err(e) = mpv.set(name, value).await {
                tracing::warn!("couldn't set {name}: {e:#}");
            }
        }
    }

    /// Whether this item opens as a stream (a library song whose file is
    /// gone does too, but it's turned into a stream item first).
    fn plays_a_stream(&self, item: &Item) -> bool {
        matches!(item.source, Source::Stream { .. })
    }

    /// The gain for a file without ReplayGain tags, from Murmur's own
    /// measurement; 0 for none.
    fn fallback_gain(&self, item: &Item, sound: &Sound) -> f64 {
        if !self.normalizing(sound) {
            return 0.0;
        }
        item.track_id()
            .and_then(|id| self.shared.waveforms.ready(id))
            .and_then(|w| w.gain_db())
            .map_or(0.0, |g| g + effects::target_offset(sound))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Change> {
        self.shared.changes.subscribe()
    }

    pub fn waveforms(&self) -> &Waveforms {
        &self.shared.waveforms
    }

    /// Measures the playing stream's waveform again; false when `url` isn't
    /// the stream that's playing.
    pub async fn retry_stream_waveform(&self, url: &str) -> bool {
        let playing = self.is_current_stream(url).await;
        if playing {
            self.shared.waveforms.prepare_stream(url);
        }
        playing
    }

    /// Whether this stream is the song in the queue that's on now.
    pub async fn is_current_stream(&self, url: &str) -> bool {
        let st = self.state.lock().await;
        matches!(
            st.queue.current().map(|i| &i.source),
            Some(Source::Stream { url: playing }) if playing == url
        )
    }

    pub async fn state(&self) -> FullState {
        let st = self.state.lock().await;
        FullState {
            player: self.view(&st),
            queue: st.queue.items().to_vec(),
        }
    }

    // ----- Commands -------------------------------------------------------

    /// Replaces the queue with `items` and plays the one at `start`.
    pub async fn play_items(&self, specs: Vec<ItemSpec>, start: usize) -> Result<(), PlayError> {
        self.play_items_at(specs, start, 0.0, false, None, false)
            .await
    }

    /// Replaces the queue with `items` and plays the one at `start` from
    /// `at` seconds. A `preview` (battle mode) never goes into the play log.
    /// `picked` says the user chose that very song (not "play all"); a
    /// queue of one song is always that.
    pub async fn play_items_at(
        &self,
        specs: Vec<ItemSpec>,
        start: usize,
        at: f64,
        preview: bool,
        from: Option<Value>,
        picked: bool,
    ) -> Result<(), PlayError> {
        self.play_list_at(specs, start, at, preview, from, picked, None, false)
            .await
    }

    /// `play_items_at` for a list that's still being read: `more` numbers this
    /// play, so `queue_rest` can add what follows to it and nothing else.
    #[allow(clippy::too_many_arguments)]
    pub async fn play_list_at(
        &self,
        specs: Vec<ItemSpec>,
        start: usize,
        at: f64,
        preview: bool,
        from: Option<Value>,
        picked: bool,
        more: Option<u64>,
        highlights: bool,
    ) -> Result<(), PlayError> {
        if !at.is_finite() || at < 0.0 {
            return Err(PlayError::Invalid(
                "a start time is 0 or more seconds".into(),
            ));
        }
        let from = check_from(from)?;
        let items = as_the_owners(self.resolve(specs)?);
        if items.is_empty() {
            return Err(PlayError::Invalid("nothing to play".into()));
        }
        let mut st = self.state.lock().await;
        st.autoplay.reset();
        let State { queue, rng, .. } = &mut *st;
        queue.replace(items, start, rng);
        st.coming = more;
        // A new list starts as it says. A preview leaves the switch alone.
        if !preview && st.only_highlights != highlights {
            self.keep_only(&mut st, highlights);
        }
        let picked = picked || st.queue.len() == 1;
        let picked = st.queue.current().map(|i| i.uid).filter(|_| picked);
        fresh_start(&mut st, picked);
        st.previews = if preview {
            st.queue.items().iter().map(|i| i.uid).collect()
        } else {
            Vec::new()
        };
        st.position = at;
        st.stop_after = false;
        // A preview isn't played from anywhere the user would go back to.
        st.from = if preview { None } else { from };
        if let Err(e) = store::save_from(&self.shared.db.conn(), st.from.as_ref()) {
            tracing::error!("couldn't save where the queue came from: {e}");
        }
        // The song first: saving and sending a long list takes a moment.
        let r = self.load_current(&mut st, at, true).await;
        self.queue_changed(&mut st);
        self.fetch_stream_info(&st);
        self.publish_player(&st);
        r
    }

    /// Plays one song from the start in place of the current one; the rest of
    /// the queue waits behind it. It doesn't run on into the queue until
    /// [`Engine::release_solo`]. Stats' Scroll plays its songs like this.
    pub async fn play_solo(&self, spec: ItemSpec) -> Result<Uid, PlayError> {
        let item = self
            .resolve(vec![spec])?
            .pop()
            .ok_or_else(|| PlayError::Invalid("nothing to play".into()))?;
        let mut st = self.state.lock().await;
        let uid = st.queue.play_instead(item);
        fresh_start(&mut st, Some(uid));
        st.solo = Some(uid);
        st.position = 0.0;
        st.stop_after = false;
        self.queue_changed(&mut st);
        self.fetch_stream_info(&st);
        let r = self.load_current(&mut st, 0.0, true).await;
        self.publish_player(&st);
        r.map(|()| uid)
    }

    /// Lets the queue carry on after the current song again.
    pub async fn release_solo(&self) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        st.solo = None;
        self.preload(&mut st).await
    }

    /// Gets songs' waveforms going before they're played.
    pub fn prepare(&self, specs: Vec<ItemSpec>) {
        for spec in specs.into_iter().take(MOST_PREPARED) {
            // A song that can't be found is reported when it's played.
            for item in self.resolve(vec![spec]).unwrap_or_default() {
                match &item.source {
                    Source::Track { track_id } => self.shared.waveforms.prepare(*track_id),
                    Source::Stream { url } => self.shared.waveforms.prepare_stream(url),
                }
            }
        }
    }

    pub async fn play(&self) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        if st.queue.current().is_none() {
            return Ok(());
        }
        let r = match (&st.mpv, st.loaded) {
            (Some(mpv), Some(_)) => {
                let mpv = mpv.clone();
                st.playing = true;
                mpv.set("pause", json!(false)).await.map_err(PlayError::Mpv)
            }
            _ => {
                // Pressing play again gives the song all its tries again.
                let picked = st.picked;
                fresh_start(&mut st, picked);
                let at = st.position;
                self.load_current(&mut st, at, true).await
            }
        };
        self.publish_player(&st);
        r
    }

    pub async fn pause(&self) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        if st.autoplay.waiting.take().is_some() {
            st.loading = false;
        }
        self.cut_outgoing(&mut st).await;
        st.playing = false;
        let r = match (&st.mpv, st.loaded) {
            (Some(mpv), Some(_)) => mpv.set("pause", json!(true)).await.map_err(PlayError::Mpv),
            _ => Ok(()),
        };
        self.save_position(&mut st);
        self.publish_player(&st);
        r
    }

    pub async fn toggle(&self) -> Result<(), PlayError> {
        let playing = self.state.lock().await.playing;
        if playing {
            self.pause().await
        } else {
            self.play().await
        }
    }

    pub async fn next(&self) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        let r = match st.queue.next_index() {
            Some(i) => {
                st.queue.set_current_index(i);
                fresh_start(&mut st, None);
                self.go_to_current(&mut st).await
            }
            None => {
                st.stop_after = false;
                // The last song is moved on from, so it stops being the one
                // that's playing.
                self.end_listen(&mut st, false);
                self.stop(&mut st).await;
                // Skipping past the last song is where Autoplay comes in.
                fresh_start(&mut st, None);
                self.wait_for_autoplay(&mut st, None);
                Ok(())
            }
        };
        self.publish_player(&st);
        r
    }

    /// "Stop after this song": playback stops when the current song ends.
    /// Off again once it has stopped, or when another song is played.
    pub async fn set_stop_after(&self, on: bool) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        if on && st.queue.current().is_none() {
            return Err(PlayError::Invalid("nothing is playing".into()));
        }
        st.stop_after = on;
        // Nothing waits in mpv after this song while it's on.
        let r = self.preload(&mut st).await;
        self.publish_player(&st);
        r
    }

    /// Sleep timer: pause after this long. `None` turns it off. Skipping or
    /// picking another song leaves it running.
    pub async fn set_sleep(&self, after: Option<Duration>) {
        let mut st = self.state.lock().await;
        st.sleeps += 1;
        let number = st.sleeps;
        st.sleep = after.map(|d| (number, unix_now() + d.as_secs() as i64));
        if let Some(after) = after {
            let engine = self.clone();
            tokio::spawn(async move {
                tokio::time::sleep(after).await;
                engine.sleep_over(number).await;
            });
        }
        self.publish_player(&st);
    }

    async fn sleep_over(&self, number: u64) {
        {
            let mut st = self.state.lock().await;
            // Turned off or set again since.
            if st.sleep.map(|s| s.0) != Some(number) {
                return;
            }
            st.sleep = None;
        }
        if let Err(e) = self.pause().await {
            tracing::warn!("the sleep timer couldn't pause: {e}");
        }
    }

    /// The output devices mpv sees now, and the one chosen. Starts mpv
    /// (idle, silent) when it isn't running yet.
    pub async fn devices(&self) -> Result<Devices, PlayError> {
        let mut st = self.state.lock().await;
        let mpv = self.ensure_mpv(&mut st).await?;
        let devices = list_devices(&mpv).await?;
        let chosen = self.saved_device();
        let missing = chosen
            .as_ref()
            .is_some_and(|c| !devices.iter().any(|d| &d.name == c));
        Ok(Devices {
            devices,
            chosen,
            missing,
        })
    }

    /// Plays through this device from now on (`None`: the system's
    /// default), and remembers it. Only a device mpv lists is accepted.
    pub async fn set_device(&self, name: Option<String>) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        let mpv = self.ensure_mpv(&mut st).await?;
        self.end_fade(&mut st).await;
        if let Some(n) = &name {
            let devices = list_devices(&mpv).await?;
            if !devices.iter().any(|d| &d.name == n) {
                return Err(PlayError::NotFound(
                    "that output device isn't connected".into(),
                ));
            }
        }
        mpv.set("audio-device", json!(name.as_deref().unwrap_or("auto")))
            .await
            .map_err(PlayError::Mpv)?;
        murmur_core::settings::set(&self.shared.db.conn(), DEVICE_KEY, &name)?;
        Ok(())
    }

    fn saved_device(&self) -> Option<String> {
        murmur_core::settings::get::<Option<String>>(&self.shared.db.conn(), DEVICE_KEY)
            .ok()
            .flatten()
            .flatten()
    }

    /// A newly started mpv plays through the chosen device when it's
    /// connected; otherwise through the system's default.
    async fn apply_device(&self, mpv: &Mpv) {
        let Some(name) = self.saved_device() else {
            return;
        };
        match list_devices(mpv).await {
            Ok(list) if list.iter().any(|d| d.name == name) => {
                if let Err(e) = mpv.set("audio-device", json!(name)).await {
                    tracing::warn!("couldn't switch to the chosen output device: {e:#}");
                }
            }
            Ok(_) => tracing::info!("the chosen output device isn't connected; using the default"),
            Err(e) => tracing::warn!("couldn't list output devices: {e}"),
        }
    }

    pub async fn previous(&self) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        let from = self.begins_at(&st);
        let r = match st.queue.previous(st.position - from) {
            Previous::Restart => self.seek_locked(&mut st, from).await,
            Previous::Go(i) => {
                st.queue.set_current_index(i);
                // Skipping on from a song gone back to would only return to
                // the one just left, so it counts as picked.
                let picked = st.queue.current().map(|i| i.uid);
                fresh_start(&mut st, picked);
                self.go_to_current(&mut st).await
            }
        };
        self.publish_player(&st);
        r
    }

    pub async fn seek(&self, position: f64) -> Result<(), PlayError> {
        self.seek_in(position, None).await
    }

    /// Seeks in the song the user was looking at, when `uid` says which.
    /// During a crossfade that can be the one going out, which is then gone
    /// back to. A song that's no longer playing is left alone.
    pub async fn seek_in(&self, position: f64, uid: Option<Uid>) -> Result<(), PlayError> {
        if !position.is_finite() {
            return Err(PlayError::Invalid(
                "position must be a number of seconds".into(),
            ));
        }
        let mut st = self.state.lock().await;
        let current = st.queue.current().map(|i| i.uid);
        let r = match uid {
            Some(uid) if current != Some(uid) => {
                if !self.is_fading_out(&st, uid) {
                    return Ok(());
                }
                self.take_back(&mut st, position).await
            }
            _ => self.seek_locked(&mut st, position).await,
        };
        self.publish_player(&st);
        r
    }

    pub async fn set_volume(&self, volume: f64) -> Result<(), PlayError> {
        if !volume.is_finite() {
            return Err(PlayError::Invalid("volume must be 0 to 100".into()));
        }
        let mut st = self.state.lock().await;
        st.volume = volume.clamp(0.0, 100.0);
        let v = st.volume;
        // A crossfade sets the volumes itself, from this one.
        let r = match st.mpv.as_ref().filter(|_| !st.fade.active()) {
            Some(mpv) => mpv.set("volume", json!(v)).await.map_err(PlayError::Mpv),
            None => Ok(()),
        };
        store::save_volume(&self.shared.db.conn(), st.volume, st.muted)?;
        self.publish_player(&st);
        r
    }

    pub async fn set_muted(&self, muted: bool) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        self.end_fade(&mut st).await;
        st.muted = muted;
        let r = match &st.mpv {
            Some(mpv) => mpv.set("mute", json!(muted)).await.map_err(PlayError::Mpv),
            None => Ok(()),
        };
        store::save_volume(&self.shared.db.conn(), st.volume, st.muted)?;
        self.publish_player(&st);
        r
    }

    /// `similar`, when given, also says whether shuffle mixes similar songs
    /// into a playlist.
    pub async fn set_shuffle(&self, on: bool, similar: Option<bool>) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        if let Some(s) = similar {
            murmur_core::settings::set(&self.shared.db.conn(), similar::KEY, &s)?;
            st.similar = s;
        }
        if !(on && st.similar) {
            st.queue.drop_suggested();
        }
        let State { queue, rng, .. } = &mut *st;
        queue.set_shuffle(on, rng);
        self.queue_changed(&mut st);
        let r = self.preload(&mut st).await;
        self.top_up_if_playing(&mut st);
        self.publish_player(&st);
        r
    }

    pub async fn set_repeat(&self, repeat: Repeat) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        st.queue.repeat = repeat;
        store::save_queue(&mut self.shared.db.conn(), &st.queue)?;
        // A list that repeats never runs out.
        if repeat != Repeat::Off {
            st.autoplay.reset();
            if st.queue.drop_autoplay(true) {
                self.queue_changed(&mut st);
            }
        }
        let r = self.preload(&mut st).await;
        self.top_up_if_playing(&mut st);
        self.publish_player(&st);
        r
    }

    /// "Play next": right after the current song.
    pub async fn queue_next(&self, specs: Vec<ItemSpec>) -> Result<(), PlayError> {
        let items = as_the_owners(self.resolve(specs)?);
        let mut st = self.state.lock().await;
        if st.queue.play_next(items) {
            st.position = 0.0;
        }
        self.after_queue_edit(&mut st).await
    }

    /// "Add to queue": at the end.
    pub async fn queue_add(&self, specs: Vec<ItemSpec>) -> Result<(), PlayError> {
        let items = as_the_owners(self.resolve(specs)?);
        let mut st = self.state.lock().await;
        if st.queue.add(items) {
            st.position = 0.0;
        }
        self.after_queue_edit(&mut st).await
    }

    /// The next part of the list play number `of` is still reading: it joins
    /// the queue, unless something else has played or the queue was cleared.
    pub async fn queue_rest(&self, specs: Vec<ItemSpec>, of: u64) -> Result<(), PlayError> {
        let items = as_the_owners(self.resolve(specs)?);
        let mut st = self.state.lock().await;
        if st.coming != Some(of) {
            return Ok(());
        }
        let State { queue, rng, .. } = &mut *st;
        if queue.add_rest(items, rng) {
            st.position = 0.0;
        }
        self.after_queue_edit(&mut st).await
    }

    /// Puts songs into the queue at index `at` (undoing a removal or a clear).
    pub async fn queue_insert(&self, specs: Vec<ItemSpec>, at: usize) -> Result<(), PlayError> {
        let items = self.resolve(specs)?;
        let mut st = self.state.lock().await;
        if st.queue.insert_at(at, items) {
            st.position = 0.0;
        }
        self.after_queue_edit(&mut st).await
    }

    pub async fn remove(&self, uid: Uid) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        let removed = st
            .queue
            .get(uid)
            .filter(|i| i.autoplay || i.suggested)
            .cloned();
        st.queue
            .remove(uid)
            .map_err(|e| PlayError::Invalid(e.to_string()))?;
        // A song Murmur added that the user took out isn't offered again.
        if let Some(i) = removed {
            st.autoplay.dismiss(&i);
        }
        self.after_queue_edit(&mut st).await
    }

    pub async fn move_item(
        &self,
        uid: Uid,
        to: usize,
        autoplay: Option<bool>,
    ) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        st.queue
            .move_to(uid, to, autoplay)
            .map_err(|e| PlayError::NotFound(e.to_string()))?;
        self.after_queue_edit(&mut st).await
    }

    pub async fn clear(&self) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        st.queue.clear();
        st.coming = None;
        self.after_queue_edit(&mut st).await
    }

    /// Plays an item that's already in the queue.
    pub async fn jump(&self, uid: Uid) -> Result<(), PlayError> {
        let mut st = self.state.lock().await;
        if !st.queue.jump(uid) {
            return Err(PlayError::NotFound(
                "that song isn't in the queue anymore".into(),
            ));
        }
        fresh_start(&mut st, Some(uid));
        let r = self.go_to_current(&mut st).await;
        self.publish_player(&st);
        r
    }

    /// Saves where playback is and stops mpv. Called when the server stops.
    pub async fn shutdown(&self) {
        let mut st = self.state.lock().await;
        self.save_position(&mut st);
        // The song in the player has been heard this far.
        if let Some(l) = st.listen.as_ref() {
            self.save_heard(l);
        }
        self.end_fade(&mut st).await;
        self.stop_opening(&mut st, None);
        self.stop_next_lookup(&mut st, None);
        self.shared.addresses.close();
        if let Some(mpv) = st.mpv.take() {
            // Its events are no longer wanted.
            st.spawned += 1;
            st.generation = st.spawned;
            mpv.quit().await;
        }
    }

    // ----- Internals ------------------------------------------------------

    /// Turns what the UI sent into queue items. Links follow the same rules
    /// as downloads; a link to a song that's already in the library plays
    /// the local file instead of streaming it.
    fn resolve(&self, specs: Vec<ItemSpec>) -> Result<Vec<Item>, PlayError> {
        let conn = self.shared.db.conn();
        let mut items = Vec::with_capacity(specs.len());
        for spec in specs {
            let pages = spec.pages.and_then(crate::queue::Pages::checked);
            let mut item = match (spec.track_id, spec.url) {
                (Some(id), None) => {
                    let t = merge::resolve(&conn, id)?
                        .ok_or_else(|| PlayError::NotFound(format!("no track {id}")))?;
                    let has_file = t.file_path.is_some() && !t.file_missing;
                    match (has_file, &t.source_url) {
                        (true, _) => track_item(&t),
                        // A streaming-only library entry plays from its link,
                        // and so does a song whose file was deleted: as a
                        // stream, so its waveform is measured from the stream.
                        (false, Some(url)) => {
                            let clean = source_url::clean(url)
                                .map_err(|e| PlayError::Invalid(e.to_string()))?;
                            stream_item(&t, clean.url)
                        }
                        // A file gone, and no link: the player says so.
                        (false, None) if t.file_path.is_some() => track_item(&t),
                        (false, None) => {
                            return Err(PlayError::Invalid(format!(
                                "“{}” has no file or link to play",
                                t.title
                            )))
                        }
                    }
                }
                (None, Some(url)) => {
                    let clean =
                        source_url::clean(&url).map_err(|e| PlayError::Invalid(e.to_string()))?;
                    // By its own link, or one the user said is the same song.
                    let local = tracks::find_song(
                        &conn,
                        clean.site.source(),
                        clean.source_id.as_deref(),
                        Some(&clean.url),
                    )?
                    .filter(|t| {
                        t.file_path
                            .as_deref()
                            .is_some_and(|p| Path::new(p).is_file())
                    });
                    match local {
                        Some(t) => track_item(&t),
                        None => {
                            let mut item = Item::new(Source::Stream { url: clean.url });
                            let hint = |v: Option<String>| {
                                v.map(|s| s.trim().chars().take(500).collect::<String>())
                                    .filter(|s| !s.is_empty())
                            };
                            item.title = hint(spec.title);
                            item.artist = hint(spec.artist);
                            item.duration = spec.duration.filter(|d| d.is_finite() && *d > 0.0);
                            item.cover_url = spec
                                .cover_url
                                .filter(|c| c.starts_with("https://") && c.len() < 2000);
                            item
                        }
                    }
                }
                _ => {
                    return Err(PlayError::Invalid(
                        "each item needs either a track_id or a url".into(),
                    ))
                }
            };
            item.pages = pages.map(Box::new);
            item.autoplay = spec.autoplay;
            item.suggested = spec.suggested && !spec.autoplay;
            items.push(item);
        }
        Ok(items)
    }

    async fn after_queue_edit(&self, st: &mut State) -> Result<(), PlayError> {
        self.queue_changed(st);
        self.fetch_stream_info(st);
        let r = self.preload(st).await;
        self.top_up_if_playing(st);
        self.publish_player(st);
        r
    }

    /// Plays the (new) current item from its start.
    async fn go_to_current(&self, st: &mut State) -> Result<(), PlayError> {
        st.position = 0.0;
        // "Stop after this song" was for the song moved away from.
        st.stop_after = false;
        self.queue_changed(st);
        self.load_current(st, 0.0, true).await
    }

    async fn stop(&self, st: &mut State) {
        st.autoplay.waiting = None;
        self.stop_opening(st, None);
        self.stop_next_lookup(st, None);
        self.end_fade(st).await;
        if let (Some(mpv), Some(_)) = (&st.mpv, st.loaded) {
            let _ = mpv.command(json!(["stop"])).await;
        }
        st.loaded = None;
        st.preloaded = None;
        st.playing = false;
        st.loading = false;
        st.position = 0.0;
        self.save_position(st);
    }

    async fn seek_locked(&self, st: &mut State, position: f64) -> Result<(), PlayError> {
        self.cut_outgoing(st).await;
        let mut position = position.max(0.0);
        if let Some(d) = st.duration {
            position = position.min(d);
        }
        st.position = position;
        if let Some(l) = st.listen.as_mut() {
            l.jumped();
        }
        // Into a part and they're followed from there; outside, it plays whole.
        self.follow_from(st, position);
        let r = match (&st.mpv, st.loaded) {
            (Some(mpv), Some(_)) => mpv
                .command(json!(["seek", position, "absolute"]))
                .await
                .map(|_| ())
                .map_err(PlayError::Mpv),
            _ => Ok(()),
        };
        // mpv refuses to seek in a song it's still opening. A key pressed just
        // after a skip isn't a failure worth telling anyone about.
        let r = r.or_else(|e| if st.loading { Ok(()) } else { Err(e) });
        self.save_position(st);
        self.publish_position(st);
        // Those showing how far in the song is have to hear of the jump.
        if st.listen.as_ref().is_some_and(|l| l.announced) && !st.told_paused {
            self.shared
                .listens
                .publish(ListenEvent::Resumed { position });
        }
        r
    }

    /// How to start an mpv at this volume. The returned future borrows
    /// nothing from the state, so a second mpv can start without its lock.
    fn launch(
        &self,
        st: &State,
        volume: f64,
    ) -> impl std::future::Future<Output = Result<Launch, PlayError>> + Send + 'static {
        let shared = self.shared.clone();
        let normalize = self.normalizing(&st.sound);
        let muted = st.muted;
        async move {
            let (cfg, tools) = (&shared.cfg, &shared.tools);
            let program = tools
                .find(Tool::Mpv, Some(&cfg.mpv))
                .map_err(|e| PlayError::MpvMissing(format!("{e} It's needed for all playback.")))?
                .path;
            let disable_media_controls = *shared
                .media_controls_option
                .get_or_init(|| mpv::supports_option(&program, "--media-controls=no"))
                .await;
            Ok(Launch {
                program,
                yt_dlp: tools
                    .find(Tool::YtDlp, Some(&cfg.yt_dlp))
                    .ok()
                    .map(|l| l.path),
                js_runtime: tools
                    .js_runtime(cfg.node.as_deref())
                    .ok()
                    .map(|l| l.js_runtime_arg()),
                normalize,
                volume,
                muted,
                audio_output: cfg.audio_output.clone(),
                disable_media_controls,
            })
        }
    }

    async fn ensure_mpv(&self, st: &mut State) -> Result<Arc<Mpv>, PlayError> {
        if let Some(m) = &st.mpv {
            return Ok(m.clone());
        }
        let launch = self.launch(st, st.volume).await?;
        st.spawned += 1;
        st.generation = st.spawned;
        let mpv = Mpv::start(&launch, self.shared.mpv_events.clone(), st.generation)
            .await
            .map_err(PlayError::Mpv)?;
        let mpv = Arc::new(mpv);
        self.apply_device(&mpv).await;
        self.apply_launch_sound(&mpv, &st.sound).await;
        st.own_filters = false;
        st.mpv = Some(mpv.clone());
        Ok(mpv)
    }

    /// A queued library song whose file is gone now (deleted after it was
    /// queued, or in a queue saved before) becomes its stream, like a song
    /// that was never downloaded: it plays, and its waveform is measured,
    /// from its link. True when the item changed.
    fn stream_if_file_gone(&self, st: &mut State, uid: Uid) -> bool {
        let Some(item) = st.queue.get_mut(uid) else {
            return false;
        };
        let Source::Track { track_id } = item.source else {
            return false;
        };
        let Ok(Some(t)) = merge::resolve(&self.shared.db.conn(), track_id) else {
            return false;
        };
        if !t.file_missing {
            return false;
        }
        let Some(url) = t
            .source_url
            .as_deref()
            .and_then(|u| source_url::clean(u).ok())
        else {
            return false;
        };
        let pages = item.pages.take();
        let (autoplay, suggested) = (item.autoplay, item.suggested);
        let mut s = stream_item(&t, url.url);
        s.autoplay = autoplay;
        s.suggested = suggested;
        s.uid = item.uid;
        s.pages = pages;
        *item = s;
        true
    }

    /// Asks for the current library song's link to be looked at soon (see
    /// `track_sources::look_soon`). After a start (`played`), only a song
    /// marked as removed is worth it.
    fn doubt_source(&self, st: &State, played: bool) {
        let Some(item) = st.queue.current() else {
            return;
        };
        let conn = self.shared.db.conn();
        let track = match &item.source {
            Source::Track { track_id } => merge::resolve(&conn, *track_id),
            Source::Stream { url } => tracks::find_by_source_url(&conn, url),
        };
        let asked = track.and_then(|t| match t {
            // A downloaded song plays its file, whatever its site did.
            Some(t)
                if if played {
                    t.source_gone
                } else {
                    streams(item, &t)
                } =>
            {
                track_sources::look_soon(&conn, t.id)
            }
            _ => Ok(()),
        });
        if let Err(e) = asked {
            tracing::warn!("a song's link wasn't queued for a look: {e}");
        }
    }

    /// What mpv opens for an item: the file, or the cleaned stream link.
    fn target(&self, item: &Item) -> Result<String, PlayError> {
        match &item.source {
            Source::Stream { url } => Ok(url.clone()),
            Source::Track { track_id } => {
                let t = merge::resolve(&self.shared.db.conn(), *track_id)?.ok_or_else(|| {
                    PlayError::NotFound(format!("track {track_id} isn't in the library anymore"))
                })?;
                if let Some(path) = t.file_path.as_ref().filter(|p| Path::new(p).is_file()) {
                    return Ok(path.clone());
                }
                // The file is gone (moved drive, deleted outside Murmur),
                // but the song still has its link: stream it instead. The
                // song keeps its "missing" mark in Library check.
                t.source_url
                    .as_deref()
                    .and_then(|u| source_url::clean(u).ok())
                    .map(|c| c.url)
                    .ok_or_else(|| {
                        PlayError::NotFound(format!("the file for “{}” is missing", t.title))
                    })
            }
        }
    }

    /// Per-file mpv options: where to start, loudness and the equalizer.
    fn file_options(&self, st: &mut State, item: &Item, start: f64) -> MpvOptions {
        let mut o = Vec::new();
        if start > 0.0 {
            o.push(("start", format!("{start:.3}")));
        }
        let on = self.normalizing(&st.sound);
        let gain = self.fallback_gain(item, &st.sound);
        if on && matches!(item.source, Source::Track { .. }) && gain != 0.0 {
            // Used only when the file has no ReplayGain tags.
            o.push(("replaygain-fallback", format!("{gain:.2}")));
        }
        let af = effects::chain(&st.sound, on, self.plays_a_stream(item));
        st.own_filters |= !af.is_empty();
        if st.own_filters {
            // Quoted by length: the filter list has commas of its own.
            o.push(("af", format!("%{}%{af}", af.len())));
        }
        o
    }

    /// What mpv opens for an item, and how. `found` is its address, when it's
    /// a stream and that's known; without it, mpv's own hook looks it up.
    pub(crate) fn source(
        &self,
        st: &mut State,
        item: &Item,
        found: Option<&Found>,
        start: f64,
    ) -> Result<(String, MpvOptions), PlayError> {
        let mut options = self.file_options(st, item, start);
        if !self.plays_a_stream(item) {
            return Ok((self.target(item)?, options));
        }
        let Some(audio) = found.and_then(|f| f.audio.as_ref()) else {
            // Straight to yt-dlp, instead of trying the page as a song first.
            // The copy, for a song that needed one: its own page won't open.
            let page = self.target(item)?;
            let page = self.shared.addresses.copy_of(&page).unwrap_or(page);
            return Ok((format!("ytdl://{page}"), options));
        };
        for (name, value) in &audio.options {
            options.push((name, format!("%{}%{value}", value.len())));
        }
        // Else mpv names the song after the address, and that name is kept.
        let known = found.and_then(|f| f.info.title.as_ref());
        if let Some(t) = item.title.as_ref().or(known) {
            options.push(("force-media-title", format!("%{}%{t}", t.len())));
        }
        Ok((audio.url.clone(), options))
    }

    /// Plays the current item from `start` seconds. It shows, and the song
    /// before it stops, at once; a stream is heard when its address is known.
    pub(crate) async fn load_current(
        &self,
        st: &mut State,
        start: f64,
        play: bool,
    ) -> Result<(), PlayError> {
        self.load_current_after(st, start, play, Duration::ZERO)
            .await
    }

    async fn load_current_after(
        &self,
        st: &mut State,
        start: f64,
        play: bool,
        wait: Duration,
    ) -> Result<(), PlayError> {
        if let Some(uid) = st.queue.current().map(|i| i.uid) {
            if self.stream_if_file_gone(st, uid) {
                self.queue_changed(st);
            }
        }
        let Some(item) = st.queue.current().cloned() else {
            self.stop_opening(st, None);
            self.end_fade(st).await;
            return Ok(());
        };
        let start = if start == 0.0 {
            self.start_of(st, &item)
        } else {
            start
        };
        st.autoplay.waiting = None;
        st.playing = play;
        st.loading = true;
        st.awaiting_start = true;
        st.buffering = false;
        st.position = start;
        self.follow_from(st, start);
        st.duration = item.duration.or_else(|| {
            item.track_id()
                .and_then(|id| self.shared.waveforms.ready(id))
                .map(|w| w.duration)
        });
        st.error = None;
        self.publish_player(st);
        let page = match &item.source {
            Source::Stream { url } => Some(url.clone()),
            Source::Track { .. } => None,
        };
        self.stop_opening(st, page.as_deref());
        self.stop_next_lookup(st, page.as_deref());
        self.end_fade(st).await;
        match &item.source {
            Source::Track { track_id } => self.shared.waveforms.prepare(*track_id),
            // Only the stream that's playing is measured, never ones queued.
            Source::Stream { url } => self.shared.waveforms.prepare_stream(url),
        }
        let by_page = st.by_page == Some(item.uid);
        let found = page
            .as_deref()
            .filter(|_| !by_page)
            .and_then(|u| self.shared.addresses.ready(u));
        let result = match page {
            Some(url) if !wait.is_zero() || (found.is_none() && !by_page) => {
                self.look_up_and_open(st, url, wait, by_page).await
            }
            _ => self.open_current(st, found.as_deref()).await,
        };
        if let Err(e) = &result {
            self.couldnt_open(st, e);
        }
        result
    }

    fn couldnt_open(&self, st: &mut State, e: &PlayError) {
        self.end_listen(st, true);
        st.loaded = None;
        st.preloaded = None;
        st.playing = false;
        st.loading = false;
        st.error = Some(sentence(&e.to_string()));
    }

    /// Forgets the song on its way to mpv. Its lookup is called off too,
    /// unless `wanted` is the same link.
    fn stop_opening(&self, st: &mut State, wanted: Option<&str>) {
        if let Some(o) = st.opening.take() {
            o.task.abort();
            if wanted != Some(o.url.as_str()) {
                self.shared.addresses.abandon(&o.url);
            }
        }
    }

    fn stop_next_lookup(&self, st: &mut State, wanted: Option<&str>) {
        if let Some(l) = st.next_lookup.take() {
            l.task.abort();
            if wanted != Some(l.url.as_str()) {
                self.shared.addresses.abandon(&l.url);
            }
        }
    }

    /// Silences mpv, and opens the current item once its address is there.
    /// Nothing waits meanwhile, so another song can be picked any time.
    async fn look_up_and_open(
        &self,
        st: &mut State,
        url: String,
        wait: Duration,
        by_page: bool,
    ) -> Result<(), PlayError> {
        st.openings += 1;
        let number = st.openings;
        let engine = self.clone();
        let link = url.clone();
        let task = tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            let answer = if by_page {
                None
            } else {
                Some(engine.shared.addresses.get(&link).await)
            };
            let mut st = engine.state.lock().await;
            if st.opening.as_ref().map(|o| o.number) == Some(number) {
                st.opening = None;
                engine.address_came(&mut st, answer).await;
            }
        });
        st.opening = Some(Opening {
            number,
            url,
            task: task.abort_handle(),
        });
        let was_loaded = st.loaded.take().is_some();
        st.preloaded = None;
        let ready = match self.ensure_mpv(st).await {
            Ok(mpv) if was_loaded => mpv
                .command(json!(["stop"]))
                .await
                .map(|_| ())
                .map_err(PlayError::Mpv),
            Ok(_) => Ok(()),
            Err(e) => Err(e),
        };
        if ready.is_err() {
            self.stop_opening(st, None);
        }
        ready
    }

    /// Boxed, since a failed song leads to opening another.
    fn address_came<'a>(
        &'a self,
        st: &'a mut State,
        answer: Option<Result<Arc<Found>, Arc<str>>>,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let found = match answer {
                Some(Err(why)) => {
                    let failure = Failure {
                        why: why.to_string(),
                        lookup: true,
                    };
                    self.song_over(st, Some(failure)).await;
                    return;
                }
                Some(Ok(found)) => Some(found),
                None => None,
            };
            if let Err(e) = self.open_current(st, found.as_deref()).await {
                tracing::warn!("couldn't open the stream: {e}");
                self.couldnt_open(st, &e);
            }
            self.publish_player(st);
        })
    }

    /// Opens the current item in mpv, from the position it's at.
    async fn open_current(&self, st: &mut State, found: Option<&Found>) -> Result<(), PlayError> {
        let Some(item) = st.queue.current().cloned() else {
            return Ok(());
        };
        let (target, options) = self.source(st, &item, found, st.position)?;
        let mpv = self.ensure_mpv(st).await?;
        mpv.set("pause", json!(!st.playing))
            .await
            .map_err(PlayError::Mpv)?;
        let entry = mpv
            .load(&target, false, &options)
            .await
            .map_err(PlayError::Mpv)?;
        st.loaded = Some(entry);
        st.preloaded = None;
        st.awaiting_start = true;
        if let Source::Stream { url } = &item.source {
            tracing::info!(url = %url, "streaming");
        }
        self.preload(st).await
    }

    /// Makes mpv's playlist hold exactly the current item and the one that
    /// follows it, for gapless playback. A stream waits there by its page
    /// link until its address is known, then by that.
    pub(crate) async fn preload(&self, st: &mut State) -> Result<(), PlayError> {
        let (Some(mpv), Some(_)) = (st.mpv.clone(), st.loaded) else {
            st.preloaded = None;
            return Ok(());
        };
        let wanted = if halts(st) {
            None
        } else {
            st.queue.follow_on().map(|i| st.queue.items()[i].clone())
        };
        let found = match wanted.as_ref().map(|i| &i.source) {
            Some(Source::Stream { url }) => self.shared.addresses.ready(url),
            _ => None,
        };
        if wanted.as_ref().map(|i| i.uid) == st.preloaded.map(|p| p.0)
            && !(st.preloaded_by_page && found.is_some())
        {
            self.look_up_next(st);
            return Ok(());
        }
        // Drops everything but the current entry.
        mpv.command(json!(["playlist-clear"]))
            .await
            .map_err(PlayError::Mpv)?;
        st.preloaded = None;
        let Some(mut next) = wanted else {
            self.stop_next_lookup(st, None);
            return Ok(());
        };
        if self.stream_if_file_gone(st, next.uid) {
            self.queue_changed(st);
            next = st
                .queue
                .get_mut(next.uid)
                .map(|i| i.clone())
                .unwrap_or(next);
        }
        if let Some(id) = next.track_id() {
            self.shared.waveforms.prepare(id);
        }
        let from = self.start_of(st, &next);
        let Ok((target, options)) = self.source(st, &next, found.as_deref(), from) else {
            // Unplayable (file gone): playback stops after the current song.
            return Ok(());
        };
        let entry = mpv
            .load(&target, true, &options)
            .await
            .map_err(PlayError::Mpv)?;
        st.preloaded = Some((next.uid, entry));
        st.preloaded_by_page = self.plays_a_stream(&next) && found.is_none();
        self.look_up_next(st);
        Ok(())
    }

    /// Finds the next stream's address while this song plays, so it starts
    /// without a wait. Tries until it works or this song is over. Only once
    /// this song is heard: skipping through a list looks up nothing extra.
    fn look_up_next(&self, st: &mut State) {
        let next = st.preloaded.map(|p| p.0).filter(|_| st.preloaded_by_page);
        let link = next.and_then(|uid| match st.queue.get(uid).map(|i| &i.source) {
            Some(Source::Stream { url }) => Some((uid, url.clone())),
            _ => None,
        });
        let Some((uid, url)) = link else {
            self.stop_next_lookup(st, None);
            return;
        };
        if st.loading || st.next_lookup.as_ref().is_some_and(|l| l.uid == uid) {
            return;
        }
        self.stop_next_lookup(st, None);
        let engine = self.clone();
        let link = url.clone();
        let named = st
            .queue
            .get(uid)
            .is_some_and(|i| i.title.is_some() && i.cover_url.is_some());
        let search: BoxFuture<'static, ()> = Box::pin(async move {
            let mut waits = NEXT_WAITS.iter().chain(std::iter::repeat(&60));
            loop {
                let answer = engine.shared.addresses.get(&link).await;
                match answer {
                    // It also says what a bare link is called.
                    Ok(found) => {
                        if !named {
                            let info = found.info.clone();
                            engine.apply_stream_info(&link, info).await;
                        }
                        break;
                    }
                    Err(e) if waveform::is_protected(&e) || other_copy::is_age_restricted(&e) => {
                        return
                    }
                    Err(_) => {}
                }
                loop {
                    let wait = waits.next().copied().unwrap_or(60);
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                    // A paused song can stay so for hours.
                    if engine.state.lock().await.playing {
                        break;
                    }
                }
            }
            let mut st = engine.state.lock().await;
            if st.preloaded.map(|p| p.0) == Some(uid) {
                if let Err(e) = engine.preload(&mut st).await {
                    tracing::warn!("couldn't preload the next song: {e}");
                }
            }
        });
        st.next_lookup = Some(NextLookup {
            uid,
            url,
            task: tokio::spawn(search).abort_handle(),
        });
    }

    async fn on_mpv_event(&self, st: &mut State, ev: Event) {
        match ev {
            Event::StartFile { entry_id } => {
                if st.loaded == Some(entry_id) {
                    st.awaiting_start = false;
                    return;
                }
                let Some((uid, entry)) = st.preloaded else {
                    return;
                };
                if entry != entry_id {
                    return;
                }
                // mpv moved on by itself: gapless advance. The song before
                // ended by itself, so it's never a skip.
                self.end_listen(st, true);
                st.queue.jump(uid);
                st.picked = None;
                st.loaded = Some(entry);
                st.preloaded = None;
                st.position = st.queue.current().map_or(0.0, |i| self.start_of(st, i));
                self.follow_from(st, st.position);
                st.duration = st.queue.current().and_then(|i| i.duration);
                st.loading = true;
                st.awaiting_start = false;
                st.error = None;
                self.queue_changed(st);
                if let Err(e) = self.preload(st).await {
                    tracing::warn!("couldn't preload the next song: {e}");
                }
                self.save_position(st);
                self.publish_player(st);
            }
            Event::FileLoaded => {
                if st.awaiting_start {
                    return;
                }
                st.loading = false;
                st.retried = None;
                st.picked = None;
                st.failed_in_row = 0;
                // It plays after all: its "removed" mark may be out of date.
                self.doubt_source(st, true);
                // Only a song that really started asks for more, so songs
                // that fail can never keep Autoplay going by themselves.
                self.top_up(st);
                self.look_up_next(st);
                self.publish_player(st);
            }
            Event::EndFile {
                entry_id,
                reason,
                error,
            } => {
                if st.loaded != Some(entry_id) {
                    return;
                }
                match reason.as_str() {
                    "eof" => self.song_over(st, None).await,
                    "error" => {
                        let failure = Failure {
                            why: error.unwrap_or_else(|| "unknown error".into()),
                            lookup: false,
                        };
                        self.song_over(st, Some(failure)).await;
                    }
                    _ => self.publish_player(st),
                }
            }
            Event::Property { name, value } => {
                self.on_property(st, &name, value);
                if name == "time-pos" {
                    self.follow_tick(st).await;
                }
            }
            Event::Gone => {
                let was_playing = st.playing;
                st.mpv = None;
                st.core_idle = true;
                if st.opening.is_some() {
                    // Nothing was open in it; the song coming starts another.
                    return;
                }
                st.loaded = None;
                st.preloaded = None;
                st.playing = false;
                st.loading = false;
                self.end_listen(st, true);
                if was_playing {
                    st.error =
                        Some("mpv stopped unexpectedly. Press play to start it again.".into());
                }
                self.save_position(st);
                self.publish_player(st);
            }
        }
    }

    /// The current song ended by itself, or couldn't be played.
    async fn song_over(&self, st: &mut State, failure: Option<Failure>) {
        // Not a skip.
        self.end_listen(st, true);
        let failed = failure.is_some();
        let mut start_failed = false;
        let mut gave_up = false;
        let mut too_young = false;
        let cur_uid = st.queue.current().map(|i| i.uid);
        if let Some(Failure { why, lookup }) = failure {
            let title = st
                .queue
                .current()
                .and_then(|i| i.title.clone())
                .unwrap_or_else(|| "this song".into());
            tracing::warn!(title = %title, "couldn't play: {why}");
            // A stream that fails to start gets more tries. Without
            // them mpv would silently move on to the preloaded song.
            let page = match st.queue.current().map(|i| &i.source) {
                Some(Source::Stream { url }) => Some(url.clone()),
                _ => None,
            };
            let is_stream = page.is_some();
            let protected = page.as_deref().is_some_and(|url| {
                waveform::is_protected(&why) || self.shared.waveforms.stream_protected(url)
            });
            // No copy to be had: asking again changes nothing.
            too_young = lookup && other_copy::is_age_restricted(&why);
            let tries = match (st.retried, cur_uid) {
                (Some((u, n)), Some(c)) if u == c => n,
                _ => 0,
            };
            if let Some(url) = page.as_deref().filter(|_| !lookup) {
                // The address may be what's wrong. One found the fast way is
                // looked up again the usual way. Otherwise the next try lets
                // mpv find one itself, and the one after that starts afresh.
                let fast = self.shared.addresses.forget(url);
                let was_by_page = st.by_page.is_some() && st.by_page == cur_uid;
                st.by_page = cur_uid.filter(|_| !was_by_page && !fast);
            }
            if is_stream && st.loading && tries < STREAM_RETRIES && !protected && !too_young {
                if let Some(c) = cur_uid {
                    st.retried = Some((c, tries + 1));
                }
                tracing::info!(title = %title, attempt = tries + 2, "retrying the stream");
                // A flagged address often clears a moment later.
                let wait = if tries > 0 {
                    RETRY_WAIT
                } else {
                    Duration::ZERO
                };
                let (at, play) = (st.position, st.playing);
                match self.load_current_after(st, at, play, wait).await {
                    Ok(()) => {
                        self.publish_player(st);
                        return;
                    }
                    Err(e) => tracing::warn!("retry failed to open: {e}"),
                }
            }
            // Still won't start: move on to the next song, unless the
            // user picked this one, or so many have failed that the
            // trouble is probably the connection or the site itself.
            start_failed = is_stream && st.loading;
            // The site may have taken it down.
            if st.loading && !protected {
                self.doubt_source(st, false);
            }
            if start_failed {
                st.failed_in_row = st.failed_in_row.saturating_add(1);
            }
            gave_up = st.failed_in_row >= MAX_FAILED_IN_ROW;
            let skip_to = st
                .queue
                .next_index()
                .filter(|&i| Some(i) != st.queue.current_index())
                .filter(|_| start_failed && !gave_up && !halts(st) && st.picked != cur_uid);
            let why = plain(&why);
            st.error = Some(if protected {
                protected_message(st)
            } else if start_failed && gave_up {
                format!(
                    "Couldn't start “{title}”: {why}. Playback stopped after {MAX_FAILED_IN_ROW} songs in a row couldn't play."
                )
            } else {
                format!(
                    "Couldn't start “{title}”: {why}. Playback stopped here instead of skipping."
                )
            });
            // mpv doesn't say why yt-dlp failed; a newer one may fix it. A
            // failed lookup has passed its reason on already.
            if is_stream && !lookup {
                let tools = &self.shared.tools;
                if let Ok(y) = tools.find(Tool::YtDlp, Some(&self.shared.cfg.yt_dlp)) {
                    tools.yt_dlp_stream_failed(&y.path);
                }
            }
            if let Some(i) = skip_to {
                let skipped = SkippedView {
                    title: st.queue.current().and_then(|i| i.title.clone()),
                    age_restricted: too_young,
                };
                let _ = self.shared.changes.send(Change::Skipped(skipped));
                st.queue.set_current_index(i);
                st.position = 0.0;
                self.queue_changed(st);
                let play = st.playing;
                if let Err(e) = self.load_current(st, 0.0, play).await {
                    tracing::warn!("couldn't open the next song: {e}");
                }
                self.save_position(st);
                self.publish_player(st);
                return;
            }
            // Not skipping: never let mpv carry on to the next song by
            // itself; stop here so the message stays visible.
            if let Some(mpv) = st.mpv.clone() {
                let _ = mpv.command(json!(["stop"])).await;
            }
            st.preloaded = None;
        }
        if st.preloaded.is_none() {
            // The end of the queue, or "stop after this song".
            st.loaded = None;
            st.playing = false;
            st.loading = false;
            st.position = 0.0;
            let next = st.queue.next_index();
            if st.stop_after {
                st.stop_after = false;
                // The next song waits, ready for Play.
                if let Some(i) = st.queue.next_index() {
                    st.queue.set_current_index(i);
                    st.duration = st.queue.current().and_then(|i| i.duration);
                    self.queue_changed(st);
                }
            } else if st.solo.is_some() && st.solo == cur_uid {
                // A song played by itself ends there.
            } else if next.is_none() {
                // The list ran out. A last song that wouldn't start is
                // passed over too, within the same limits as any other.
                let go_on = !failed || (start_failed && !gave_up && st.picked != cur_uid);
                if go_on {
                    let skipped = start_failed.then(|| SkippedView {
                        title: st.queue.current().and_then(|i| i.title.clone()),
                        age_restricted: too_young,
                    });
                    self.wait_for_autoplay(st, skipped);
                }
            }
            self.save_position(st);
        }
        self.publish_player(st);
    }

    fn on_property(&self, st: &mut State, name: &str, value: Value) {
        // Before the checks below: missed once, it wouldn't be said again.
        if name == "core-idle" {
            let idle = value.as_bool().unwrap_or(true);
            if idle != st.core_idle {
                st.core_idle = idle;
                self.publish_player(st);
            }
            return;
        }
        if st.loaded.is_none() {
            return;
        }
        if st.awaiting_start && matches!(name, "time-pos" | "duration") {
            return;
        }
        match name {
            "time-pos" => {
                let Some(p) = value.as_f64() else { return };
                st.position = p.max(0.0);
                if st.playing {
                    self.track_listen(st);
                }
                if st.loading {
                    st.loading = false;
                    self.publish_player(st);
                }
                if st.last_position_sent.elapsed() >= POSITION_EVERY {
                    self.publish_position(st);
                }
                if st.last_saved.elapsed() >= SAVE_EVERY {
                    self.save_position(st);
                }
            }
            "duration" => {
                let Some(d) = value.as_f64().filter(|d| *d > 0.0) else {
                    return;
                };
                st.duration = Some(d);
                if let Some(uid) = st.queue.current().map(|i| i.uid) {
                    if let Some(item) = st.queue.get_mut(uid) {
                        if item.duration.is_none() {
                            item.duration = Some(d);
                        }
                    }
                }
                self.publish_player(st);
            }
            "pause" => {
                let Some(paused) = value.as_bool() else {
                    return;
                };
                // Told whenever it really changes, even when pause() or play()
                // already flipped `playing`: that happens before mpv answers,
                // and going by it alone left the status running while paused.
                if paused != st.told_paused {
                    st.told_paused = paused;
                    if st.listen.is_some() {
                        self.shared.listens.publish(if paused {
                            ListenEvent::Paused
                        } else {
                            ListenEvent::Resumed {
                                position: st.position,
                            }
                        });
                    }
                }
                if st.playing == paused {
                    st.playing = !paused;
                    self.publish_player(st);
                }
            }
            "paused-for-cache" => {
                let b = value.as_bool().unwrap_or(false);
                if b != st.buffering {
                    st.buffering = b;
                    self.publish_player(st);
                }
            }
            "media-title" => {
                // A stream's title from mpv, until yt-dlp's metadata arrives.
                let Some(t) = value.as_str().filter(|t| !t.is_empty()) else {
                    return;
                };
                let Some(uid) = st.queue.current().map(|i| i.uid) else {
                    return;
                };
                if let Some(item) = st.queue.get_mut(uid) {
                    if matches!(item.source, Source::Stream { .. }) && item.title.is_none() {
                        item.title = Some(t.to_string());
                        self.queue_changed(st);
                        self.publish_player(st);
                    }
                }
            }
            _ => {}
        }
    }

    /// A waveform finished: tell the UI, and fill in the track's length.
    /// A stream's waveform is ready or failed. If the site turned out to
    /// protect the playing song (DRM), the player says so plainly.
    async fn on_stream_waveform(&self, url: String) {
        if self.shared.waveforms.stream_protected(&url) {
            let mut st = self.state.lock().await;
            let playing = matches!(
                st.queue.current().map(|i| &i.source),
                Some(Source::Stream { url: u }) if *u == url
            );
            if playing {
                st.error = Some(protected_message(&st));
                self.publish_player(&st);
            }
        }
        let _ = self.shared.changes.send(Change::StreamWaveform(url));
    }

    async fn on_waveform(&self, track_id: i64) {
        let _ = self.shared.changes.send(Change::Waveform(track_id));
        let Some(w) = self.shared.waveforms.ready(track_id) else {
            return;
        };
        let mut st = self.state.lock().await;
        let mut changed = false;
        for item in st.queue.items_mut() {
            if item.track_id() == Some(track_id) && item.duration.is_none() {
                item.duration = Some(w.duration);
                changed = true;
            }
        }
        if st.queue.current().and_then(Item::track_id) == Some(track_id) && st.duration.is_none() {
            st.duration = Some(w.duration);
            changed = true;
        }
        if changed {
            self.queue_changed(&mut st);
            self.publish_player(&st);
        }
    }

    /// Reads titles and covers for streams that don't have them yet.
    pub(crate) fn fetch_stream_info(&self, st: &State) {
        let mut urls: Vec<String> = st
            .queue
            .items()
            .iter()
            .filter(|i| i.title.is_none() || i.cover_url.is_none())
            .filter_map(|i| match &i.source {
                Source::Stream { url } => Some(url.clone()),
                _ => None,
            })
            .collect();
        urls.sort();
        urls.dedup();
        if urls.is_empty() {
            return;
        }
        let tools = &self.shared.tools;
        let Ok(yt_dlp) = tools.find(Tool::YtDlp, Some(&self.shared.cfg.yt_dlp)) else {
            return;
        };
        let yt_dlp = yt_dlp.path;
        let js = tools
            .js_runtime(self.shared.cfg.node.as_deref())
            .ok()
            .map(|l| l.js_runtime_arg());
        let current = match st.queue.current().map(|i| &i.source) {
            Some(Source::Stream { url }) => Some(url.clone()),
            _ => None,
        };
        // A few at a time is plenty; most queues have one or two streams.
        let turns = Arc::new(Semaphore::new(DETAILS_AT_ONCE));
        for url in urls.into_iter().take(20) {
            let e = self.clone();
            if current.as_ref() == Some(&url) {
                // Its address is being looked up, which says all this too.
                tokio::spawn(async move {
                    if let Ok(found) = e.shared.addresses.get(&url).await {
                        e.apply_stream_info(&url, found.info.clone()).await;
                    }
                });
                continue;
            }
            let turns = turns.clone();
            let (yt_dlp, js) = (yt_dlp.clone(), js.clone());
            tokio::spawn(async move {
                let _turn = turns.acquire().await;
                match stream::fetch(&yt_dlp, js.as_deref(), &url).await {
                    Ok(info) => e.apply_stream_info(&url, info).await,
                    Err(err) => {
                        tracing::warn!(url = %url, "couldn't read stream details: {err:#}");
                        e.shared.tools.yt_dlp_failed(&yt_dlp, &format!("{err:#}"));
                    }
                }
            });
        }
    }

    async fn apply_stream_info(&self, url: &str, info: stream::StreamInfo) {
        let mut st = self.state.lock().await;
        let current = st.queue.current().map(|i| i.uid);
        let mut current_changed = false;
        for item in st.queue.items_mut() {
            if !matches!(&item.source, Source::Stream { url: u } if u == url) {
                continue;
            }
            // yt-dlp's song title beats mpv's video title.
            if info.title.is_some() {
                item.title = info.title.clone();
            }
            item.artist = item.artist.take().or(info.artist.clone());
            item.cover_url = item.cover_url.take().or(info.thumbnail.clone());
            item.duration = item.duration.or(info.duration);
            current_changed |= Some(item.uid) == current;
        }
        if current_changed && st.duration.is_none() {
            st.duration = info.duration;
        }
        self.queue_changed(&mut st);
        self.publish_player(&st);
    }

    /// Follows the song that's playing for the play log: a new song starts a
    /// new listen (the one before was moved on from), and a song that has
    /// played long enough is logged once.
    fn track_listen(&self, st: &mut State) {
        let Some(item) = st.queue.current() else {
            return;
        };
        let uid = item.uid;
        if st.previews.contains(&uid) {
            // A preview: whatever played before was moved on from.
            if st.listen.is_some() {
                self.end_listen(st, false);
            }
            return;
        }
        if st.listen.as_ref().map(|l| l.uid) != Some(uid) {
            self.end_listen(st, false);
            let song = self.song_for_log(st.queue.current().expect("checked above"));
            let mut l = Listen::new(uid, song, unix_now());
            // Every start goes in History, whether or not it ever counts.
            l.history_named = l.song.title.is_some();
            match plays::start(&self.shared.db.conn(), &l) {
                Ok(id) => l.history_id = Some(id),
                Err(e) => tracing::error!("couldn't write the history: {e}"),
            }
            st.listen = Some(l);
        }
        // Names a stream learned since it started (yt-dlp reads them late).
        let (title, artist) = st
            .queue
            .current()
            .map(|i| (i.title.clone(), i.artist.clone()))
            .unwrap_or_default();
        let (position, duration) = (st.position, st.duration);
        let Some(l) = st.listen.as_mut() else {
            return;
        };
        if l.song.title.is_none() {
            l.song.title = title;
        }
        if l.song.artist.is_none() {
            l.song.artist = artist;
        }
        let counted = l.tick(position, duration);
        // A stream that learned its names after it started.
        if !l.history_named && l.song.title.is_some() {
            l.history_named = true;
            if let Some(id) = l.history_id {
                if let Err(e) = plays::name_start(&self.shared.db.conn(), id, l) {
                    tracing::error!("couldn't update the history: {e}");
                }
            }
        }
        // Told once, as soon as the names are known (a stream learns them
        // late). A file without an artist has none to wait for, and a stream
        // that still has none after a while isn't going to get one.
        let named =
            l.song.artist.is_some() || l.song.source == "local" || l.listened >= ARTIST_WAIT;
        let announce = !l.announced && l.song.title.is_some() && named;
        l.announced |= announce;
        let l = l.clone();
        if announce {
            self.shared
                .listens
                .publish(ListenEvent::NowPlaying(listen_song(&l)));
            // One picked up part way (after a restart) isn't at its start.
            if position >= 2.0 && !st.told_paused {
                self.shared
                    .listens
                    .publish(ListenEvent::Resumed { position });
            }
            // A song that starts out paused isn't shown as playing.
            if st.told_paused {
                self.shared.listens.publish(ListenEvent::Paused);
            }
        }
        if counted {
            let id = self.write_log(&l, plays::Kind::Play);
            if let Some(current) = st.listen.as_mut() {
                current.play_id = id;
            }
        }
    }

    /// The song stops being the one playing. `by_itself` when it ended (or
    /// failed); otherwise the user moved on, which is a skip unless it had
    /// already counted or was only browsed past (see [`plays::MIN_SKIP`]).
    fn end_listen(&self, st: &mut State, by_itself: bool) {
        let Some(l) = st.listen.take() else {
            return;
        };
        self.shared.listens.publish(ListenEvent::Stopped);
        self.save_heard(&l);
        if !by_itself && !l.counted && plays::is_skip(l.listened) {
            self.write_log(&l, plays::Kind::Skip);
        }
    }

    /// Notes how long a counted play was heard, for the stats.
    fn save_heard(&self, l: &Listen) {
        if let Some(id) = l.play_id {
            if let Err(e) = plays::finish(&self.shared.db.conn(), id, l.listened) {
                tracing::error!("couldn't update the play log: {e}");
            }
        }
    }

    fn write_log(&self, l: &Listen, kind: plays::Kind) -> Option<i64> {
        match crate::forget::deleted_while_playing(&self.shared.db.conn(), l, kind) {
            Ok(false) => {}
            Ok(true) => return None,
            Err(e) => tracing::error!("couldn't read the history: {e}"),
        }
        // Kept out of the match, so the database is free again while telling others.
        let written = plays::log(&self.shared.db.conn(), l, kind);
        match written {
            Ok(id) if kind == plays::Kind::Play => {
                self.tell_played(l);
                Some(id)
            }
            Ok(id) => Some(id),
            Err(e) => {
                tracing::error!("couldn't write the play log: {e}");
                None
            }
        }
    }

    /// Tells scrobblers and open windows about a play that was just logged.
    fn tell_played(&self, l: &Listen) {
        self.shared
            .listens
            .publish(ListenEvent::Played(listen_song(l)));
        let _ = self.shared.changes.send(Change::Played(PlayedView {
            track_id: l.song.track_id,
            url: l.song.url.clone(),
        }));
    }

    /// Counts a library song played on another device. False when it was
    /// counted before or is too short to; an error when there's no such song.
    pub fn played_elsewhere(&self, track_id: i64, started: i64) -> Result<bool, PlayError> {
        let logged = {
            let conn = self.shared.db.conn();
            merge::resolve(&conn, track_id).and_then(|t| {
                t.map(|t| plays::log_elsewhere(&conn, &t, started))
                    .transpose()
            })
        };
        match logged {
            Ok(Some(l)) => {
                if let Some(l) = &l {
                    self.tell_played(l);
                }
                Ok(l.is_some())
            }
            Ok(None) => Err(PlayError::NotFound(format!("no song {track_id}"))),
            Err(e) => Err(e.into()),
        }
    }

    /// The song as the play log keeps it: its library entry when it has one
    /// (a stream is matched by its link), where it played from, and its names.
    fn song_for_log(&self, item: &Item) -> plays::Song {
        let conn = self.shared.db.conn();
        let mut song = plays::Song {
            title: item.title.clone(),
            artist: item.artist.clone(),
            duration: item.duration,
            cover_url: item.cover_url.clone(),
            ..Default::default()
        };
        match &item.source {
            Source::Track { track_id } => {
                song.track_id = Some(*track_id);
                song.source = "local".into();
                if let Ok(Some(t)) = merge::resolve(&conn, *track_id) {
                    // A copy merged into another song since it was queued.
                    song.track_id = Some(t.id);
                    song.url = t.source_url;
                    song.album = t.album;
                    song.title = Some(t.title);
                    song.artist = t.artist;
                    song.duration = song.duration.or(t.duration);
                }
            }
            Source::Stream { url } => {
                song.url = Some(url.clone());
                let clean = source_url::clean(url).ok();
                song.source = clean
                    .as_ref()
                    .map(|c| c.site.source().to_string())
                    .unwrap_or_else(|| "stream".into());
                let found = clean.as_ref().and_then(|c| {
                    tracks::find_song(&conn, c.site.source(), c.source_id.as_deref(), Some(&c.url))
                        .ok()
                        .flatten()
                });
                if let Some(t) = found {
                    song.track_id = Some(t.id);
                    song.album = t.album;
                }
            }
        }
        song
    }

    pub(crate) fn say_skipped(&self, skipped: SkippedView) {
        let _ = self.shared.changes.send(Change::Skipped(skipped));
    }

    pub(crate) fn queue_changed(&self, st: &mut State) {
        // The song that was playing is gone or another one took its place.
        if st.listen.is_some()
            && st.listen.as_ref().map(|l| l.uid) != st.queue.current().map(|i| i.uid)
        {
            self.end_listen(st, false);
        }
        st.queue_version += 1;
        if let Err(e) = store::save_queue(&mut self.shared.db.conn(), &st.queue) {
            tracing::error!("couldn't save the queue: {e}");
        }
        let _ = self.shared.changes.send(Change::Queue(QueueView {
            version: st.queue_version,
            index: st.queue.current_index(),
            items: st.queue.items().to_vec(),
        }));
    }

    pub(crate) fn save_position(&self, st: &mut State) {
        st.last_saved = Instant::now();
        if let Err(e) = store::save_position(&self.shared.db.conn(), st.position) {
            tracing::error!("couldn't save the position: {e}");
        }
    }

    pub(crate) fn publish_player(&self, st: &State) {
        let _ = self
            .shared
            .changes
            .send(Change::Player(Box::new(self.view(st))));
    }

    fn view(&self, st: &State) -> PlayerView {
        let mut v = player_view(st, self.shared.related.get().is_some());
        v.other_copy = st
            .queue
            .current()
            .filter(|i| self.plays_a_stream(i))
            .and_then(|i| self.target(i).ok())
            .and_then(|page| self.shared.addresses.copy_of(&page))
            .map(|copy| other_copy::place(&copy));
        v
    }

    fn publish_position(&self, st: &mut State) {
        st.last_position_sent = Instant::now();
        let _ = self.shared.changes.send(Change::Position(PositionView {
            position: st.position,
            duration: st.duration,
        }));
    }
}

impl State {
    /// A battle preview: heard, not listened to.
    pub(crate) fn is_preview(&self, uid: Uid) -> bool {
        self.previews.contains(&uid)
    }
}

fn listen_song(l: &Listen) -> murmur_core::listens::ListenSong {
    murmur_core::listens::ListenSong {
        track_id: l.song.track_id,
        source: l.song.source.clone(),
        url: l.song.url.clone(),
        title: l.song.title.clone(),
        artist: l.song.artist.clone(),
        album: l.song.album.clone(),
        duration: l.song.duration,
        cover_url: l.song.cover_url.clone(),
        started: l.started,
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `related`: a module that finds similar songs is on.
fn player_view(st: &State, related: bool) -> PlayerView {
    PlayerView {
        current: st.queue.current().cloned(),
        index: st.queue.current_index(),
        position: st.position,
        duration: st.duration,
        playing: st.playing,
        loading: st.loading || st.buffering,
        starting: st.loading,
        sounding: st.playing && !st.loading && !st.core_idle,
        volume: st.volume,
        muted: st.muted,
        shuffle: st.queue.shuffle(),
        similar: st.similar,
        can_similar: related && st.can_mix(),
        repeat: st.queue.repeat,
        has_next: st.queue.next_index().is_some(),
        queue_length: st.queue.len(),
        queue_version: st.queue_version,
        error: st.error.clone(),
        stop_after: st.stop_after,
        highlights_only: st.only_highlights,
        speed: st.sound.speed,
        fade: st.fade.length(),
        sleep_ends_at: st.sleep.map(|s| s.1),
        from: st.from.clone(),
        other_copy: None,
    }
}

/// The screens that show a playlist of one kind or another.
const PLAYLIST_SCREENS: [&str; 4] = ["playlist", "folder", "autoplaylist", "webplaylist"];

impl State {
    /// Whether the queue was played from a playlist, as the UI described it.
    pub(crate) fn plays_playlist(&self) -> bool {
        self.from
            .as_ref()
            .and_then(|f| f.get("screen"))
            .and_then(Value::as_str)
            .is_some_and(|s| PLAYLIST_SCREENS.contains(&s))
    }
}

/// Songs the user queues are their own, not ones Murmur added.
fn as_the_owners(mut items: Vec<Item>) -> Vec<Item> {
    items.iter_mut().for_each(|i| {
        i.autoplay = false;
        i.suggested = false;
    });
    items
}

/// Where a queue was played from must be a small JSON object.
fn check_from(from: Option<Value>) -> Result<Option<Value>, PlayError> {
    match from {
        None | Some(Value::Null) => Ok(None),
        Some(v @ Value::Object(_)) if v.to_string().len() <= MAX_FROM => Ok(Some(v)),
        Some(Value::Object(_)) => Err(PlayError::Invalid(format!(
            "where the queue was played from is at most {MAX_FROM} bytes"
        ))),
        Some(_) => Err(PlayError::Invalid(
            "where the queue was played from is a JSON object".into(),
        )),
    }
}

async fn list_devices(mpv: &Mpv) -> Result<Vec<Device>, PlayError> {
    let v = mpv
        .command(json!(["get_property", "audio-device-list"]))
        .await
        .map_err(PlayError::Mpv)?;
    Ok(parse_devices(&v))
}

/// mpv's `audio-device-list`, without its own "auto" entry (the UI offers
/// "System default" for it) and without doubles.
pub fn parse_devices(v: &Value) -> Vec<Device> {
    let mut out: Vec<Device> = Vec::new();
    for d in v.as_array().into_iter().flatten() {
        let Some(name) = d.get("name").and_then(Value::as_str) else {
            continue;
        };
        if name == "auto" || name.is_empty() || out.iter().any(|o| o.name == name) {
            continue;
        }
        let description = d
            .get("description")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(name);
        out.push(Device {
            name: name.to_string(),
            description: description.trim().to_string(),
        });
    }
    out
}

/// How many more tries a stream gets when it fails to start.
const STREAM_RETRIES: u8 = 2;
/// The pause before a stream's last try.
const RETRY_WAIT: Duration = Duration::from_millis(1500);
/// Seconds between tries at the next song's address, then a minute each.
const NEXT_WAITS: [u64; 4] = [5, 10, 20, 40];
/// How many yt-dlps read titles for a queue at the same time.
const DETAILS_AT_ONCE: usize = 2;

/// Songs that may fail to start one after another before playback stops.
const MAX_FAILED_IN_ROW: u8 = 3;

/// The user started something by hand: forget earlier failures.
/// Whether playback ends with the current song.
fn halts(st: &State) -> bool {
    let current = st.queue.current().map(|i| i.uid);
    st.stop_after || (st.solo.is_some() && st.solo == current)
}

fn fresh_start(st: &mut State, picked: Option<Uid>) {
    st.picked = picked;
    st.retried = None;
    st.failed_in_row = 0;
}

/// A library song played from its link, with what the library knows of it.
fn stream_item(t: &tracks::Track, url: String) -> Item {
    let mut item = Item::new(Source::Stream { url });
    item.title = Some(t.title.clone());
    item.artist = t.artist.clone();
    item.duration = t.duration;
    item.cover_url = t.cover_url.clone();
    item
}

pub(crate) fn track_item(t: &tracks::Track) -> Item {
    let mut item = Item::new(Source::Track { track_id: t.id });
    item.title = Some(t.title.clone());
    item.artist = t.artist.clone();
    item
}

/// Backend messages start in lower case; stored errors are shown as sentences.
fn sentence(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// The path of the ffmpeg to analyze with, if one is available.
pub fn ffmpeg_path(cfg: &PlaybackConfig, tools: &Tools) -> Option<PathBuf> {
    tools
        .find(Tool::Ffmpeg, cfg.ffmpeg.as_deref())
        .ok()
        .map(|l| l.path)
}

pub fn analyzer(cfg: &PlaybackConfig, tools: &Tools) -> Option<waveform::Analyzer> {
    ffmpeg_path(cfg, tools).map(waveform::ffmpeg_analyzer)
}

/// Measures streams with the ffmpeg and yt-dlp found at the time.
pub fn stream_analyzer(
    cfg: &PlaybackConfig,
    tools: Arc<Tools>,
    addresses: Arc<Addresses>,
) -> waveform::StreamAnalyzer {
    let cfg = cfg.clone();
    waveform::stream_analyzer(addresses, move || {
        let ffmpeg = ffmpeg_path(&cfg, &tools)?;
        let yt_dlp = tools.find(Tool::YtDlp, Some(&cfg.yt_dlp)).ok()?.path;
        let js = tools
            .js_runtime(cfg.node.as_deref())
            .ok()
            .map(|l| l.js_runtime_arg());
        Some((ffmpeg, yt_dlp, js))
    })
}

/// yt-dlp's error in a form for the player: "ERROR: [youtube] abc: Private
/// video. Sign in if..." says "Private video".
fn plain(why: &str) -> String {
    let Some(said) = why.strip_prefix("ERROR: ") else {
        return why.to_string();
    };
    let said = match said.strip_prefix('[').and_then(|s| s.split_once("] ")) {
        // The site's name, then the song's id.
        Some((_, rest)) => rest.split_once(": ").map_or(rest, |(_, text)| text),
        None => said,
    };
    let first = said.split(". ").next().unwrap_or(said);
    first.trim().trim_end_matches('.').to_string()
}

/// "“Song” is protected by SoundCloud and can't be played in Murmur."
fn protected_message(st: &State) -> String {
    let item = st.queue.current();
    let title = item
        .and_then(|i| i.title.clone())
        .unwrap_or_else(|| "This song".into());
    let site = match item.map(|i| &i.source) {
        Some(Source::Stream { url }) if url.contains("soundcloud.com") => "SoundCloud",
        _ => "the site",
    };
    format!("“{title}” is protected by {site} (DRM) and can't be played in Murmur.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lookups_error_is_said_plainly() {
        let e = "ERROR: [youtube] abc: Private video. Sign in if you've been granted access";
        assert_eq!(plain(e), "Private video");
        assert_eq!(plain("loading failed"), "loading failed");
    }

    #[test]
    fn devices_leave_out_auto_and_doubles() {
        let v = json!([
            {"name": "auto", "description": "Autoselect device"},
            {"name": "wasapi/{a}", "description": "Speakers (Realtek(R) Audio)"},
            {"name": "wasapi/{b}", "description": " "},
            {"name": "wasapi/{a}", "description": "again"},
            {"description": "no name"}
        ]);
        let d = parse_devices(&v);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].description, "Speakers (Realtek(R) Audio)");
        // No description: the name stands in.
        assert_eq!(d[1].description, "wasapi/{b}");
        assert!(parse_devices(&json!(null)).is_empty());
    }

    #[test]
    fn where_from_must_be_a_small_object() {
        assert!(check_from(None).unwrap().is_none());
        assert!(check_from(Some(Value::Null)).unwrap().is_none());
        assert!(check_from(Some(json!({"screen": "songs"})))
            .unwrap()
            .is_some());
        assert!(check_from(Some(json!(["songs"]))).is_err());
        assert!(check_from(Some(json!({"x": "y".repeat(MAX_FROM)}))).is_err());
    }
}
