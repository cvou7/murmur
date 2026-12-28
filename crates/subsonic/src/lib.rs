//! Phone apps module: a Subsonic and OpenSubsonic server, so the
//! music apps that already exist for phones can browse and play the library.
//!
//! Off until the user turns it on in Settings. It listens on a port of its
//! own; Murmur's other routes stay on 127.0.0.1 and are never served there.
//! Every request needs the username and password, and unless the user says
//! otherwise it must come from a local network.
//!
//! Depends only on `murmur-core`. Playlists, ratings, plays, lyrics and
//! covers belong to other modules: they're read and changed by calling the
//! app's own routes inside the process, so their rules hold and a module
//! that's off simply has nothing to offer. Music files are only ever read.

mod auth;
mod catalog;
mod facts;
mod media;
mod methods;
mod params;
mod playlists;
mod radio;
mod reach;
mod reply;
mod routes;
mod shape;
mod store;

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use murmur_core::http::KEY_HEADER;
use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{settings, tracks, AppKey, CoreContext, Module};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tower::ServiceExt;

use catalog::Catalog;

pub const NAME: &str = "subsonic";

const KEY_ON: &str = "subsonic.on";
const KEY_USER: &str = "subsonic.username";
const KEY_PASSWORD: &str = "subsonic.password";
const KEY_PORT: &str = "subsonic.port";
const KEY_REACH: &str = "subsonic.reach";
const KEY_STREAMING: &str = "subsonic.streaming";
const KEY_QUEUE: &str = "subsonic.queue";

/// What the address shows in a browser.
const HELLO: &str = "Murmur is here. Type this address into a Subsonic music app, with the username and password from Settings, Phone apps.\n";

const DEFAULT_USER: &str = "murmur";
/// Shortest password the user can choose.
const MIN_PASSWORD: usize = 8;

/// A catalog this new is used even when something changed since: an app that
/// asks for hundreds of albums shouldn't have it built hundreds of times.
const FRESH: Duration = Duration::from_secs(3);

/// The `[subsonic]` section of the config: tools, found as elsewhere.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SubsonicConfig {
    pub yt_dlp: Option<String>,
    pub ffmpeg: Option<String>,
    pub node: Option<String>,
}

/// From where phones may connect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// Only the network this computer is on.
    Home,
    Anywhere,
}

#[derive(Debug, Clone)]
pub(crate) struct Settings {
    pub on: bool,
    pub username: String,
    /// Kept as it is: the protocol's sign-in needs the real one. It's only
    /// ever for this server.
    pub password: String,
    pub port: u16,
    pub reach: Reach,
    /// Songs with no file here are offered too, fetched when played.
    pub streaming: bool,
}

/// Ratings, plays and hearts, laid over the catalog.
#[derive(Debug, Default)]
pub(crate) struct Marks {
    /// 0.1 to 10.
    pub ratings: HashMap<i64, f64>,
    pub plays: HashMap<i64, u64>,
    pub played: HashMap<i64, String>,
    pub stars: store::Stars,
}

struct Built {
    catalog: Arc<Catalog>,
    changes: i64,
    at: Instant,
    /// What it was built with, for "only songs with a file".
    streaming: bool,
}

struct Listener {
    port: u16,
    stop: tokio::sync::watch::Sender<bool>,
}

/// An app that connected, for Settings.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Seen {
    pub app: String,
    /// Unix seconds.
    pub at: i64,
}

/// A song an app says it's playing now.
#[derive(Debug, Clone)]
pub(crate) struct NowPlaying {
    pub device: String,
    pub app: String,
    pub track_id: i64,
    pub since: Instant,
}

pub(crate) struct Inner {
    pub ctx: CoreContext,
    pub cfg: SubsonicConfig,
    /// The app's own routes, once they exist, and the key they ask for.
    api: OnceLock<(axum::Router, AppKey)>,
    listener: tokio::sync::Mutex<Option<Listener>>,
    /// Why it isn't listening, when it should be.
    problem: Mutex<Option<String>>,
    built: tokio::sync::Mutex<Option<Built>>,
    marks: tokio::sync::Mutex<Option<(i64, Arc<Marks>)>>,
    pub(crate) reading: AtomicBool,
    pub(crate) unread: AtomicUsize,
    pub(crate) guesses: auth::Guesses,
    pub(crate) seen: Mutex<Option<Seen>>,
    pub(crate) playing: Mutex<Vec<NowPlaying>>,
    /// The songs of each playlist as each app last saw them: apps take songs
    /// out by place, and that place is in the list they have.
    pub(crate) lists: Mutex<HashMap<(String, i64), Vec<i64>>>,
    pub(crate) media: media::Media,
}

