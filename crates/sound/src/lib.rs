//! Sound module: a 10-band equalizer, playback speed and the
//! user's own loudness target.
//!
//! It only keeps the choices and publishes them on the core's
//! [`SoundBus`]; the playback module turns them into mpv settings. Everything
//! is off until the user turns it on. Depends only on `murmur-core`.

mod routes;

use std::sync::{Arc, Mutex};

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::sound::{Sound as Wanted, SoundBus, DEFAULT_TARGET_LUFS};
use murmur_core::{settings, CoreContext, Database, Module};
use serde::{Deserialize, Serialize};

pub const NAME: &str = "sound";

const KEY: &str = "sound.settings";

/// How far a band goes either way, in dB.
pub const MAX_GAIN_DB: f64 = 12.0;
pub const SPEED_RANGE: (f64, f64) = (0.5, 2.0);
/// Quieter than -23 (broadcast level) or louder than -9 is no help.
pub const TARGET_RANGE: (f64, f64) = (-23.0, -9.0);
/// Seconds.
pub const CROSSFADE_RANGE: (f64, f64) = (1.0, 12.0);

/// What's saved: the user's choices, including the bands while the
/// equalizer is off.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub eq_on: bool,
    pub eq: [f64; 10],
    pub speed: f64,
    pub keep_pitch: bool,
    /// The user set `keep_pitch` themselves. 1.0 saved it (on, its default
    /// then) along with any other choice, so a saved "on" without this is
    /// nobody's choice.
    pub pitch_chosen: bool,
    /// Even out loudness; `None` follows the config file.
    pub normalize: Option<bool>,
    pub target_lufs: f64,
    /// Fade each song into the next, over `crossfade_secs`.
    pub crossfade: bool,
    pub crossfade_secs: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            eq_on: false,
            eq: [0.0; 10],
            speed: 1.0,
            keep_pitch: false,
            pitch_chosen: false,
            normalize: None,
            target_lufs: DEFAULT_TARGET_LUFS,
            crossfade: false,
            crossfade_secs: 4.0,
        }
    }
}

/// What a `PUT` may change; anything left out stays.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub eq_on: Option<bool>,
    pub eq: Option<[f64; 10]>,
    pub speed: Option<f64>,
    pub keep_pitch: Option<bool>,
    pub normalize: Option<bool>,
    pub target_lufs: Option<f64>,
    pub crossfade: Option<bool>,
    pub crossfade_secs: Option<f64>,
}

/// `value` within `range`, or `fallback` when it isn't a number.
fn within(value: f64, range: (f64, f64), fallback: f64) -> f64 {
    if value.is_finite() {
        value.clamp(range.0, range.1)
    } else {
        fallback
    }
}

impl Settings {
    fn tidy(mut self) -> Settings {
        for g in &mut self.eq {
            *g = within(*g, (-MAX_GAIN_DB, MAX_GAIN_DB), 0.0);
        }
        self.speed = (within(self.speed, SPEED_RANGE, 1.0) * 100.0).round() / 100.0;
        self.target_lufs = within(self.target_lufs, TARGET_RANGE, DEFAULT_TARGET_LUFS).round();
        self.crossfade_secs = within(self.crossfade_secs, CROSSFADE_RANGE, 4.0).round();
        self.keep_pitch &= self.pitch_chosen;
        self
    }
}

#[derive(Clone)]
pub struct Sound {
    db: Arc<Database>,
    bus: SoundBus,
    /// A slower speed while the user times lyrics. Never saved.
    practice: Arc<Mutex<Option<f64>>>,
}

impl Sound {
    pub fn start(ctx: &CoreContext) -> Sound {
        Self::start_with(ctx.db.clone(), ctx.sound.clone())
    }

    pub fn start_with(db: Arc<Database>, bus: SoundBus) -> Sound {
        let s = Sound {
            db,
            bus,
            practice: Arc::default(),
        };
        s.publish(&s.settings());
        s
    }

    pub fn settings(&self) -> Settings {
        settings::get::<Settings>(&self.db.conn(), KEY)
            .ok()
            .flatten()
            .unwrap_or_default()
            .tidy()
    }

    /// Whether loudness is evened out now.
    pub fn normalizing(&self, s: &Settings) -> bool {
        s.normalize.unwrap_or_else(|| self.bus.config_normalize())
    }

