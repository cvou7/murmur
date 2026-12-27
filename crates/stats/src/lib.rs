//! Stats module.
//!
//! `GET /api/stats?from=&to=` gives everything the Stats page and Wrapped
//! are worked out from: each play and skip in the period with when it
//! happened and how long it was heard, and the songs they're of. Grouping by
//! day, hour and artist is the UI's, which knows the user's time zone and
//! how artist lines are shown.
//!
//! `GET /api/stats/days?ranges=from:to,..` gives what was played and added
//! on particular days, for "On this day".
//!
//! The module owns no tables. It reads the play log (playback) and ratings
//! when those tables exist, so it depends only on `murmur-core`.

mod report;
mod routes;

use std::sync::Arc;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{CoreContext, Database, Module};

pub use report::{days, report, Day, DaySong, Event, Report, Song};

pub const NAME: &str = "stats";

#[derive(Clone)]
pub struct Stats {
    pub(crate) db: Arc<Database>,
}

impl Stats {
    pub fn start(ctx: &CoreContext) -> Stats {
        Stats::start_with(ctx.db.clone())
    }

    pub fn start_with(db: Arc<Database>) -> Stats {
        Stats { db }
    }
}

impl Module for Stats {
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
                details: serde_json::json!({}),
            }
        })
    }
}
