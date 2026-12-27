//! Discord module: the song playing shows on the user's Discord
//! profile as "Listening to …", while Discord is running on this PC.
//!
//! Off until the user turns it on in Settings, and it needs an application
//! ID from the user's own Discord developer page (that name is what Discord
//! shows after "Listening to"). It talks only to the Discord app on this
//! PC; nothing goes to any server from here. Songs under "Don't show on
//! Discord" (a list of its own, apart from "Don't scrobble") are never shown. Depends only on `murmur-core`: playback tells it what's
//! playing through the core's listen bus.

mod art;
mod ipc;
mod routes;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use murmur_core::listens::{ListenBus, ListenEvent, ListenSong};
use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::source_url::{self, Site};
use murmur_core::{settings, CoreContext, Database, Module};
use serde::Serialize;
use serde_json::{json, Value};

pub const NAME: &str = "discord";

pub(crate) const KEY_ON: &str = "discord.on";
pub(crate) const KEY_CLIENT: &str = "discord.client_id";

/// Murmur's own Discord application ID, so showing what's playing needs no
/// setup. It isn't a secret.
pub(crate) const BUILT_IN_APP_ID: &str = "1581138536889983038";

/// The ID to connect with: the one typed in Settings, else the built-in one.
fn id_to_use(own: &str, built_in: &str) -> String {
    let own = own.trim();
    if own.is_empty() { built_in } else { own }.to_string()
}

/// How often the status is sent, and how often Discord is looked for.
///
/// Discord takes about five status changes in twenty seconds and silently
/// drops the rest while still answering that all is well, so a few quick
/// skips would leave an old song on the profile. Changes are gathered for a
/// moment, kept under that limit, and the newest one is what goes out.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    /// How long a change waits for the ones right behind it (a new song is
    /// a stop, a start and then its picture).
    pub settle: Duration,
    /// At most `burst` statuses go out in any `window`.
    pub burst: usize,
    pub window: Duration,
    /// The status is sent again this often, so one that was lost comes back
    /// and a Discord that restarted is noticed.
    pub refresh: Duration,
    /// How often a missing Discord is looked for again.
    pub retry: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Pace {
            settle: Duration::from_secs(1),
            burst: 4,
            window: Duration::from_secs(21),
            refresh: Duration::from_secs(45),
            retry: Duration::from_secs(15),
        }
    }
}

/// What the Settings screen shows.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Status {
    /// Talking to Discord now.
    pub connected: bool,
    /// Why not, in plain words.
    pub error: Option<String>,
    /// The title being shown on the profile right now.
    pub showing: Option<String>,
    /// Why the song playing isn't shown: a "Don't show on Discord" list has it.
    pub hidden: Option<murmur_core::privacy::Reason>,
}

enum Msg {
    /// A song started; the number tells it from every other.
    Song(u64, ListenSong),
    Paused,
    Resumed(f64),
    Stopped,
    /// A picture link found for the song with this number.
    Art(u64, Option<String>),
    /// The settings changed.
    Config,
}

struct Inner {
    db: Arc<Database>,
    tx: Mutex<mpsc::Sender<Msg>>,
    status: Mutex<Status>,
    songs: AtomicU64,
}

#[derive(Clone)]
pub struct Discord {
    inner: Arc<Inner>,
}

impl Discord {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Discord> {
        Self::start_with(ctx.db.clone(), ctx.listens.clone(), None)
    }

    /// `ipc_dir` is where to look for Discord's socket instead of the usual
    /// places (tests stand in for Discord there; Windows ignores it).
    pub fn start_with(
        db: Arc<Database>,
        listens: ListenBus,
        ipc_dir: Option<PathBuf>,
    ) -> anyhow::Result<Discord> {
        Self::start_paced(db, listens, ipc_dir, Pace::default())
    }

