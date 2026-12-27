//! Credits module: every artist on a song, not just the uploader.
//!
//! A SoundCloud or YouTube upload by artist A that features B and C usually
//! comes in credited to A alone. This module looks at each song Murmur adds
//! or downloads, in the background:
//!
//! 1. It reads credits from the title ("(feat. B)", "(w/ B)", "A x B - Song")
//!    and from credit lines in the description.
//! 2. It asks YouTube Music and MusicBrainz for the same recording (same
//!    title, a shared artist, lengths within three seconds) and reads their
//!    artist lists.
//! 3. It decides (see `parse::decide`): a single name credited in the title is
//!    added at once; artists found through the sites are offered with Apply;
//!    anything unsure or conflicting is marked for review. Nothing is guessed.
//!
//! Artists are saved in the app and, for Murmur's own downloads, in the file
//! (joined with "; "). Files the library scan found are never changed. Every
//! change can be undone. Depends only on `murmur-core`.

mod check;
pub mod lookup;
pub mod parse;
mod routes;
pub mod store;

use std::sync::Arc;
use std::time::Duration;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{CoreContext, Database, Module};

pub const NAME: &str = "credits";

/// How often new songs are looked for.
const EVERY: Duration = Duration::from_secs(20);
/// Songs checked per round, so a big first run doesn't hammer the sites.
const PER_ROUND: u32 = 10;

#[derive(Clone)]
pub struct Credits {
    db: Arc<Database>,
    wake: Arc<tokio::sync::Notify>,
}

impl Credits {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Credits> {
        let c = Self::start_with(ctx.db.clone())?;
        tokio::spawn(c.clone().run());
        Ok(c)
    }

    /// Without the background checks, for tests.
    pub fn start_with(db: Arc<Database>) -> anyhow::Result<Credits> {
        db.migrate(NAME, store::MIGRATIONS)?;
        Ok(Credits {
            db,
            wake: Arc::new(tokio::sync::Notify::new()),
        })
    }

    async fn run(self) {
        let client = lookup::client();
        let pace = check::Pace::new();
        loop {
            let due = store::due(&self.db.conn(), PER_ROUND).unwrap_or_else(|e| {
                tracing::warn!("credits: songs to check not read: {e}");
                Vec::new()
            });
            let known = if due.is_empty() {
                Default::default()
            } else {
                store::known_artists(&self.db.conn()).unwrap_or_default()
            };
            for id in &due {
                if let Err(e) = check::run(&self.db, &client, &pace, &known, *id).await {
                    tracing::warn!(track_id = id, "credits not checked: {e}");
                    // Don't try the same song every round.
                    let _ = store::give_up(&self.db.conn(), *id);
                }
            }
            if due.len() as u32 == PER_ROUND {
                continue;
            }
            tokio::select! {
                _ = tokio::time::sleep(EVERY) => {}
                _ = self.wake.notified() => {}
            }
        }
    }
}

impl Module for Credits {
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
