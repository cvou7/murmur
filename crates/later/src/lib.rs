//! Listen-later module.
//!
//! Songs, artists and albums saved to come back to, so a browser tab can
//! close. Nothing is downloaded and nothing enters the library: a saved song
//! is a link with its names. The backlog comes back one pick at a time (the
//! oldest thing waiting), and "Not now" sends a pick to the back of the line.
//! Depends only on `murmur-core`; playing, adding to the library and opening
//! pages are put together by the UI.

mod routes;
pub mod store;

use std::sync::Arc;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{CoreContext, Database, Module};

pub const NAME: &str = "later";

#[derive(Clone)]
pub struct Later {
    db: Arc<Database>,
}

impl Later {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Later> {
        ctx.db.migrate(NAME, store::MIGRATIONS)?;
        Ok(Later { db: ctx.db.clone() })
    }
}

impl Module for Later {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let count = store::waiting_count(&self.db.conn());
            ModuleHealth {
                ok: count.is_ok(),
                details: serde_json::json!({ "waiting": count.ok() }),
            }
        })
    }
}
