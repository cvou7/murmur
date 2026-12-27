//! Last.fm module.
//!
//! Optional, and never needed: Murmur's own play log is the base. Once the
//! user connects an account it can
//! - tell Last.fm what's playing now,
//! - scrobble each play when Murmur counts it (the same rule as the play log),
//!   keeping plays in a queue while Last.fm can't be reached, and
//! - fetch the user's listening history, match it to library songs exactly
//!   (never a guess) and, after a preview, bring it into the play log.
//!
//! Depends only on `murmur-core`. Plays reach it through the core's listen
//! bus (playback publishes there); the history goes into the play log through
//! the UI and playback's own routes, as MusicBee's import does.
//! The user's own API key and secret are stored in the settings table and
//! never sent anywhere but Last.fm; the session key and secret are never
//! shown by the API or written to the log.

pub mod api;
mod routes;
pub mod store;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use murmur_core::listens::{ListenBus, ListenEvent, ListenSong};
use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{settings, CoreContext, Database, Module};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use api::{ApiError, Client, Scrobble};

pub const NAME: &str = "lastfm";

const KEY_API: &str = "lastfm.api_key";
const KEY_SECRET: &str = "lastfm.api_secret";
const KEY_SESSION: &str = "lastfm.session";
const KEY_SCROBBLE: &str = "lastfm.scrobble";
const KEY_NOW_PLAYING: &str = "lastfm.now_playing";

