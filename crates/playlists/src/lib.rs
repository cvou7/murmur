//! Playlists module.
//!
//! Playlists are kept in the app's database: a name and an
//! ordered list of library songs, downloaded or streaming only. M3U is
//! export only; the Murmur playlist format (`murmur`) goes both ways. Depends only on `murmur-core`: adding a song from the sites
//! to the library and downloading it are put together by the UI through the
//! core and the downloads module, never from here.

pub mod folders;
pub mod m3u;
pub mod murmur;
mod routes;
mod shared;
pub mod site;
pub mod store;

use std::sync::Arc;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::shared_lists::SharedListsSlot;
use murmur_core::{CoreContext, Database, Module};

pub const NAME: &str = "playlists";

#[derive(Clone)]
pub struct Playlists {
    db: Arc<Database>,
    shared: SharedListsSlot,
}

impl Playlists {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Playlists> {
        ctx.db.migrate(NAME, store::MIGRATIONS)?;
        match murmur::forget_unused(&ctx.db.conn()) {
            Ok(0) => {}
            Ok(n) => tracing::info!(songs = n, "forgot unavailable songs no playlist holds"),
            Err(e) => tracing::warn!("couldn't tidy unavailable songs: {e}"),
        }
        ctx.shared_lists.provide(Arc::new(shared::Access));
        Ok(Playlists {
            db: ctx.db.clone(),
            shared: ctx.shared_lists.clone(),
        })
    }
}

impl Module for Playlists {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let count = store::list(&self.db.conn()).map(|l| l.len());
            ModuleHealth {
                ok: count.is_ok(),
                details: serde_json::json!({ "playlists": count.ok() }),
            }
        })
    }
}
