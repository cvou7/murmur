//! How the user wants playback to sound. The `sound` module decides, the
//! `playback` module applies it; neither knows the other. With the sound
//! module off nothing is ever published, so the defaults stand and playback
//! is left exactly as it is without it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tokio::sync::watch;

/// The equalizer's bands, in Hz, an octave apart.
pub const EQ_BANDS: [f64; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

/// ReplayGain 2's reference level, in LUFS: the usual loudness target.
pub const DEFAULT_TARGET_LUFS: f64 = -18.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    /// Each band's gain in dB; `None` is the equalizer switched off.
    pub eq: Option<[f64; 10]>,
    /// 1.0 is normal speed.
    pub speed: f64,
    /// Faster or slower without the voice going up or down.
    pub keep_pitch: bool,
    /// Loudness normalization; `None` follows the config file.
    pub normalize: Option<bool>,
    /// The loudness normalization aims for.
    pub target_lufs: f64,
    /// Seconds one song fades into the next; 0 is off.
    pub crossfade: f64,
}

impl Default for Sound {
    fn default() -> Self {
        Sound {
            eq: None,
            speed: 1.0,
            keep_pitch: false,
            normalize: None,
            target_lufs: DEFAULT_TARGET_LUFS,
            crossfade: 0.0,
        }
    }
}

/// The latest [`Sound`], for whoever plays.
#[derive(Clone)]
pub struct SoundBus {
    tx: Arc<watch::Sender<Sound>>,
    /// What the config file says about normalization, told by the player so
    /// the settings can show it.
    config_normalize: Arc<AtomicBool>,
}

impl Default for SoundBus {
    fn default() -> Self {
        SoundBus {
            tx: Arc::new(watch::Sender::new(Sound::default())),
            config_normalize: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl SoundBus {
    pub fn publish(&self, sound: Sound) {
        self.tx.send_if_modified(|s| {
            let changed = *s != sound;
            *s = sound;
            changed
        });
    }

    pub fn current(&self) -> Sound {
        self.tx.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<Sound> {
        self.tx.subscribe()
    }

    pub fn set_config_normalize(&self, on: bool) {
        self.config_normalize.store(on, Ordering::Relaxed);
    }

    pub fn config_normalize(&self) -> bool {
        self.config_normalize.load(Ordering::Relaxed)
    }
}