/// How long a sign-in token from Last.fm stays good for.
const TOKEN_LIFE: Duration = Duration::from_secs(55 * 60);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Session {
    pub key: String,
    pub user: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct FetchState {
    /// `idle`, `running`, `done` or `failed`.
    pub state: &'static str,
    pub page: u32,
    pub pages: u32,
    /// Plays saved in this run.
    pub fetched: usize,
    pub error: Option<String>,
}

#[derive(Default)]
pub(crate) struct Runtime {
    pub(crate) last_error: Option<String>,
    /// A sign-in token waiting for the user to approve it in the browser.
    pub(crate) token: Option<(String, Instant)>,
    backoff: Option<Duration>,
    pub(crate) fetch: FetchState,
    pub(crate) cancel_fetch: bool,
}

struct Inner {
    db: Arc<Database>,
    client: Client,
    wake: Notify,
    rt: Mutex<Runtime>,
}

#[derive(Clone)]
pub struct Lastfm {
    inner: Arc<Inner>,
}

impl Lastfm {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Lastfm> {
        Self::start_with(ctx.db.clone(), ctx.listens.clone(), api::DEFAULT_BASE)
    }

    /// `base` is Last.fm's API address; tests point it at a stand-in.
    pub fn start_with(db: Arc<Database>, listens: ListenBus, base: &str) -> anyhow::Result<Lastfm> {
        db.migrate(NAME, store::MIGRATIONS)?;
        let l = Lastfm {
            inner: Arc::new(Inner {
                db,
                client: Client::new(base),
                wake: Notify::new(),
                rt: Mutex::new(Runtime {
                    fetch: FetchState {
                        state: "idle",
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            }),
        };
        let mut rx = listens.subscribe();
        let events = l.clone();
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(e) => events.on_event(e),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
        });
        let worker = l.clone();
        tokio::spawn(async move { worker.work().await });
        // Anything left over from last time goes out now.
        l.inner.wake.notify_one();
        Ok(l)
    }

    fn rt(&self) -> std::sync::MutexGuard<'_, Runtime> {
        self.inner.rt.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn db(&self) -> &Arc<Database> {
        &self.inner.db
    }

    pub(crate) fn credentials(&self) -> Option<(String, String)> {
        let conn = self.inner.db.conn();
        let key: String = settings::get(&conn, KEY_API).ok().flatten()?;
        let secret: String = settings::get(&conn, KEY_SECRET).ok().flatten()?;
        Some((key, secret))
    }

    pub(crate) fn session(&self) -> Option<Session> {
        settings::get(&self.inner.db.conn(), KEY_SESSION)
            .ok()
            .flatten()
    }

    pub(crate) fn flag(&self, key: &str) -> bool {
        settings::get::<bool>(&self.inner.db.conn(), key)
            .ok()
            .flatten()
            .unwrap_or(true)
    }

    pub(crate) fn scrobbling(&self) -> bool {
        self.flag(KEY_SCROBBLE)
    }

    pub(crate) fn now_playing_on(&self) -> bool {
        self.flag(KEY_NOW_PLAYING)
    }

    /// Everything needed to make a signed call, when the user is connected.
    fn connection(&self) -> Option<(String, String, Session)> {
        let (k, s) = self.credentials()?;
        Some((k, s, self.session()?))
    }

    /// Songs the user keeps out of other services (privacy exclusions): their
    /// plays stay in Murmur's own log and are never sent.
    fn private(&self, song: &ListenSong) -> bool {
        murmur_core::privacy::is_excluded(&self.inner.db.conn(), song.track_id)
    }

    fn on_event(&self, e: ListenEvent) {
        let Some((key, secret, session)) = self.connection() else {
            return;
        };
        match e {
            ListenEvent::NowPlaying(song) => {
                // Scrobbling off (the player's toggle) pauses everything sent to the service.
                if !self.now_playing_on() || !self.scrobbling() || self.private(&song) {
                    return;
                }
                let Some(s) = scrobble_of(&song) else { return };
                let me = self.clone();
                tokio::spawn(async move {
                    let p = api::now_playing_params(&s, &session.key);
                    // Now playing is a nicety: if it fails, nothing is queued.
                    if let Err(e) = me
                        .inner
                        .client
                        .call("track.updateNowPlaying", &key, Some(&secret), p, true)
                        .await
                    {
                        tracing::debug!("now playing not sent: {e}");
                    }
                });
            }
            ListenEvent::Played(song) => {
                if !self.scrobbling() || self.private(&song) {
                    return;
                }
                let Some(s) = scrobble_of(&song) else { return };
                match store::enqueue(&self.inner.db.conn(), &s) {
                    Ok(_) => self.inner.wake.notify_one(),
                    Err(e) => tracing::error!("couldn't queue a scrobble: {e}"),
                }
            }
            // Pausing and stopping are for presence-style modules, not scrobbling.
            ListenEvent::Paused | ListenEvent::Resumed { .. } | ListenEvent::Stopped => {}
        }
    }

    async fn work(&self) {
        let mut wait = Duration::from_secs(300);
        loop {
            let _ = tokio::time::timeout(wait, self.inner.wake.notified()).await;
            wait = self.flush().await.unwrap_or(Duration::from_secs(300));
        }
    }

    /// Sends what's queued. `Some(delay)` when it should be tried again.
    pub(crate) async fn flush(&self) -> Option<Duration> {
        loop {
            let (key, secret, session) = self.connection()?;
            let batch = store::pending(&self.inner.db.conn(), api::BATCH).ok()?;
            if batch.is_empty() {
                let mut rt = self.rt();
                rt.backoff = None;
                return None;
            }
            let now = unix_now();
            let mut send = Vec::new();
            for (id, s) in batch {
                if now - s.ts > api::MAX_AGE_SECS {
                    let _ = store::set_state(
                        &self.inner.db.conn(),
                        id,
                        "too_old",
                        "Last.fm doesn't take plays older than 14 days",
                    );
                } else {
                    send.push((id, s));
                }
            }
            if send.is_empty() {
                continue;
            }
            let scrobbles: Vec<Scrobble> = send.iter().map(|(_, s)| s.clone()).collect();
            let params = api::scrobble_params(&scrobbles, &session.key);
            let result = self
                .inner
                .client
                .call("track.scrobble", &key, Some(&secret), params, true)
                .await;
            match result {
                Ok(body) => {
                    let verdicts = api::read_scrobbles(&body, send.len());
                    let conn = self.inner.db.conn();
                    for ((id, _), v) in send.iter().zip(verdicts) {
                        let _ = match v {
                            None => store::done(&conn, *id),
                            Some(why) => store::set_state(&conn, *id, "ignored", &why),
                        };
                    }
                    drop(conn);
                    let mut rt = self.rt();
                    rt.last_error = None;
                    rt.backoff = None;
                }
                Err(e) if e.is_session_gone() => {
                    let _ = settings::set(&self.inner.db.conn(), KEY_SESSION, &None::<Session>);
                    self.rt().last_error =
                        Some("Last.fm ended the sign-in. Connect again in Settings.".into());
                    return None;
                }
                Err(e) if e.is_temporary() => {
                    let mut rt = self.rt();
                    rt.last_error =
                        Some(format!("{e}. Plays wait in the queue and are sent later."));
                    let next = rt.backoff.map_or(Duration::from_secs(30), |d| {
                        (d * 2).min(Duration::from_secs(900))
                    });
                    rt.backoff = Some(next);
                    return Some(next);
                }
                Err(e) => {
                    // Last.fm refused these for good; trying again can't help.
                    let conn = self.inner.db.conn();
                    for (id, _) in &send {
                        let _ = store::set_state(&conn, *id, "ignored", &e.to_string());
                    }
                    drop(conn);
                    self.rt().last_error = Some(e.to_string());
                }
            }
        }
    }

    /// Fetches the user's history in the background, saving as it goes.
    pub(crate) fn start_fetch(&self, user: String, key: String, full: bool) -> bool {
        {
            let mut rt = self.rt();
            if rt.fetch.state == "running" {
                return false;
            }
            rt.cancel_fetch = false;
            rt.fetch = FetchState {
                state: "running",
                page: 0,
                pages: 0,
                fetched: 0,
                error: None,
            };
        }
        let me = self.clone();
        tokio::spawn(async move {
            let result = me.fetch(&user, &key, full).await;
            let mut rt = me.rt();
            match result {
                Ok(()) => rt.fetch.state = "done",
                Err(e) => {
                    rt.fetch.state = "failed";
                    rt.fetch.error = Some(e.to_string());
                }
            }
        });
        true
    }

    async fn fetch(&self, user: &str, key: &str, full: bool) -> Result<(), ApiError> {
        let from = if full {
            None
        } else {
            store::newest_uts(&self.inner.db.conn())
                .ok()
                .flatten()
                .map(|t| t + 1)
        };
        // A fixed end, so plays that arrive while fetching don't shift the pages.
        let to = unix_now();
        let mut page = 1u32;
        loop {
            if self.rt().cancel_fetch {
                return Err(ApiError::Network("stopped".into()));
            }
            let mut params = vec![
                ("user".to_string(), user.to_string()),
                ("limit".into(), "200".into()),
                ("page".into(), page.to_string()),
                ("to".into(), to.to_string()),
            ];
            if let Some(f) = from {
                params.push(("from".into(), f.to_string()));
            }
            let mut tries = 0;
            let body = loop {
                match self
                    .inner
                    .client
                    .call("user.getRecentTracks", key, None, params.clone(), false)
                    .await
                {
                    Ok(b) => break b,
                    Err(e) if e.is_temporary() && tries < 3 => {
                        tries += 1;
                        tokio::time::sleep(Duration::from_secs(2 * tries)).await;
                    }
                    Err(e) => return Err(e),
                }
            };
            let (items, pages) = api::read_history(&body);
            let saved = store::save_history(&mut self.inner.db.conn(), &items)
                .map_err(|e| ApiError::Network(e.to_string()))?;
            {
                let mut rt = self.rt();
                rt.fetch.page = page;
                rt.fetch.pages = pages;
                rt.fetch.fetched += saved;
            }
            if page >= pages || items.is_empty() {
                return Ok(());
            }
            page += 1;
            // Last.fm asks clients to stay well under five calls a second.
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }
}

fn scrobble_of(s: &ListenSong) -> Option<Scrobble> {
    let artist = s.artist.as_deref()?.trim();
    let title = s.title.as_deref()?.trim();
    if artist.is_empty() || title.is_empty() {
        return None;
    }
    Some(Scrobble {
        ts: s.started,
        artist: artist.to_string(),
        title: title.to_string(),
        album: s.album.clone().filter(|a| !a.trim().is_empty()),
        duration: s.duration.map(|d| d.round() as i64),
    })
}

pub(crate) fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Module for Lastfm {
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
                details: serde_json::json!({
                    "connected": self.session().is_some(),
                    "queued": store::counts(&self.inner.db.conn()).map(|c| c.pending).ok(),
                }),
            }
        })
    }
}

pub(crate) const TOKEN_LIFETIME: Duration = TOKEN_LIFE;
pub(crate) use {
    KEY_API as API_KEY, KEY_NOW_PLAYING as NOW_PLAYING_KEY, KEY_SCROBBLE as SCROBBLE_KEY,
    KEY_SECRET as SECRET_KEY, KEY_SESSION as SESSION_KEY,
};

impl Lastfm {
    pub(crate) fn runtime(&self) -> std::sync::MutexGuard<'_, Runtime> {
        self.rt()
    }

    pub(crate) fn client(&self) -> &Client {
        &self.inner.client
    }

    pub(crate) fn wake(&self) {
        self.inner.wake.notify_one();
    }
}
