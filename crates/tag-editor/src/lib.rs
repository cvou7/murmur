//! Tag editor module: Edit tags….
//!
//! Changes the tags inside a song's own file, only when the user presses
//! Save. This is the one feature that writes to files Murmur didn't make, so
//! every write goes through [`murmur_core::files::edit_song`]: a copy of the
//! file is kept first, the change is checked on a temporary copy, and Undo
//! puts back the exact file. Songs with no file aren't changed here.
//!
//! Depends only on `murmur-core`.

pub mod edit;
mod routes;
pub mod store;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{CoreContext, Database, Module};

pub const NAME: &str = "tag_editor";

#[derive(Clone)]
pub struct TagEditor {
    pub(crate) db: Arc<Database>,
    next: Arc<AtomicU64>,
}

impl TagEditor {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<TagEditor> {
        Self::with_db(ctx.db.clone())
    }

    pub fn with_db(db: Arc<Database>) -> anyhow::Result<TagEditor> {
        db.migrate(NAME, store::MIGRATIONS)?;
        Ok(TagEditor {
            db,
            next: Arc::new(AtomicU64::new(1)),
        })
    }

    /// Songs saved together share a batch, undone together.
    pub(crate) fn new_batch(&self) -> String {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        format!("t{ms}-{}", self.next.fetch_add(1, Ordering::Relaxed))
    }
}

impl Module for TagEditor {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let edits = store::count(&self.db.conn());
            ModuleHealth {
                ok: edits.is_ok(),
                details: serde_json::json!({ "edits": edits.ok() }),
            }
        })
    }
}
