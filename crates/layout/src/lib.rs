//! Edit layout module: rearrange the window and keep layouts.
//!
//! The UI decides what a layout means and draws it. This module keeps it with
//! the app's settings, so it's in Murmur's backups like everything else. With
//! the module off, the window keeps its default layout and there's nothing
//! about it in Settings or the palette. It depends only on `murmur-core`.

mod routes;

use std::sync::Arc;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{settings, CoreContext, Database, Module};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const NAME: &str = "layout";

const KEY: &str = "layout.state";

/// The arrangement in use and the saved layouts. What's inside each is the
/// UI's: it reads them tolerantly, so pieces can come and go between versions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub current: Map<String, Value>,
    pub saved: Vec<Map<String, Value>>,
}

#[derive(Clone)]
pub struct Layout {
    db: Arc<Database>,
}

impl Layout {
    pub fn start(ctx: &CoreContext) -> Layout {
        Self::start_with(ctx.db.clone())
    }

    pub fn start_with(db: Arc<Database>) -> Layout {
        Layout { db }
    }

    /// None until one is kept: a new install, or data restored from a backup
    /// made before layouts were in them.
    pub fn state(&self) -> anyhow::Result<Option<State>> {
        settings::get(&self.db.conn(), KEY).map_err(Into::into)
    }

    pub fn keep(&self, state: &State) -> anyhow::Result<()> {
        settings::set(&self.db.conn(), KEY, state).map_err(Into::into)
    }
}

impl Module for Layout {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use murmur_backup::store::{self, Kind};
    use serde_json::json;

    use super::*;

    fn named(name: &str) -> State {
        serde_json::from_value(json!({
            "current": { "hidden": ["bar.repeat"] },
            "saved": [{ "id": 1, "name": name }],
        }))
        .unwrap()
    }

    fn open(path: &Path) -> Layout {
        Layout::start_with(Arc::new(Database::open(path).unwrap()))
    }

    fn restore(db: &Path, backup: &store::Info) {
        store::stage_restore(&store::dir_for(db), Path::new(&backup.path)).unwrap();
        store::apply_pending(db, None).unwrap().unwrap();
    }

    #[test]
    fn a_backup_brings_the_layouts_back() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("murmur.db");
        open(&p).keep(&named("Evening")).unwrap();
        let b = store::snapshot(&p, &store::dir_for(&p), Kind::Manual, None, None).unwrap();
        open(&p).keep(&named("Changed since")).unwrap();
        restore(&p, &b);
        assert_eq!(open(&p).state().unwrap(), Some(named("Evening")));
    }

    #[test]
    fn a_backup_from_before_layouts_still_restores() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("murmur.db");
        assert_eq!(open(&p).state().unwrap(), None);
        let b = store::snapshot(&p, &store::dir_for(&p), Kind::Manual, None, None).unwrap();
        open(&p).keep(&named("Evening")).unwrap();
        restore(&p, &b);
        assert_eq!(
            open(&p).state().unwrap(),
            None,
            "the app then keeps its own"
        );
        open(&p).keep(&named("Evening")).unwrap();
        assert_eq!(open(&p).state().unwrap(), Some(named("Evening")));
    }
}
