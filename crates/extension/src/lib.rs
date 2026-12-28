//! Browser extension module.
//!
//! Lets the Murmur browser extension (`extension/` in this repository) add
//! songs, artists and albums from YouTube, YouTube Music and SoundCloud.
//!
//! A browser is connected once, with a short code Settings shows and the
//! user types into the extension. The extension then holds a random key.
//! The core's request guard asks this module about every request an extension
//! makes: without a key it can only try a code, and with one it can only use
//! the routes in [`ALLOWED`], which add things or say what a page needs to
//! know. It can't list the library, change or remove anything, or read or
//! change settings. Websites never get this far. Depends only on `murmur-core`.

mod routes;
mod store;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::Method;
use murmur_core::http::Gate;
use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{CoreContext, Database, Module};

pub const NAME: &str = "extension";

/// How long a code works, and how many wrong tries end it.
const CODE_LASTS: Duration = Duration::from_secs(5 * 60);
const MAX_TRIES: u8 = 5;

/// The one route an extension with no key may use.
const CONNECT: &str = "/api/extension/connect";

/// Everything a connected extension may ask for. `*` stands for a number.
const ALLOWED: &[(Method, &str)] = &[
    (Method::GET, "/api/extension/hello"),
    (Method::POST, "/api/extension/songs"),
    // What a link is, from its site.
    (Method::POST, "/api/playlist_import/song"),
    (Method::GET, "/api/search/artist"),
    (Method::GET, "/api/search/release"),
    // Adding.
    (Method::POST, "/api/tracks"),
    (Method::POST, "/api/downloads"),
    (Method::GET, "/api/downloads/settings"),
    (Method::GET, "/api/downloads/jobs/*"),
    (Method::POST, "/api/later"),
    (Method::GET, "/api/playlists"),
    (Method::POST, "/api/playlists/*/tracks"),
];

fn allowed(method: &Method, path: &str) -> bool {
    ALLOWED.iter().any(|(m, route)| {
        m == method
            && route.split('/').count() == path.split('/').count()
            && route.split('/').zip(path.split('/')).all(|(r, p)| {
                if r == "*" {
                    !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())
                } else {
                    r == p
                }
            })
    })
}

struct Code {
    code: String,
    until: Instant,
    tries_left: u8,
}

struct Inner {
    db: Arc<Database>,
    /// The code being shown in Settings. Only in memory, one at a time.
    code: Mutex<Option<Code>>,
    /// Goes up when a browser adds something, so the app knows to reload.
    changes: AtomicU64,
    /// Which modules are on, for the extension to show only what works.
    modules: Vec<&'static str>,
}

#[derive(Clone)]
pub struct Extension {
    inner: Arc<Inner>,
}

/// The modules the extension's buttons need.
const USES: &[&str] = &[
    "downloads",
    "later",
    "playlists",
    "playlist_import",
    "search",
];

impl Extension {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Extension> {
        ctx.db.migrate(NAME, store::MIGRATIONS)?;
        Ok(Extension {
            inner: Arc::new(Inner {
                db: ctx.db.clone(),
                code: Mutex::new(None),
                changes: AtomicU64::new(0),
                modules: USES
                    .iter()
                    .copied()
                    .filter(|m| ctx.config.module_enabled(m))
                    .collect(),
            }),
        })
    }

    pub(crate) fn db(&self) -> &Database {
        &self.inner.db
    }

    fn code(&self) -> std::sync::MutexGuard<'_, Option<Code>> {
        let mut c = self.inner.code.lock().unwrap_or_else(|e| e.into_inner());
        if c.as_ref().is_some_and(|c| c.until <= Instant::now()) {
            *c = None;
        }
        c
    }

    /// A new six-digit code, replacing any other.
    pub(crate) fn new_code(&self) -> anyhow::Result<String> {
        let mut b = [0u8; 8];
        getrandom::fill(&mut b)?;
        let code = format!("{:06}", u64::from_le_bytes(b) % 1_000_000);
        *self.code() = Some(Code {
            code: code.clone(),
            until: Instant::now() + CODE_LASTS,
            tries_left: MAX_TRIES,
        });
        Ok(code)
    }

    pub(crate) fn cancel_code(&self) {
        *self.code() = None;
    }

    pub(crate) fn waiting(&self) -> bool {
        self.code().is_some()
    }

    /// Whether the code is right. A right one is used up, and so is one
    /// that was guessed at too often.
    pub(crate) fn use_code(&self, given: &str) -> bool {
        let mut held = self.code();
        let Some(c) = held.as_mut() else {
            return false;
        };
        if c.code == given {
            *held = None;
            return true;
        }
        c.tries_left -= 1;
        if c.tries_left == 0 {
            *held = None;
        }
        false
    }

    /// Connects a browser and gives it its key.
    pub(crate) fn connect(&self, name: &str, origin: &str) -> anyhow::Result<String> {
        let mut b = [0u8; 32];
        getrandom::fill(&mut b)?;
        let key: String = b.iter().map(|b| format!("{b:02x}")).collect();
        store::add(&self.db().conn(), name, origin, &key)?;
        Ok(key)
    }
}

impl Gate for Extension {
    fn admit(
        &self,
        origin: Option<&str>,
        key: Option<&str>,
        method: &Method,
        path: &str,
    ) -> Result<(), &'static str> {
        if method == Method::POST && path == CONNECT && origin.is_some() {
            return Ok(());
        }
        let key = key.ok_or("connect this browser in Murmur's Settings first")?;
        let owner = store::origin_of(&self.db().conn(), key)
            .ok()
            .flatten()
            .ok_or("this browser isn't connected to Murmur any more")?;
        // A key only works for the extension it was given to.
        if origin.is_some_and(|o| o != owner) {
            return Err("this browser isn't connected to Murmur any more");
        }
        if !allowed(method, path) {
            return Err("the browser extension can't do that");
        }
        Ok(())
    }

    fn done(&self, path: &str) {
        // These two only answer questions.
        if path.starts_with("/api/extension/") || path == "/api/playlist_import/song" {
            return;
        }
        self.inner.changes.fetch_add(1, Ordering::Relaxed);
    }
}

impl Module for Extension {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn gate(&self) -> Option<Arc<dyn Gate>> {
        Some(Arc::new(self.clone()))
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let browsers = store::list(&self.db().conn()).map(|b| b.len());
            ModuleHealth {
                ok: browsers.is_ok(),
                details: serde_json::json!({ "browsers": browsers.ok() }),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_listed_routes_are_allowed() {
        assert!(allowed(&Method::POST, "/api/tracks"));
        assert!(allowed(&Method::POST, "/api/playlists/12/tracks"));
        for (m, p) in [
            (Method::GET, "/api/tracks"),
            (Method::GET, "/api/tracks/1"),
            (Method::DELETE, "/api/tracks/1"),
            (Method::GET, "/api/downloads/jobs"),
            (Method::PUT, "/api/downloads/settings"),
            (Method::GET, "/api/playlists/12"),
            (Method::DELETE, "/api/playlists/12"),
            (Method::POST, "/api/playlists/x/tracks"),
            (Method::POST, "/api/playlists//tracks"),
            (Method::POST, "/api/extension/code"),
            (Method::GET, "/api/extension"),
            (Method::POST, "/api/tracks/"),
        ] {
            assert!(!allowed(&m, p), "{m} {p}");
        }
    }
}
