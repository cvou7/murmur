//! The `[search]` section of the config file.

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchConfig {
    /// yt-dlp searches SoundCloud (and YouTube Music when its API fails).
    pub yt_dlp: String,
    /// How many results each source returns.
    pub results: usize,
}

/// Most results a source may return per search.
pub const MAX_RESULTS: usize = 50;

impl Default for SearchConfig {
    fn default() -> Self {
        SearchConfig {
            yt_dlp: "yt-dlp".into(),
            results: 20,
        }
    }
}

impl SearchConfig {
    pub fn results(&self) -> usize {
        self.results.clamp(1, MAX_RESULTS)
    }
}
