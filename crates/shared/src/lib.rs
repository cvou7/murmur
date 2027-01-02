//! Shared playlists module.
//!
//! The same playlist on several people's Murmurs. Everybody has a full copy;
//! changes are small signed notes that the copies swap directly whenever two
//! of them are open, so there's no server that holds a playlist. Only names
//! and links are shared, never files.
//!
//! - [`ops`], [`state`]: the notes, and what a pile of them adds up to
//! - [`lists`]: keeps an ordinary playlist in step with its shared one
//! - [`net`]: finds friends and swaps with them
//! - [`code`]: invite codes
//!
//! Nothing connects anywhere until a playlist is shared or joined. Depends
//! only on `murmur-core`; the playlists module is reached through
//! [`murmur_core::shared_lists`].

pub mod code;
pub mod lists;
pub mod net;
pub mod ops;
pub mod order;
mod routes;
pub mod state;
pub mod store;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{CoreContext, Module};

use lists::Lists;
use net::{Net, Setup};

pub const NAME: &str = "shared";

#[derive(Clone)]
pub struct Shared {
    lists: Lists,
    net: Net,
}

impl Shared {
    /// Needs the playlists module, started before it.
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Shared> {
        Self::start_with(ctx, net::public())
    }

    pub fn start_with(ctx: &CoreContext, setup: Setup) -> anyhow::Result<Shared> {
        let lists = Lists::new(ctx.db.clone(), ctx.shared_lists.clone())?;
        let net = Net::start(lists.clone(), setup);
        Ok(Shared { lists, net })
    }
}

impl Module for Shared {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let ok = self.lists.slot().playlists().is_some();
            ModuleHealth {
                ok,
                details: serde_json::json!({ "relay": self.net.relay() }),
            }
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move { self.net.stop().await })
    }
}
