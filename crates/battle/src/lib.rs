//! Battle module.
//!
//! The user picks between two songs (or two albums) at a time, and the
//! picks become a ranking. Pairs are chosen so the ranking settles in about
//! `n·log2(n)/2` picks instead of every possible pair (see `rank`). A battle
//! can be stopped at any time and picked up again. From the ranking it can
//! suggest ratings, which the UI shows for review: this module never writes
//! a rating itself (ratings belong to the `ratings` module, and modules never
//! call each other).
//!
//! What's in a battle is the UI's business: each item is a small JSON object
//! (a song or an album as the UI shows it), stored as it came. The module
//! only ever works with the items' places in the list.

pub mod rank;
mod routes;
pub mod store;

use std::sync::Arc;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{CoreContext, Database, Module};

pub const NAME: &str = "battle";

#[derive(Clone)]
pub struct Battle {
    db: Arc<Database>,
}

impl Battle {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Battle> {
        Self::start_with(ctx.db.clone())
    }

    pub fn start_with(db: Arc<Database>) -> anyhow::Result<Battle> {
        db.migrate(NAME, store::MIGRATIONS)?;
        Ok(Battle { db })
    }
}

impl Module for Battle {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let open: rusqlite::Result<i64> = self.db.conn().query_row(
                "SELECT COUNT(*) FROM battles WHERE finished_at IS NULL",
                [],
                |r| r.get(0),
            );
            ModuleHealth {
                ok: open.is_ok(),
                details: serde_json::json!({ "open": open.ok() }),
            }
        })
    }
}
