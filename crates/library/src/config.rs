//! The `[library]` section of the config file.

use std::path::PathBuf;

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LibraryConfig {
    /// Folders whose music files are read into the library, with every
    /// folder inside them.
    pub folders: Vec<PathBuf>,
    /// Folders inside them that are skipped.
    pub exclude: Vec<PathBuf>,
    /// Files smaller than this many KB are skipped (MusicBee's "ignore
    /// tracks less than"). 0 reads every file.
    pub min_size_kb: u64,
    /// Watch the folders while Murmur runs, so new, changed and removed
    /// files show up without a rescan.
    pub watch: bool,
}

impl Default for LibraryConfig {
    fn default() -> Self {
        LibraryConfig {
            // Development builds never read the real library.
            folders: vec![murmur_core::config::dev_dir()
                .map(|d| d.join("library"))
                .unwrap_or_else(murmur_core::config::music_dir)],
            exclude: Vec::new(),
            min_size_kb: 0,
            watch: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_builds_stay_out_of_the_real_library() {
        let c = LibraryConfig::default();
        assert!(c.folders[0].ends_with(".dev/library") || c.folders[0].ends_with(".dev\\library"));
    }
}
