//! MusicBee import module.
//!
//! Brings what MusicBee knows into Murmur: ratings (stars × 2), play and
//! skip counts, last played, date added, and playlists. MusicBee's files are
//! only read: its iTunes-format library file and its playlists folder.
//!
//! Nothing is saved until the user has looked at the preview and pressed
//! Import. Ratings, playlists and play counts belong to other modules, so the
//! UI saves them through those modules' own routes (modules never call each
//! other) and then records here what it saved, so Undo removes exactly that.
//! The date a song was added is the core's, and is changed here.

pub mod m3u;
pub mod preview;
mod routes;
pub mod store;
pub mod xml;

use std::path::PathBuf;
use std::sync::Arc;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{CoreContext, Database, Module};
use serde::Deserialize;

pub const NAME: &str = "musicbee";

/// The `[musicbee]` section of the config file.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MusicBeeConfig {
    /// MusicBee's library file in iTunes format. Unset: looked for in the
    /// usual places.
    pub xml: Option<PathBuf>,
    /// MusicBee's playlists folder ("library playlists").
    pub playlists: Option<PathBuf>,
}

impl Default for MusicBeeConfig {
    fn default() -> Self {
        MusicBeeConfig {
            xml: None,
            // Development builds never read the user's real folders.
            playlists: murmur_core::config::dev_dir()
                .is_none()
                .then(usual_playlists)
                .flatten(),
        }
    }
}

/// MusicBee's playlists folder, where one is: its own default in the Music
/// folder, or an earlier default layout (read before the default changed).
fn usual_playlists() -> Option<PathBuf> {
    [
        PathBuf::from("D:/Music/Playlists"),
        murmur_core::config::music_dir()
            .join("MusicBee")
            .join("Playlists"),
    ]
    .into_iter()
    .find(|p| p.is_dir())
}

const XML_NAME: &str = "iTunes Music Library.xml";

impl MusicBeeConfig {
    /// The library file: the configured one, or the first that exists where
    /// MusicBee usually keeps it.
    pub fn find_xml(&self) -> Option<PathBuf> {
        if let Some(x) = &self.xml {
            return x.is_file().then(|| x.clone());
        }
        if murmur_core::config::dev_dir().is_some() {
            return None;
        }
        let mut places: Vec<PathBuf> = Vec::new();
        if let Some(m) = dirs::audio_dir() {
            places.push(m.join("MusicBee").join(XML_NAME));
        }
        if let Some(h) = dirs::home_dir() {
            places.push(h.join("Music").join("MusicBee").join(XML_NAME));
        }
        if let Some(p) = &self.playlists {
            // Beside the playlists folder, or in a MusicBee folder there.
            if let Some(parent) = p.parent() {
                places.push(parent.join(XML_NAME));
                places.push(parent.join("MusicBee").join(XML_NAME));
            }
        }
        places.into_iter().find(|p| p.is_file())
    }
}

#[derive(Clone)]
pub struct MusicBee {
    db: Arc<Database>,
    cfg: MusicBeeConfig,
}

impl MusicBee {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<MusicBee> {
        let cfg: MusicBeeConfig = ctx.config.module_section(NAME)?;
        Self::start_with(ctx.db.clone(), cfg)
    }

    pub fn start_with(db: Arc<Database>, cfg: MusicBeeConfig) -> anyhow::Result<MusicBee> {
        db.migrate(NAME, store::MIGRATIONS)?;
        Ok(MusicBee { db, cfg })
    }
}

impl Module for MusicBee {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            ModuleHealth {
                ok: true,
                details: serde_json::json!({
                    "xml_found": self.cfg.find_xml().is_some(),
                }),
            }
        })
    }
}
