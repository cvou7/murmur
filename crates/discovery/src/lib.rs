//! Discovery module: artists the user doesn't
//! have yet, mixes built from songs and artists they pick, and new releases
//! by the artists they have.
//!
//! It asks the sites through the core's [`CatalogSlot`] and [`RelatedSlot`]
//! (search fills both), so it depends only on `murmur-core`. Nothing is added
//! to the library or downloaded from here.
//!
//! Asking is slow and the sites dislike being asked a lot, so every answer is
//! kept, a page shows what's kept at once, and anything older is refreshed in
//! the background, one request at a time.
//!
//! [`CatalogSlot`]: murmur_core::catalog::CatalogSlot
//! [`RelatedSlot`]: murmur_core::related::RelatedSlot

mod artists;
mod auto;
mod cache;
mod feed;
mod mixes;
mod recommend;
mod routes;
mod store;
mod taste;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use murmur_core::catalog::{Catalog, CatalogSlot};
use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::related::{Related, RelatedSlot};
use murmur_core::{CoreContext, Database, Module};

pub const NAME: &str = "discovery";

/// The pause after each request to a site.
const GAP: Duration = Duration::from_millis(400);
/// How long after starting before the first look, and between looks.
const SETTLE: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(3600);

#[derive(Default, Clone)]
struct Job {
    running: bool,
    error: Option<String>,
}

#[derive(Clone)]
pub struct Discovery {
    db: Arc<Database>,
    catalog: CatalogSlot,
    related: RelatedSlot,
    gap: Duration,
    jobs: Arc<Mutex<HashMap<String, Job>>>,
    /// Background work asks the sites one job at a time, except the release
    /// feed, which has its own turn so it never waits behind a mix.
    turn: Arc<tokio::sync::Mutex<()>>,
    feed_turn: Arc<tokio::sync::Mutex<()>>,
    /// And recommendations, which someone is waiting on.
    rec_turn: Arc<tokio::sync::Mutex<()>>,
}

impl Discovery {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Discovery> {
        ctx.db.migrate(NAME, store::MIGRATIONS)?;
        Ok(Discovery {
            db: ctx.db.clone(),
            catalog: ctx.catalog.clone(),
            related: ctx.related.clone(),
            gap: GAP,
            jobs: Default::default(),
            turn: Default::default(),
            feed_turn: Default::default(),
            rec_turn: Default::default(),
        })
    }

    /// No pause between requests (tests).
    pub fn without_pauses(mut self) -> Discovery {
        self.gap = Duration::ZERO;
        self
    }

    /// Keeps the release feed and the automatic mixes up to date while the
    /// app runs, so they're ready when their page is opened.
    pub fn keep_fresh(&self) {
        let me = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(SETTLE).await;
            loop {
                feed::refresh_if_stale(&me);
                if let Err(e) = auto::tend(&me) {
                    tracing::warn!("discovery couldn't look after the automatic mixes: {e}");
                }
                tokio::time::sleep(EVERY).await;
            }
        });
    }

    fn catalog(&self) -> anyhow::Result<Arc<dyn Catalog>> {
        self.catalog
            .get()
            .ok_or_else(|| anyhow::anyhow!("search is off"))
    }

    fn related(&self) -> anyhow::Result<Arc<dyn Related>> {
        self.related
            .get()
            .ok_or_else(|| anyhow::anyhow!("search is off"))
    }

    fn jobs(&self) -> std::sync::MutexGuard<'_, HashMap<String, Job>> {
        self.jobs.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn job(&self, key: &str) -> Job {
        self.jobs().get(key).cloned().unwrap_or_default()
    }

    /// Runs `work` in the background, unless `key` is already being done.
    fn spawn<F, Fut>(&self, key: &str, work: F)
    where
        F: FnOnce(Discovery) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = anyhow::Result<()>> + Send,
    {
        {
            let mut jobs = self.jobs();
            let job = jobs.entry(key.to_string()).or_default();
            if job.running {
                return;
            }
            job.running = true;
        }
        let me = self.clone();
        let key = key.to_string();
        tokio::spawn(async move {
            let turn = if key == "releases" {
                me.feed_turn.clone()
            } else if key.starts_with("rec:") {
                me.rec_turn.clone()
            } else {
                me.turn.clone()
            };
            let result = {
                let _turn = turn.lock().await;
                work(me.clone()).await
            };
            let error = result.err().map(|e| {
                tracing::info!("discovery ({key}): {e:#}");
                format!("{e:#}")
            });
            me.jobs().insert(
                key,
                Job {
                    running: false,
                    error,
                },
            );
        });
    }
}

impl Module for Discovery {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let search = self.catalog.get().is_some();
            ModuleHealth {
                ok: search,
                details: serde_json::json!({ "search": search }),
            }
        })
    }
}
