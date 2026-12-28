//! Highlights module: the user marks the stretches of a song they like,
//! and from then on the song plays from there.
//!
//! It keeps the marks and two switches, and answers for them through the
//! core's [`PartsSlot`]; playback does the jumping. The song's file is never
//! touched. Marks belong to library songs, so a song from the sites is added
//! to the library before it's marked (the UI does that). Depends only on
//! `murmur-core`.

mod routes;
pub mod store;

use std::sync::Arc;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::parts::{Highlights, PartsSlot, Plan};
use murmur_core::{source_url, tracks, CoreContext, Database, Module};

pub const NAME: &str = "highlights";

#[derive(Clone)]
pub struct Parts {
    db: Arc<Database>,
    slot: PartsSlot,
}

impl Parts {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Parts> {
        Self::start_with(ctx.db.clone(), ctx.parts.clone())
    }

    pub fn start_with(db: Arc<Database>, slot: PartsSlot) -> anyhow::Result<Parts> {
        db.migrate(NAME, store::MIGRATIONS)?;
        let parts = Parts { db, slot };
        parts.slot.provide(Arc::new(parts.clone()));
        parts.slot.changed();
        Ok(parts)
    }

    /// The library song a request or the player means.
    fn song(&self, track_id: Option<i64>, url: Option<&str>) -> Option<i64> {
        let conn = self.db.conn();
        if let Some(id) = track_id {
            return murmur_core::merge::resolve(&conn, id)
                .ok()
                .flatten()
                .map(|t| t.id);
        }
        let clean = source_url::clean(url?).ok()?;
        tracks::find_song(
            &conn,
            clean.site.source(),
            clean.source_id.as_deref(),
            Some(&clean.url),
        )
        .ok()
        .flatten()
        .map(|t| t.id)
    }
}

impl Highlights for Parts {
    fn plan(&self, track_id: Option<i64>, url: Option<&str>, only: bool) -> Option<Plan> {
        let id = self.song(track_id, url)?;
        let conn = self.db.conn();
        let settings = store::settings(&conn).ok()?;
        if !settings.skip && !only {
            return None;
        }
        let parts = store::get(&conn, id).ok()?;
        (!parts.is_empty()).then_some(Plan {
            parts,
            keep_playing: settings.keep_playing && !only,
        })
    }
}

impl Module for Parts {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let marked = store::count(&self.db.conn());
            ModuleHealth {
                ok: marked.is_ok(),
                details: serde_json::json!({ "songs": marked.ok() }),
            }
        })
    }
}