    pub fn update(&self, c: Change) -> rusqlite::Result<Settings> {
        let mut s = self.settings();
        s.eq_on = c.eq_on.unwrap_or(s.eq_on);
        s.eq = c.eq.unwrap_or(s.eq);
        s.speed = c.speed.unwrap_or(s.speed);
        s.keep_pitch = c.keep_pitch.unwrap_or(s.keep_pitch);
        s.pitch_chosen |= c.keep_pitch.is_some();
        s.normalize = c.normalize.or(s.normalize);
        s.target_lufs = c.target_lufs.unwrap_or(s.target_lufs);
        s.crossfade = c.crossfade.unwrap_or(s.crossfade);
        s.crossfade_secs = c.crossfade_secs.unwrap_or(s.crossfade_secs);
        let s = s.tidy();
        settings::set(&self.db.conn(), KEY, &s)?;
        self.publish(&s);
        Ok(s)
    }

    /// Plays at this speed, pitch kept, until called with `None`.
    pub fn practice(&self, speed: Option<f64>) {
        *self.practice.lock().unwrap_or_else(|e| e.into_inner()) =
            speed.map(|v| within(v, SPEED_RANGE, 1.0));
        self.publish(&self.settings());
    }

    fn publish(&self, s: &Settings) {
        let practice = *self.practice.lock().unwrap_or_else(|e| e.into_inner());
        self.bus.publish(Wanted {
            eq: s.eq_on.then_some(s.eq),
            speed: practice.unwrap_or(s.speed),
            keep_pitch: practice.is_some() || s.keep_pitch,
            normalize: s.normalize,
            target_lufs: s.target_lufs,
            // Not while timing lyrics: that song is to be heard on its own.
            crossfade: if s.crossfade && practice.is_none() {
                s.crossfade_secs
            } else {
                0.0
            },
        });
    }
}

impl Module for Sound {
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
                details: serde_json::json!({ "eq": self.settings().eq_on }),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound() -> (Sound, SoundBus) {
        let bus = SoundBus::default();
        let db = Arc::new(Database::open_in_memory().unwrap());
        db.migrate("core", settings::MIGRATIONS).ok();
        (Sound::start_with(db, bus.clone()), bus)
    }

    #[test]
    fn everything_is_off_until_turned_on() {
        let (s, bus) = sound();
        assert_eq!(s.settings(), Settings::default());
        assert_eq!(bus.current(), Wanted::default());
    }

    #[test]
    fn choices_are_published_and_kept_within_limits() {
        let (s, bus) = sound();
        let mut eq = [0.0; 10];
        eq[0] = 99.0;
        s.update(Change {
            eq: Some(eq),
            speed: Some(9.0),
            target_lufs: Some(-2.0),
            ..Default::default()
        })
        .unwrap();
        // The bands are kept while the equalizer is off, but not applied.
        assert_eq!(bus.current().eq, None);
        s.update(Change {
            eq_on: Some(true),
            ..Default::default()
        })
        .unwrap();
        let now = bus.current();
        assert_eq!(now.eq.map(|e| e[0]), Some(MAX_GAIN_DB));
        assert_eq!((now.speed, now.target_lufs), (2.0, -9.0));
        assert_eq!(now.normalize, None, "not chosen: the config file decides");
    }

    #[test]
    fn crossfade_is_off_until_on_and_off_while_timing_lyrics() {
        let (s, bus) = sound();
        s.update(Change {
            crossfade_secs: Some(99.0),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(bus.current().crossfade, 0.0);
        s.update(Change {
            crossfade: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(bus.current().crossfade, 12.0);
        s.practice(Some(1.0));
        assert_eq!(bus.current().crossfade, 0.0);
    }

    /// What 1.0 saved after a change to something else: `keep_pitch` on,
    /// though nobody chose it.
    #[test]
    fn a_pitch_setting_nobody_chose_takes_the_new_default() {
        let (s, bus) = sound();
        let old = serde_json::json!({ "speed": 1.5, "keep_pitch": true, "normalize": true });
        settings::set(&s.db.conn(), KEY, &old).unwrap();
        assert!(!s.settings().keep_pitch);
        assert_eq!(s.settings().normalize, Some(true), "that one was chosen");
        let choose = |on| Change {
            keep_pitch: Some(on),
            ..Default::default()
        };
        s.update(choose(true)).unwrap();
        s.update(Change::default()).unwrap();
        assert!(s.settings().keep_pitch && bus.current().keep_pitch);
        s.update(choose(false)).unwrap();
        assert!(!s.settings().keep_pitch);
    }

    #[test]
    fn practice_speed_keeps_the_pitch_and_is_not_saved() {
        let (s, bus) = sound();
        s.update(Change {
            speed: Some(1.5),
            keep_pitch: Some(false),
            ..Default::default()
        })
        .unwrap();
        s.practice(Some(0.5));
        assert_eq!((bus.current().speed, bus.current().keep_pitch), (0.5, true));
        assert_eq!(s.settings().speed, 1.5);
        s.practice(None);
        assert_eq!(
            (bus.current().speed, bus.current().keep_pitch),
            (1.5, false)
        );
    }
}
