//! ListenBrainz module: the free, open service Murmur offers
//! next to Last.fm (which now needs a Pro subscription for API keys).
//!
//! Optional, and never needed: Murmur's own play log is the base. Once the
//! user pastes their user token (listenbrainz.org/settings) it can
//! - tell ListenBrainz what's playing now,
//! - send each play when Murmur counts it (the same rule as the play log),
//!   keeping plays in a queue while ListenBrainz can't be reached, and
//! - fetch the user's listening history, match it to library songs exactly
//!   (never a guess) and, after a preview, bring it into the play log, and
//! - give an artist's page the user's plays and the listener count.
//!
//! A Last.fm history gets into ListenBrainz through ListenBrainz's own
//! importer on its website; from there it comes into Murmur.
//!
//! Depends only on `murmur-core`. Plays reach it through the core's listen bus;
//! the history goes into the play log through the UI and playback's own routes.
//! The token is stored in the settings table, only ever sent to ListenBrainz in a
//! header, and never shown by the API or written to the log.

pub mod api;
mod numbers;
mod routes;
pub mod store;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use murmur_core::listens::{ListenBus, ListenEvent, ListenSong};
use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{settings, CoreContext, Database, Module};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Notify;

use api::{ApiError, Client, Scrobble};

pub const NAME: &str = "listenbrainz";

const KEY_ACCOUNT: &str = "listenbrainz.account";
const KEY_SCROBBLE: &str = "listenbrainz.scrobble";
const KEY_NOW_PLAYING: &str = "listenbrainz.now_playing";

/// Plays older than this are still taken by ListenBrainz, but a queue that has
/// waited this long is more likely stale than wanted.
const MAX_AGE_SECS: i64 = 60 * 24 * 3600;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Account {
    pub token: String,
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
    pub(crate) backoff: Option<Duration>,
    pub(crate) fetch: FetchState,
    pub(crate) cancel_fetch: bool,
}

struct Inner {
    db: Arc<Database>,
    client: Client,
    wake: Notify,
    rt: Mutex<Runtime>,
    my_plays: tokio::sync::Mutex<numbers::MyPlays>,
    listeners: tokio::sync::Mutex<numbers::Listeners>,
}

#[derive(Clone)]
pub struct Listenbrainz {
    inner: Arc<Inner>,
}

impl Listenbrainz {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Listenbrainz> {
        Self::start_with(ctx.db.clone(), ctx.listens.clone(), api::DEFAULT_BASE)
    }

