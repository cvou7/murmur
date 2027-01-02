//! Murmur core.
//!
//! The core is what every Murmur setup needs: configuration, the SQLite
//! database with its migrations, the shared `tracks` table, settings storage, the module
//! boundary and the HTTP guard. Feature modules (downloads today; library,
//! streaming, Last.fm and others later) depend on this crate and never on
//! each other.

pub mod app_key;
pub mod archive;
pub mod artist_order;
pub mod audio;
pub mod catalog;
pub mod config;
pub mod covers;
pub mod db;
pub mod files;
pub mod http;
pub mod listens;
pub mod matching;
pub mod merge;
mod meter;
pub mod module;
pub mod names;
pub mod other_copy;
pub mod pacing;
pub mod pages;
pub mod parts;
pub mod pictures;
pub mod privacy;
pub mod process;
pub mod ready;
pub mod related;
pub mod same_song;
pub mod settings;
pub mod shared_lists;
pub mod song_edits;
pub mod sound;
pub mod source_url;
pub mod tagedit;
pub mod tags;
pub mod tools;
pub mod track_sources;
pub mod tracks;
pub mod trash;
pub mod ytdlp_update;
pub mod ytmusic;

pub use app_key::AppKey;
pub use config::Config;
pub use db::{Database, Migration};
pub use module::{CoreContext, Module};
pub use tools::Tools;
