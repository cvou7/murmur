//! The module boundary.
//!
//! A module is a feature above the core that can be turned on or off in the
//! config. It gets a [`CoreContext`], owns its own tables (through its own
//! migrations) and its own routes under `/api/<name>`. Modules never call each
//! other; anything shared goes through the core.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::{Config, Database, Tools};

#[derive(Clone)]
pub struct CoreContext {
    pub config: Arc<Config>,
    pub db: Arc<Database>,
    /// Finds external tools (config, bundled, PATH) for every module.
    pub tools: Arc<Tools>,
    /// What's being listened to, for modules that follow it (Last.fm).
    pub listens: crate::listens::ListenBus,
    /// Where Autoplay's related songs come from (search provides them).
    pub related: crate::related::RelatedSlot,
    /// How playback should sound (the sound module says, playback applies).
    pub sound: crate::sound::SoundBus,
    /// Songs' highlights (that module provides them, playback jumps).
    pub parts: crate::parts::PartsSlot,
    /// Where artists and their releases are looked up (search provides it).
    pub catalog: crate::catalog::CatalogSlot,
    /// The order of a list sorted by artist (the artists module says).
    pub artist_order: crate::artist_order::ArtistOrderSlot,
    /// Playlists shared with friends (playlists provides, sharing asks).
    pub shared_lists: crate::shared_lists::SharedListsSlot,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait Module: Send + Sync {
    /// Config and URL name, for example `downloads`.
    fn name(&self) -> &'static str;

    /// Routes, mounted under `/api/<name>`.
    fn router(&self) -> axum::Router;

    /// The module's part of `/health`: whether it can do its job, and why not.
    fn health(&self) -> BoxFuture<'_, ModuleHealth>;

    /// Decides what the user's browser extension may ask for. Only the
    /// extension module has one; without it, browser extensions are refused.
    fn gate(&self) -> Option<Arc<dyn crate::http::Gate>> {
        None
    }

    /// Called once when the server stops, before it exits, so the module can
    /// save what it has in memory. Most modules have nothing to do.
    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ModuleHealth {
    /// False when something the module needs is missing.
    pub ok: bool,
    pub details: serde_json::Value,
}
