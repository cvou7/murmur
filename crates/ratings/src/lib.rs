//! Ratings module.
//!
//! The user rates songs from 0.0 to 10.0 in steps of 0.1; a song with no
//! rating is unrated. Albums and artists aren't rated themselves: their
//! scores are worked out from their songs (see `score`). Any song can be set
//! to "don't count" so a skit or an intro doesn't pull an album down.
//! Depends only on `murmur-core`; ratings belong to library songs, so a song
//! from the sites is added to the library before it's rated (the UI does that).

mod routes;
pub mod score;
pub mod store;

use std::sync::Arc;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{CoreContext, Database, Module};

pub const NAME: &str = "ratings";

#[derive(Clone)]
pub struct Ratings {
    db: Arc<Database>,
}

impl Ratings {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Ratings> {
        Self::start_with(ctx.db.clone())
    }

    pub fn start_with(db: Arc<Database>) -> anyhow::Result<Ratings> {
        db.migrate(NAME, store::MIGRATIONS)?;
        Ok(Ratings { db })
    }
}

impl Module for Ratings {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let rated: rusqlite::Result<i64> = self.db.conn().query_row(
                "SELECT COUNT(*) FROM ratings WHERE rating IS NOT NULL",
                [],
                |r| r.get(0),
            );
            ModuleHealth {
                ok: rated.is_ok(),
                details: serde_json::json!({ "rated": rated.ok() }),
            }
        })
    }
}