    /// [`Discord::start_with`] at another pace (tests don't wait so long).
    pub fn start_paced(
        db: Arc<Database>,
        listens: ListenBus,
        ipc_dir: Option<PathBuf>,
        pace: Pace,
    ) -> anyhow::Result<Discord> {
        let (tx, rx) = mpsc::channel();
        let d = Discord {
            inner: Arc::new(Inner {
                db,
                tx: Mutex::new(tx),
                status: Mutex::new(Status::default()),
                songs: AtomicU64::new(0),
            }),
        };
        let mut events = listens.subscribe();
        let forward = d.clone();
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(e) => forward.on_event(e),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
        });
        // Blocking reads and writes on a pipe get a thread of their own.
        let worker = d.clone();
        std::thread::Builder::new()
            .name("discord-presence".into())
            .spawn(move || worker.work(rx, ipc_dir, pace))?;
        Ok(d)
    }

    fn send(&self, m: Msg) {
        let _ = self
            .inner
            .tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send(m);
    }

    fn on_event(&self, e: ListenEvent) {
        match e {
            ListenEvent::NowPlaying(s) => {
                let number = self.inner.songs.fetch_add(1, Ordering::Relaxed);
                self.send(Msg::Song(number, s.clone()));
                // The picture is looked for apart, so the card never waits on it.
                let me = self.clone();
                tokio::spawn(async move {
                    let url = art::find(me.db(), &s).await;
                    me.send(Msg::Art(number, url));
                });
            }
            ListenEvent::Paused => self.send(Msg::Paused),
            ListenEvent::Resumed { position } => self.send(Msg::Resumed(position)),
            ListenEvent::Stopped => self.send(Msg::Stopped),
            ListenEvent::Played(_) => {}
        }
    }

    pub(crate) fn db(&self) -> &Arc<Database> {
        &self.inner.db
    }

    pub(crate) fn changed(&self) {
        self.send(Msg::Config);
    }

    pub fn status(&self) -> Status {
        self.inner
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn set_status(&self, s: Status) {
        *self.inner.status.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }

    pub(crate) fn enabled(&self) -> bool {
        settings::get::<bool>(&self.inner.db.conn(), KEY_ON)
            .ok()
            .flatten()
            .unwrap_or(false)
    }

    pub(crate) fn client_id(&self) -> String {
        settings::get::<String>(&self.inner.db.conn(), KEY_CLIENT)
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    /// What keeps the song off Discord, if anything.
    fn private(&self, song: &ListenSong) -> Option<murmur_core::privacy::Reason> {
        murmur_core::privacy::why_excluded(
            &self.inner.db.conn(),
            murmur_core::privacy::Scope::Discord,
            song.track_id,
        )
    }

    fn work(&self, rx: mpsc::Receiver<Msg>, dir: Option<PathBuf>, pace: Pace) {
        let mut w = Worker {
            conn: None,
            sent: None,
            song: None,
            hidden: None,
            dir,
            client: String::new(),
            pace,
            changed: None,
            sends: VecDeque::new(),
        };
        let mut wait = pace.retry;
        loop {
            match rx.recv_timeout(wait) {
                Ok(Msg::Song(number, s)) => {
                    let start = s.started;
                    w.hidden = self.private(&s);
                    w.song = w.hidden.is_none().then_some(Playing {
                        number,
                        song: s,
                        start,
                        paused: false,
                        art: None,
                    });
                }
                Ok(Msg::Paused) => {
                    if let Some(p) = w.song.as_mut() {
                        p.paused = true;
                    }
                }
                Ok(Msg::Resumed(pos)) => {
                    if let Some(p) = w.song.as_mut() {
                        p.paused = false;
                        p.start = now() - pos as i64;
                    }
                }
                Ok(Msg::Art(number, url)) => {
                    if let Some(p) = w.song.as_mut().filter(|p| p.number == number) {
                        p.art = url;
                    }
                }
                Ok(Msg::Stopped) => {
                    w.song = None;
                    w.hidden = None;
                }
                Ok(Msg::Config) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let on = self.enabled();
            let client = id_to_use(&self.client_id(), BUILT_IN_APP_ID);
            // A new ID is a new application: start the connection over.
            if client != w.client {
                w.client = client.clone();
                w.conn = None;
                w.sent = None;
            }
            let (mut status, next) = w.apply(on);
            wait = next;
            status.hidden = w.hidden.clone();
            self.set_status(status);
        }
    }
}

struct Playing {
    number: u64,
    song: ListenSong,
    /// Unix seconds the song would have started at, had it never paused.
    start: i64,
    paused: bool,
    /// A web link to the cover, once found.
    art: Option<String>,
}

struct Worker {
    conn: Option<ipc::Connection>,
    /// What Discord was last told, so only changes are sent.
    sent: Option<Value>,
    song: Option<Playing>,
    /// Why the song playing is kept off Discord, when it is.
    hidden: Option<murmur_core::privacy::Reason>,
    dir: Option<PathBuf>,
    client: String,
    pace: Pace,
    /// Since when Discord has been behind what's playing.
    changed: Option<Instant>,
    /// When the last few statuses went out.
    sends: VecDeque<Instant>,
}

impl Worker {
    /// Brings Discord in line with what's playing and the settings, or says
    /// how long until it can.
    fn apply(&mut self, on: bool) -> (Status, Duration) {
        let mut status = Status::default();
        if !on || self.client.is_empty() {
            if let Some(mut c) = self.conn.take() {
                // Leave no status behind. (Closing the connection clears it
                // too, should this one be over the limit.)
                let _ = c.set_activity(None);
            }
            self.sent = None;
            self.changed = None;
            status.error = (on && self.client.is_empty())
                .then(|| "Add your Discord application ID to show what's playing.".to_string());
            return (status, self.pace.retry);
        }
        if self.conn.is_none() {
            match ipc::Connection::open(&self.client, self.dir.as_ref()) {
                Ok(c) => {
                    self.conn = Some(c);
                    self.sent = None;
                }
                Err(e) => {
                    status.error = Some(e);
                    return (status, self.pace.retry);
                }
            }
        }
        let wanted = self.activity();
        let now = Instant::now();
        while self
            .sends
            .front()
            .is_some_and(|t| now.duration_since(*t) >= self.pace.window)
        {
            self.sends.pop_front();
        }
        let differs = self.sent != wanted;
        let due = if differs {
            *self.changed.get_or_insert(now) + self.pace.settle
        } else {
            self.changed = None;
            self.sends.back().map_or(now, |t| *t + self.pace.refresh)
        };
        // Nothing has been shown yet, so there's nothing to refresh.
        let idle = !differs && wanted.is_none() && self.sends.is_empty();
        let free = match self.sends.front() {
            Some(t) if self.sends.len() >= self.pace.burst => *t + self.pace.window,
            _ => now,
        };
        let mut next = due.max(free).saturating_duration_since(now);
        if next.is_zero() && !idle {
            let result = self.conn.as_mut().map(|c| c.set_activity(wanted.as_ref()));
            match result {
                Some(Ok(())) => {
                    self.sends.push_back(now);
                    self.sent = wanted;
                    self.changed = None;
                    next = self.pace.refresh;
                }
                Some(Err(e)) => {
                    // Discord went away or refused: forget it and look again soon.
                    tracing::warn!("discord status not set: {e}");
                    self.conn = None;
                    self.sent = None;
                    status.error = Some(e);
                    return (status, self.pace.retry.min(self.pace.settle * 2));
                }
                None => {}
            }
        } else if idle {
            next = self.pace.retry;
        }
        status.connected = true;
        status.showing = self
            .sent
            .as_ref()
            .and_then(|a| a["details"].as_str().map(str::to_string));
        (status, next)
    }

    /// The status for the song playing, or none when nothing plays or it's paused.
    fn activity(&self) -> Option<Value> {
        let p = self.song.as_ref().filter(|p| !p.paused)?;
        let title = p.song.title.as_deref()?;
        let mut a = json!({
            "type": 2,
            "details": text(title),
        });
        if let Some(artist) = p.song.artist.as_deref().filter(|s| !s.trim().is_empty()) {
            a["state"] = json!(text(artist));
        }
        if let Some(album) = p.song.album.as_deref().filter(|s| !s.trim().is_empty()) {
            a["assets"] = json!({ "large_text": text(album) });
        }
        if let Some(url) = p.art.as_deref() {
            a["assets"]["large_image"] = json!(url);
        }
        // Others can click through to the song from its title and picture.
        if let Some(url) = p.song.url.as_deref().and_then(listen_link) {
            a["details_url"] = json!(url);
            if p.art.is_some() {
                a["assets"]["large_url"] = json!(url);
            }
        }
        let mut times = json!({ "start": p.start });
        if let Some(d) = p.song.duration.filter(|d| *d > 0.0) {
            times["end"] = json!(p.start + d as i64);
        }
        a["timestamps"] = times;
        Some(a)
    }
}

/// Discord refuses the whole status over a longer link.
const MAX_LINK: usize = 256;

/// The public page of a song with a YouTube or SoundCloud link. Private
/// SoundCloud share links (with their secret token, or shortened so it can't
/// be seen) are never put on a profile.
fn listen_link(url: &str) -> Option<String> {
    let clean = source_url::clean(url).ok()?;
    let public = clean.site != Site::Soundcloud
        || clean
            .url
            .strip_prefix("https://soundcloud.com/")
            .is_some_and(|path| path.split('/').count() == 2);
    (public && clean.url.len() <= MAX_LINK).then_some(clean.url)
}

/// Discord wants two to 128 characters.
fn text(s: &str) -> String {
    let t: String = s.trim().chars().take(128).collect();
    if t.chars().count() < 2 {
        format!("{t}\u{a0}")
    } else {
        t
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Module for Discord {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            ModuleHealth {
                ok: true,
                details: json!({ "on": self.enabled(), "connected": self.status().connected }),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_and_long_text_fit_discord() {
        assert_eq!(text("a").chars().count(), 2);
        assert_eq!(text("  ab  "), "ab");
        assert_eq!(text(&"x".repeat(300)).chars().count(), 128);
    }

    #[test]
    fn only_public_song_pages_are_linked() {
        let link = |u| listen_link(u);
        assert_eq!(
            link("https://music.youtube.com/watch?v=abcdefghijk&si=x").as_deref(),
            Some("https://music.youtube.com/watch?v=abcdefghijk")
        );
        assert!(link("https://youtu.be/abcdefghijk").is_some());
        assert!(link("https://soundcloud.com/otuka/lights").is_some());
        assert_eq!(link("https://soundcloud.com/otuka/lights/s-AbC12"), None);
        assert_eq!(link("https://on.soundcloud.com/AbC12"), None);
        assert_eq!(link("https://example.com/song"), None);
    }
}

#[cfg(test)]
mod id_tests {
    use super::id_to_use;

    #[test]
    fn a_typed_id_wins_over_the_built_in_one() {
        assert_eq!(id_to_use("", "111"), "111");
        assert_eq!(id_to_use(" 222 ", "111"), "222");
        assert_eq!(id_to_use("", ""), "");
    }
}
