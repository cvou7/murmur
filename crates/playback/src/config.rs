//! The `[playback]` section of the config file.

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlaybackConfig {
    /// mpv: a path, or `mpv` for the bundled copy or PATH.
    pub mpv: String,
    /// yt-dlp, which mpv uses to open stream links and Murmur uses to read
    /// a stream's title and artist.
    pub yt_dlp: String,
    /// ffmpeg, for waveforms and loudness. Unset: bundled, or PATH.
    pub ffmpeg: Option<String>,
    /// Node, yt-dlp's JavaScript runtime for YouTube. Unset: the bundled
    /// Deno, or Node or Deno on PATH.
    pub node: Option<String>,
    /// Loudness normalization: ReplayGain tags when a file has them,
    /// otherwise Murmur's own measurement (streams use mpv's loudnorm filter).
    /// Off unless turned on here or in Settings.
    pub normalize: bool,
    /// mpv's audio output (`--ao`). Unset: mpv's default. Tests use `null`.
    pub audio_output: Option<String>,
}

impl Default for PlaybackConfig {
    fn default() -> Self {
        PlaybackConfig {
            mpv: "mpv".into(),
            yt_dlp: "yt-dlp".into(),
            ffmpeg: None,
            node: None,
            normalize: false,
            audio_output: None,
        }
    }
}
