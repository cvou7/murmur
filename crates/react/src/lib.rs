//! React module: the cover, the background and the waveform
//! answer the music's beats and energy jumps, subtly.
//!
//! The finding happens in the UI, from the waveform the backend already
//! measures and caches (playback module), so nothing here touches playback.
//! This module only keeps the user's choices: on or off, how strong, and
//! whether a gamepad rumbles. It depends only on `murmur-core`.

mod routes;

use std::sync::Arc;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{settings, CoreContext, Database, Module};
use serde::Serialize;

pub const NAME: &str = "react";

const KEY_ON: &str = "react.on";
const KEY_STRENGTH: &str = "react.strength";
const KEY_RUMBLE: &str = "react.rumble";
const KEY_OFFSET: &str = "react.offset_ms";
/// The sync until the user sets one: a little early is what feels on time.
const DEFAULT_OFFSET_MS: i32 = -150;
const KEY_COVER: &str = "react.move_cover";

/// How much the app moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Strength {
    Subtle,
    Normal,
    Strong,
    Intense,
    Max,
}

/// The user's choices. Each effect has its own switch, so the mix is theirs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    pub enabled: bool,
    pub strength: Strength,
    /// A connected gamepad rumbles with the bass.
    pub rumble: bool,
    /// Sync: how many milliseconds later (+) or earlier (-) the app answers the
    /// music, to line up with what's heard.
    pub offset_ms: i32,
    /// The cover swells with the music; off keeps it still.
    pub move_cover: bool,
    /// The soft light rising from the player bar.
    pub glow: bool,
    /// An edge light that follows the highs. Off until turned on.
    pub edge: bool,
    /// The full-screen backdrop lifts with the bass. Off until turned on.
    pub backdrop: bool,
    /// The line being sung swells with the bass in full screen.
    pub lyrics: bool,
    /// Gently follows Murmur's volume: full from about half up, easing down below, still when muted.
    pub volume: bool,
    /// At Feel it: the view shakes and smears a little on the hardest kicks.
    pub punch: bool,
    /// Shake and blur also outside full screen (normal view and side panel). Off until turned on.
    pub punch_all: bool,
}

/// What a `PUT` may change; anything left out stays.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub enabled: Option<bool>,
    pub strength: Option<Strength>,
    pub rumble: Option<bool>,
    pub offset_ms: Option<i32>,
    pub move_cover: Option<bool>,
    pub glow: Option<bool>,
    pub edge: Option<bool>,
    pub backdrop: Option<bool>,
    pub lyrics: Option<bool>,
    pub volume: Option<bool>,
    pub punch: Option<bool>,
    pub punch_all: Option<bool>,
}

/// Most the sync can move either way.
pub const MAX_OFFSET_MS: i32 = 300;

#[derive(Clone)]
pub struct React {
    db: Arc<Database>,
}

impl React {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<React> {
        Ok(Self::start_with(ctx.db.clone()))
    }

    pub fn start_with(db: Arc<Database>) -> React {
        React { db }
    }

    /// On and subtle until the user says otherwise. Rumble, the edge light and
    /// the backdrop lift are opt-in.
    pub fn settings(&self) -> Settings {
        let conn = self.db.conn();
        let flag =
            |key: &str, default: bool| settings::get(&conn, key).ok().flatten().unwrap_or(default);
        Settings {
            enabled: flag(KEY_ON, true),
            strength: settings::get(&conn, KEY_STRENGTH)
                .ok()
                .flatten()
                .unwrap_or(Strength::Subtle),
            rumble: flag(KEY_RUMBLE, false),
            offset_ms: settings::get::<i32>(&conn, KEY_OFFSET)
                .ok()
                .flatten()
                .unwrap_or(DEFAULT_OFFSET_MS)
                .clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS),
            move_cover: flag(KEY_COVER, true),
            glow: flag("react.glow", true),
            edge: flag("react.edge", false),
            backdrop: flag("react.backdrop", false),
            lyrics: flag("react.lyrics", true),
            volume: flag("react.volume", true),
            punch: flag("react.punch", true),
            punch_all: flag("react.punch_all", false),
        }
    }

    pub fn update(&self, c: Change) -> rusqlite::Result<Settings> {
        {
            let conn = self.db.conn();
            let flags = [
                (KEY_ON, c.enabled),
                (KEY_RUMBLE, c.rumble),
                (KEY_COVER, c.move_cover),
                ("react.glow", c.glow),
                ("react.edge", c.edge),
                ("react.backdrop", c.backdrop),
                ("react.lyrics", c.lyrics),
                ("react.volume", c.volume),
                ("react.punch", c.punch),
                ("react.punch_all", c.punch_all),
            ];
            for (key, v) in flags {
                if let Some(v) = v {
                    settings::set(&conn, key, &v)?;
                }
            }
            if let Some(v) = c.strength {
                settings::set(&conn, KEY_STRENGTH, &v)?;
            }
            if let Some(v) = c.offset_ms {
                settings::set(&conn, KEY_OFFSET, &v.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS))?;
            }
        }
        Ok(self.settings())
    }
}

impl Module for React {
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
                details: serde_json::json!({ "on": self.settings().enabled }),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn react() -> React {
        React::start_with(Arc::new(Database::open_in_memory().unwrap()))
    }

    #[test]
    fn defaults_are_calm() {
        let s = react().settings();
        assert!(
            s.enabled && s.move_cover && s.glow && s.lyrics && s.volume && s.punch && !s.punch_all
        );
        assert!(!s.rumble && !s.edge && !s.backdrop);
        assert_eq!((s.strength, s.offset_ms), (Strength::Subtle, -150));
    }

    #[test]
    fn changes_are_kept_one_at_a_time() {
        let r = react();
        r.update(Change {
            enabled: Some(false),
            ..Default::default()
        })
        .unwrap();
        r.update(Change {
            strength: Some(Strength::Max),
            rumble: Some(true),
            offset_ms: Some(-9999),
            move_cover: Some(false),
            edge: Some(true),
            ..Default::default()
        })
        .unwrap();
        let s = r.settings();
        assert!(!s.enabled && s.rumble && !s.move_cover && s.edge);
        assert_eq!(s.strength, Strength::Max);
        assert_eq!(
            s.offset_ms, -MAX_OFFSET_MS,
            "kept within what the slider allows"
        );
        assert!(s.glow && s.lyrics, "what wasn't touched stays as it was");
    }
}
