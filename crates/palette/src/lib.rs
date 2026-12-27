//! Command palette module: Ctrl+K to find or do anything.
//!
//! The palette is all view: it lists what the UI can already reach (songs,
//! playlists, pages, actions), so this module keeps no data and serves no
//! routes. It exists so the palette can be turned off in the config like
//! every other feature, and then leaves no trace.

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::Module;

pub const NAME: &str = "palette";

pub struct Palette;

impl Module for Palette {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        axum::Router::new()
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async {
            ModuleHealth {
                ok: true,
                details: serde_json::json!({}),
            }
        })
    }
}
