//! Auto playlists module.
//!
//! A playlist made of rules ("artist contains …", "in no playlist", "rated
//! 8 or more") that is worked out each time it's opened, so it never goes
//! stale. Matches are read-only: nothing is dropped into an auto playlist.
//! Depends only on `murmur-core`. Ratings, play counts, producers and playlist
//! membership live in other modules' tables; they are read only when those
//! tables exist, and a rule about one that isn't there is refused (the UI
//! doesn't offer it).

mod routes;
pub mod rules;
pub mod store;

use std::sync::Arc;

use murmur_core::artist_order::ArtistOrderSlot;
use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{CoreContext, Database, Module};

pub const NAME: &str = "autoplaylists";

#[derive(Clone)]
pub struct AutoPlaylists {
    pub(crate) db: Arc<Database>,
    pub(crate) order: ArtistOrderSlot,
}

impl AutoPlaylists {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<AutoPlaylists> {
        let mut module = Self::start_with(ctx.db.clone())?;
        module.order = ctx.artist_order.clone();
        Ok(module)
    }

    pub fn start_with(db: Arc<Database>) -> anyhow::Result<AutoPlaylists> {
        db.migrate(NAME, store::MIGRATIONS)?;
        Ok(AutoPlaylists {
            db,
            order: ArtistOrderSlot::default(),
        })
    }
}

impl Module for AutoPlaylists {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let n: rusqlite::Result<i64> =
                self.db
                    .conn()
                    .query_row("SELECT COUNT(*) FROM auto_playlists", [], |r| r.get(0));
            ModuleHealth {
                ok: n.is_ok(),
                details: serde_json::json!({ "auto_playlists": n.ok() }),
            }
        })
    }
}
