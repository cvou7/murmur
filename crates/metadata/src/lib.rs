//! Metadata module: Look up metadata….
//!
//! On request, a song is looked up at its own
//! source (its link never changes), on MusicBrainz, and in Apple's iTunes
//! catalog and Deezer. The user picks the
//! candidate that really is the song, ticks which details to take, and
//! Apply writes them; the pick is remembered and can be undone. A release
//! picked for one song can be used for the whole album: its tracks pair
//! with the album's songs by title and length only. Nothing is guessed and
//! nothing changes until the user picks.
//!
//! The Resolve metadata page lists what's wrong in the library:
//! a missing album or artist, a date that's only a year, a song under the
//! name of whoever uploaded it, a source that's gone or changed. `problems`
//! finds them in the database alone; `suggest` asks the catalogs for fixes
//! when the user presses Find fixes; the user takes or leaves each one.
//! `watch` looks at each song's link now and then in the background, which
//! only ever marks a song, never changes it.
//!
//! Depends only on `murmur-core`.

pub mod album;
pub mod apply;
pub mod candidate;
pub mod catalogs;
mod copies;
pub mod lookup;
pub mod problems;
pub mod releases;
mod resolve;
mod routes;
pub mod samecover;
pub mod sources;
pub mod store;
pub mod suggest;
pub mod watch;
pub mod ytmusic;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{CoreContext, Database, Module};

use crate::candidate::Candidate;

pub const NAME: &str = "metadata";

/// How long a lookup's candidates stay ready for Apply.
const KEEP: Duration = Duration::from_secs(60 * 60);
const MAX_KEPT: usize = 200;

#[derive(Clone)]
pub(crate) struct Looked {
    pub track_id: i64,
    pub candidates: Vec<Candidate>,
    at: Instant,
}

#[derive(Clone)]
pub(crate) struct Planned {
    /// Each paired song's candidate.
    pub pairs: HashMap<i64, Candidate>,
    at: Instant,
}

#[derive(Clone)]
pub struct Metadata {
    pub(crate) db: Arc<Database>,
    pub(crate) sources: Arc<dyn sources::Sources>,
    lookups: Arc<Mutex<HashMap<u64, Looked>>>,
    plans: Arc<Mutex<HashMap<u64, Planned>>>,
    next: Arc<AtomicU64>,
    pub(crate) finder: Arc<suggest::Finder>,
}

fn keep<T>(map: &mut HashMap<u64, T>, at: impl Fn(&T) -> Instant) {
    map.retain(|_, v| at(v).elapsed() < KEEP);
    while map.len() > MAX_KEPT {
        let Some(oldest) = map.iter().min_by_key(|(_, v)| at(v)).map(|(k, _)| *k) else {
            break;
        };
        map.remove(&oldest);
    }
}

impl Metadata {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Metadata> {
        let mut m = Self::with_sources(
            ctx.db.clone(),
            Arc::new(sources::Live::new(ctx.tools.clone())),
        )?;
        m.finder = Arc::new(suggest::Finder::new(suggest::GAP));
        tokio::spawn(watch::run(m.clone()));
        Ok(m)
    }

    /// Without the background look at songs' links, for tests.
    pub fn with_sources(
        db: Arc<Database>,
        sources: Arc<dyn sources::Sources>,
    ) -> anyhow::Result<Metadata> {
        db.migrate(NAME, store::MIGRATIONS)?;
        Ok(Metadata {
            db,
            sources,
            lookups: Default::default(),
            plans: Default::default(),
            next: Arc::new(AtomicU64::new(1)),
            finder: Arc::new(suggest::Finder::new(Duration::ZERO)),
        })
    }

    fn id(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) fn remember_lookup(&self, track_id: i64, candidates: Vec<Candidate>) -> u64 {
        let id = self.id();
        let mut m = self.lookups.lock().unwrap_or_else(|p| p.into_inner());
        m.insert(
            id,
            Looked {
                track_id,
                candidates,
                at: Instant::now(),
            },
        );
        keep(&mut m, |v| v.at);
        id
    }

    pub(crate) fn looked(&self, id: u64) -> Option<Looked> {
        self.lookups
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&id)
            .cloned()
    }

    pub(crate) fn remember_plan(&self, pairs: HashMap<i64, Candidate>) -> u64 {
        let id = self.id();
        let mut m = self.plans.lock().unwrap_or_else(|p| p.into_inner());
        m.insert(
            id,
            Planned {
                pairs,
                at: Instant::now(),
            },
        );
        keep(&mut m, |v| v.at);
        id
    }

    pub(crate) fn planned(&self, id: u64) -> Option<Planned> {
        self.plans
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&id)
            .cloned()
    }

    pub(crate) fn new_batch(&self) -> String {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        format!("b{ms}-{}", self.id())
    }
}

impl Module for Metadata {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let counts = store::counts(&self.db.conn());
            ModuleHealth {
                ok: counts.is_ok(),
                details: counts.unwrap_or_default(),
            }
        })
    }
}