#[derive(Clone)]
pub struct Subsonic {
    pub(crate) inner: Arc<Inner>,
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Subsonic {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Subsonic> {
        ctx.db.migrate(NAME, store::MIGRATIONS)?;
        Ok(Subsonic {
            inner: Arc::new(Inner {
                cfg: ctx.config.module_section(NAME)?,
                media: media::Media::new(ctx.config.data_dir.join("phone-streams")),
                ctx: ctx.clone(),
                api: OnceLock::new(),
                listener: Default::default(),
                problem: Default::default(),
                built: Default::default(),
                marks: Default::default(),
                reading: Default::default(),
                unread: Default::default(),
                guesses: Default::default(),
                seen: Default::default(),
                playing: Default::default(),
                lists: Default::default(),
            }),
        })
    }

    /// Hands over the app's own routes, and starts listening if the user
    /// turned this on. Called once, when the server has built them.
    ///
    /// The key stays in here: it goes on calls this module makes itself, and
    /// only to the routes in [`reach::allowed`].
    pub async fn open(&self, api: axum::Router, key: AppKey) {
        let _ = self.inner.api.set((api, key));
        self.apply().await;
    }

    pub(crate) fn settings(&self) -> Settings {
        let conn = self.inner.ctx.db.conn();
        fn get<T: serde::de::DeserializeOwned>(c: &rusqlite::Connection, key: &str) -> Option<T> {
            settings::get(c, key).ok().flatten()
        }
        Settings {
            on: get(&conn, KEY_ON).unwrap_or(false),
            username: get(&conn, KEY_USER).unwrap_or_else(|| DEFAULT_USER.into()),
            password: get(&conn, KEY_PASSWORD).unwrap_or_default(),
            // One past Murmur's own port, so a development build and the real
            // app don't meet here either.
            port: get(&conn, KEY_PORT)
                .unwrap_or_else(|| self.inner.ctx.config.port.saturating_add(1)),
            reach: get(&conn, KEY_REACH).unwrap_or(Reach::Home),
            streaming: get(&conn, KEY_STREAMING).unwrap_or(true),
        }
    }

    /// Starts, stops or moves the listener to match the settings.
    pub(crate) async fn apply(&self) {
        let s = self.settings();
        let mut listener = self.inner.listener.lock().await;
        let wanted = s.on && !s.password.is_empty();
        if let Some(l) = listener.take() {
            if wanted && l.port == s.port {
                *listener = Some(l);
                return;
            }
            let _ = l.stop.send(true);
            tracing::info!(port = l.port, "phone apps: stopped listening");
        }
        *lock(&self.inner.problem) = None;
        if !wanted {
            if !s.on {
                self.inner.media.forget().await;
            }
            return;
        }
        // Every address of this computer, IPv4: phones are told one of them.
        // Who may use it is decided for each request.
        let addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, s.port));
        let socket = match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!("phone apps: couldn't listen on port {}: {e}", s.port);
                *lock(&self.inner.problem) = Some(match e.kind() {
                    std::io::ErrorKind::AddrInUse => format!(
                        "Another program is using port {}. Pick another port.",
                        s.port
                    ),
                    _ => format!("Couldn't use port {} ({e}). Pick another port.", s.port),
                });
                return;
            }
        };
        let (stop, mut stopped) = tokio::sync::watch::channel(false);
        let app = methods::router(self.clone()).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move {
            let done = axum::serve(socket, app).with_graceful_shutdown(async move {
                let _ = stopped.changed().await;
            });
            if let Err(e) = done.await {
                tracing::warn!("phone apps: {e}");
            }
        });
        tracing::info!(port = s.port, "phone apps: listening");
        *listener = Some(Listener { port: s.port, stop });
        drop(listener);
        // Reads what files say now, so the first app to connect finds it ready.
        let me = self.clone();
        tokio::spawn(async move {
            let _ = me.catalog().await;
        });
    }

    pub(crate) async fn listening(&self) -> Option<u16> {
        self.inner.listener.lock().await.as_ref().map(|l| l.port)
    }

    pub(crate) fn problem(&self) -> Option<String> {
        lock(&self.inner.problem).clone()
    }

    /// Calls one of Murmur's own routes, inside this process.
    pub(crate) async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Response, String> {
        if !reach::allowed(method, path) {
            tracing::error!(method, "phone apps: a route they have no business with");
            return Err("phone apps can't do that".into());
        }
        let (api, key) = self.inner.api.get().ok_or("Murmur is still starting")?;
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header("host", format!("127.0.0.1:{}", self.inner.ctx.config.port))
            .header(KEY_HEADER, key.whole())
            .header("content-type", "application/json")
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .map_err(|e| e.to_string())?;
        match api.clone().oneshot(req).await {
            Ok(r) => Ok(r),
            Err(never) => match never {},
        }
    }

    /// As [`Self::call`], for routes that answer JSON.
    pub(crate) async fn ask(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, (StatusCode, String)> {
        let r = self
            .call(method, path, body)
            .await
            .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, e))?;
        let status = r.status();
        let bytes = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if status.is_success() {
            Ok(v)
        } else {
            let said = v["error"].as_str().unwrap_or("that isn't available");
            Err((status, said.to_string()))
        }
    }

    fn changes(&self) -> i64 {
        store::changes(&self.inner.ctx.db.conn())
    }

    /// The library as apps see it, built again when something changed.
    pub(crate) async fn catalog(&self) -> Result<Arc<Catalog>, String> {
        let streaming = self.settings().streaming;
        let mut built = self.inner.built.lock().await;
        let changes = self.changes();
        if let Some(b) = built.as_ref().filter(|b| b.streaming == streaming) {
            if b.changes == changes || b.at.elapsed() < FRESH {
                return Ok(b.catalog.clone());
            }
        }
        // Who's on each song, when the artists module is on.
        let credits: HashMap<i64, Vec<String>> =
            match self.ask("GET", "/api/artists/credits", None).await {
                Ok(mut v) => serde_json::from_value(v["credits"].take()).unwrap_or_default(),
                Err(_) => HashMap::new(),
            };
        let me = self.clone();
        let (catalog, unread) = tokio::task::spawn_blocking(move || {
            let (tracks, facts, released) = {
                let conn = me.inner.ctx.db.conn();
                let n = tracks::count(&conn)?;
                (
                    tracks::list_page(&conn, u32::try_from(n).unwrap_or(u32::MAX), 0)?,
                    store::facts(&conn)?,
                    tracks::release_dates(&conn)?,
                )
            };
            let unread = facts::unread(&tracks, &facts);
            Ok::<_, rusqlite::Error>((
                Catalog::build(catalog::Input {
                    tracks,
                    facts,
                    credits,
                    released,
                    streaming,
                }),
                unread,
            ))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        let catalog = Arc::new(catalog);
        *built = Some(Built {
            catalog: catalog.clone(),
            changes,
            at: Instant::now(),
            streaming,
        });
        drop(built);
        if !unread.is_empty() && !self.inner.reading.swap(true, Ordering::SeqCst) {
            facts::read_in_background(self.clone(), unread);
        }
        Ok(catalog)
    }

    /// Makes the next request build the catalog again.
    pub(crate) async fn forget_catalog(&self) {
        *self.inner.built.lock().await = None;
    }

    /// Ratings, plays and hearts as they are now.
    pub(crate) async fn marks(&self) -> Arc<Marks> {
        let mut kept = self.inner.marks.lock().await;
        let changes = self.changes();
        if let Some((_, m)) = kept.as_ref().filter(|(c, _)| *c == changes) {
            return m.clone();
        }
        let mut m = Marks::default();
        if let Ok(v) = self.ask("GET", "/api/ratings", None).await {
            for r in v["ratings"].as_array().into_iter().flatten() {
                if let (Some(id), Some(x)) = (r["track_id"].as_i64(), r["rating"].as_f64()) {
                    m.ratings.insert(id, x);
                }
            }
        }
        let counts = self.ask("GET", "/api/playback/plays/counts", None).await;
        let conn = self.inner.ctx.db.conn();
        if let Ok(mut v) = counts {
            m.plays = serde_json::from_value(v["counts"].take()).unwrap_or_default();
            m.played = store::last_played(&conn).unwrap_or_default();
        }
        m.stars = store::stars(&conn).unwrap_or_default();
        drop(conn);
        let m = Arc::new(m);
        *kept = Some((changes, m.clone()));
        m
    }
}

impl Module for Subsonic {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let problem = self.problem();
            ModuleHealth {
                ok: problem.is_none(),
                details: json!({
                    "on": self.settings().on,
                    "port": self.listening().await,
                    "problem": problem,
                }),
            }
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            if let Some(l) = self.inner.listener.lock().await.take() {
                let _ = l.stop.send(true);
            }
        })
    }
}