    /// `base` is ListenBrainz's API address; tests point it at a stand-in.
    pub fn start_with(
        db: Arc<Database>,
        listens: ListenBus,
        base: &str,
    ) -> anyhow::Result<Listenbrainz> {
        db.migrate(NAME, store::MIGRATIONS)?;
        let l = Listenbrainz {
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
                my_plays: Default::default(),
                listeners: Default::default(),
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

    pub(crate) fn rt(&self) -> std::sync::MutexGuard<'_, Runtime> {
        self.inner.rt.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn db(&self) -> &Arc<Database> {
        &self.inner.db
    }

    pub(crate) fn client(&self) -> &Client {
        &self.inner.client
    }

    pub(crate) fn wake(&self) {
        self.inner.wake.notify_one();
    }

    pub(crate) fn account(&self) -> Option<Account> {
        settings::get(&self.inner.db.conn(), KEY_ACCOUNT)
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

    /// Songs the user keeps out of other services (privacy exclusions): their
    /// plays stay in Murmur's own log and are never sent.
    fn private(&self, song: &ListenSong) -> bool {
        murmur_core::privacy::is_excluded(&self.inner.db.conn(), song.track_id)
    }

    fn on_event(&self, e: ListenEvent) {
        let Some(account) = self.account() else {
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
                    // Now playing is a nicety: if it fails, nothing is queued.
                    if let Err(e) = me
                        .inner
                        .client
                        .submit(&account.token, "playing_now", vec![api::listen(&s, false)])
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
                    Err(e) => tracing::error!("couldn't queue a listen: {e}"),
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
            let account = self.account()?;
            let batch = store::pending(&self.inner.db.conn(), api::BATCH).ok()?;
            if batch.is_empty() {
                self.rt().backoff = None;
                return None;
            }
            let now = unix_now();
            let mut send = Vec::new();
            for (id, s) in batch {
                if now - s.ts > MAX_AGE_SECS {
                    let _ = store::set_state(
                        &self.inner.db.conn(),
                        id,
                        "too_old",
                        "waited more than 60 days",
                    );
                } else {
                    send.push((id, s));
                }
            }
            if send.is_empty() {
                continue;
            }
            let payload: Vec<_> = send.iter().map(|(_, s)| api::listen(s, true)).collect();
            let kind = if send.len() == 1 { "single" } else { "import" };
            match self
                .inner
                .client
                .submit(&account.token, kind, payload)
                .await
            {
                Ok(()) => {
                    let conn = self.inner.db.conn();
                    for (id, _) in &send {
                        let _ = store::done(&conn, *id);
                    }
                    drop(conn);
                    let mut rt = self.rt();
                    rt.last_error = None;
                    rt.backoff = None;
                }
                Err(e) if e.is_token_bad() => {
                    let _ = settings::set(&self.inner.db.conn(), KEY_ACCOUNT, &None::<Account>);
                    self.rt().last_error =
                        Some("ListenBrainz doesn't accept the token any more. Paste it again in Settings.".into());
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
                    // One bad listen sinks the whole batch: send them one by one
                    // so the good ones still go, and keep the bad with the reason.
                    if send.len() > 1 {
                        for (id, s) in &send {
                            match self
                                .inner
                                .client
                                .submit(&account.token, "single", vec![api::listen(s, true)])
                                .await
                            {
                                Ok(()) => {
                                    let _ = store::done(&self.inner.db.conn(), *id);
                                }
                                Err(e) if e.is_temporary() => return Some(Duration::from_secs(30)),
                                Err(e) => {
                                    let _ = store::set_state(
                                        &self.inner.db.conn(),
                                        *id,
                                        "ignored",
                                        &e.to_string(),
                                    );
                                }
                            }
                        }
                    } else if let Some((id, _)) = send.first() {
                        let _ =
                            store::set_state(&self.inner.db.conn(), *id, "ignored", &e.to_string());
                    }
                    self.rt().last_error = Some(e.to_string());
                }
            }
        }
    }

    /// Fetches the user's history in the background, saving as it goes.
    pub(crate) fn start_fetch(&self, user: String, full: bool) -> bool {
        {
            let mut rt = self.rt();
            if rt.fetch.state == "running" {
                return false;
            }
            rt.cancel_fetch = false;
            rt.fetch = FetchState {
                state: "running",
                ..Default::default()
            };
        }
        let me = self.clone();
        tokio::spawn(async move {
            let result = me.fetch(&user, full).await;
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

    async fn fetch(&self, user: &str, full: bool) -> Result<(), ApiError> {
        let min_ts = if full {
            None
        } else {
            store::newest_uts(&self.inner.db.conn()).ok().flatten()
        };
        // Newest first: each page ends where the next begins.
        let mut max_ts = Some(unix_now() + 60);
        let mut page = 0u32;
        loop {
            if self.rt().cancel_fetch {
                return Err(ApiError::Network("stopped".into()));
            }
            let mut tries = 0;
            let body = loop {
                match self.inner.client.listens(user, min_ts, max_ts).await {
                    Ok(b) => break b,
                    Err(e) if e.is_temporary() && tries < 5 => {
                        tries += 1;
                        tokio::time::sleep(Duration::from_secs(2 * tries)).await;
                    }
                    Err(e) => return Err(e),
                }
            };
            let (items, oldest) = api::read_listens(&body);
            let count = body
                .pointer("/payload/count")
                .and_then(|c| c.as_u64())
                .unwrap_or(items.len() as u64);
            let saved = store::save_history(&mut self.inner.db.conn(), &items)
                .map_err(|e| ApiError::Network(e.to_string()))?;
            page += 1;
            {
                let mut rt = self.rt();
                rt.fetch.page = page;
                rt.fetch.fetched += saved;
            }
            match oldest {
                Some(o) if count > 0 && Some(o) != max_ts => max_ts = Some(o),
                _ => return Ok(()),
            }
            if (count as u32) < api::PAGE {
                return Ok(());
            }
            // Be gentle: ListenBrainz rate limits by the second.
            tokio::time::sleep(Duration::from_millis(500)).await;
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

pub(crate) use {
    KEY_ACCOUNT as ACCOUNT_KEY, KEY_NOW_PLAYING as NOW_PLAYING_KEY, KEY_SCROBBLE as SCROBBLE_KEY,
};

impl Module for Listenbrainz {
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
                details: json!({
                    "connected": self.account().is_some(),
                    "queued": store::counts(&self.inner.db.conn()).map(|c| c.pending).ok(),
                }),
            }
        })
    }
}
