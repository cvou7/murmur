//! The `[downloads]` section of the config file.

use std::path::PathBuf;

use serde::Deserialize;

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DownloadsConfig {
    pub library_dir: PathBuf,
    pub yt_dlp: String,
    pub ffmpeg: Option<String>,
    pub node: Option<String>,
    /// Expected to belong to a throwaway account. Never logged.
    pub cookies_file: Option<PathBuf>,
    pub max_concurrent: usize,
}

impl Default for DownloadsConfig {
    fn default() -> Self {
        DownloadsConfig {
            // Development builds never default to the real library.
            library_dir: murmur_core::config::dev_dir()
                .map(|d| d.join("library"))
                .unwrap_or_else(|| murmur_core::config::music_dir().join("Murmur")),
            yt_dlp: "yt-dlp".into(),
            ffmpeg: None,
            node: None,
            cookies_file: None,
            max_concurrent: 2,
        }
    }
}

impl std::fmt::Debug for DownloadsConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DownloadsConfig")
            .field("library_dir", &self.library_dir)
            .field("yt_dlp", &self.yt_dlp)
            .field("ffmpeg", &self.ffmpeg)
            .field("node", &self.node)
            .field("cookies_file", &self.cookies_file.as_ref().map(|_| "<set>"))
            .field("max_concurrent", &self.max_concurrent)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_cookies_path() {
        let c = DownloadsConfig {
            cookies_file: Some("C:/secret/cookies.txt".into()),
            ..Default::default()
        };
        let s = format!("{c:?}");
        assert!(!s.contains("secret"));
        assert!(s.contains("<set>"));
    }
}
