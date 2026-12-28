//! Artists module: one page per artist across the library,
//! YouTube Music and SoundCloud.
//!
//! - Library artists get pages from the library's own songs (`local`).
//! - Which sources an artist has, their links, other names and genres come
//!   from MusicBrainz, the user's own downloads, or links the user added.
//!   Discogs fills in what MusicBrainz doesn't have.
//!   Nothing is guessed (see `identity`).
//!
//! Depends only on `murmur-core`. The artist pages on the sites stay in the
//! search module; the UI puts the two together.

pub mod discogs;
pub mod identity;
pub mod index;
pub mod library;
pub mod local;
pub mod mb;
mod routes;
pub mod sites;
pub mod store;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{CoreContext, Database, Module};

pub const NAME: &str = "artists";

#[derive(Clone)]
pub struct Artists {
    pub(crate) db: Arc<Database>,
    pub(crate) mb: mb::Client,
    pub(crate) discogs: discogs::Client,
    pub(crate) sites: sites::Client,
    /// Songs whose link SoundCloud was already asked about, this run.
    pub(crate) asked: Arc<Mutex<HashSet<i64>>>,
}

impl Artists {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Artists> {
        let module = Self::start_with(ctx.db.clone(), mb::DEFAULT_BASE, discogs::DEFAULT_BASE)?;
        let db = ctx.db.clone();
        ctx.artist_order.provide(move |conn| {
            library::read_in_background(&db);
            library::places(conn)
        });
        Ok(module)
    }

    /// The addresses of MusicBrainz's and Discogs' APIs; tests point them at
    /// a stand-in.
    pub fn start_with(
        db: Arc<Database>,
        mb_base: &str,
        discogs_base: &str,
    ) -> anyhow::Result<Artists> {
        db.migrate(NAME, store::MIGRATIONS)?;
        db.migrate(library::MIGRATIONS_NAME, library::MIGRATIONS)?;
        Ok(Artists {
            db,
            mb: mb::Client::new(mb_base),
            discogs: discogs::Client::new(discogs_base),
            sites: sites::Client::default(),
            asked: Arc::default(),
        })
    }

    /// Asks a stand-in about artist pages on other sites; for tests.
    pub fn with_sites(mut self, base: &str) -> Artists {
        self.sites = sites::Client::at(base);
        self
    }
}

impl Module for Artists {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let known: rusqlite::Result<i64> = self.db.conn().query_row(
                "SELECT COUNT(*) FROM artist_lookups WHERE mbid IS NOT NULL",
                [],
                |r| r.get(0),
            );
            ModuleHealth {
                ok: known.is_ok(),
                details: serde_json::json!({ "found_on_musicbrainz": known.ok() }),
            }
        })
    }
}
