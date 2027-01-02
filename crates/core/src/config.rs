//! The config file.
//!
//! One TOML file. The core reads `[server]` and `[modules]`; each module reads
//! its own section (for example `[downloads]`) through [`Config::module_section`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::Deserialize;

/// Written on first start so the user has a commented file to edit.
pub const DEFAULT_CONFIG: &str = r#"# Murmur backend configuration.
# Paths can use forward slashes. Single-quoted strings keep backslashes as is.

[server]
# The server only ever listens on 127.0.0.1. Only the port can change.
port = 8643
# Where the database lives. Leave unset for %LOCALAPPDATA%\Murmur Data.
# data_dir = 'D:/Murmur'
# Extra browser origins allowed to call the API. The Murmur desktop app is
# always allowed. Every request also needs the key in config.key, beside this file.
# The browser extension doesn't belong here: connect it in Settings.
allowed_origins = []

# Turn modules on or off. A module that is off is not loaded at all.
[modules]
downloads = true
playback = true
search = true
playlists = true
# Share a playlist with friends: everybody has a copy, synced directly between the Murmurs.
# Connects to nothing until you share a playlist or join one.
shared = true
library = true
later = true
ratings = true
battle = true
# Finds every artist on a song (features, collaborations) and asks when unsure.
credits = true
# Look up metadata…: checks a song's own site and MusicBrainz when you ask, and changes
# only the details you pick, with Undo. Also Clean up's song details: what's wrong with
# songs' details, with fixes to say yes to. Now and then it looks at whether each song's link
# still works, to mark removed songs; no song is changed on its own.
metadata = true
# Edit tags…: changes the tags inside a song's own file when you press Save. The file as it
# was is copied first (kept 30 days), and Undo puts it back exactly.
tag_editor = true
# Find duplicates: lists copies of the same song (by names, links and, when you ask, sound)
# for you to merge into one, with Undo. Nothing is merged on its own, no file is touched.
duplicates = true
# Brings ratings, play counts, dates and playlists over from MusicBee (only reads).
musicbee = true
# Turns a public YouTube, SoundCloud, Spotify or Apple Music playlist link into a Murmur
# playlist, matched exactly to your library or streams, after a review.
playlist_import = true
# Scrobbles to Last.fm and brings its listening history over. Optional: Murmur keeps its own
# play log either way, and nothing is sent until you connect an account in Settings.
lastfm = true
# Scrobbles to ListenBrainz (free, open) and brings its listening history over. Optional.
listenbrainz = true
# One page per artist across your library, YouTube Music and SoundCloud, with links, other
# names and genres from MusicBrainz (only what's certain).
artists = true
# Lyrics in the Now Playing panel (synced when possible) and lyric search: from your files,
# YouTube Music and LRCLIB, only when they surely belong to the song.
lyrics = true
# Organize files: moves and renames library files into one layout (Artist/Album/01 Title),
# only when you run it, after a preview, never over another file, and with Undo.
organize = true
# Shows the song playing on your Discord profile ("Listening to ..."), while Discord is
# running on this PC. Off until you turn it on in Settings; needs your own application ID.
discord = true
# Lets the Murmur browser extension add songs, artists and albums from YouTube, YouTube
# Music and SoundCloud pages. Nothing can connect until you connect a browser in Settings.
extension = true
# Backs up playlists, ratings, plays, settings and the rest of the app's data every day
# (Settings > Backup), and restores them.
backup = true
# The cover, the background and the waveform answer the music's beats, subtly. One switch
# in Settings; the UI finds the beats from the waveform Murmur already measures.
react = true
# Equalizer, playback speed and your own loudness target. All off until you
# turn them on in Settings.
sound = true
# Highlights: mark the parts of a song you like (Shift+drag on the seek bar); it then
# plays from there. Your files are never touched.
highlights = true
# Playlists made of rules ("in no playlist", "rated 8 or more") that keep themselves up to
# date. Reads ratings, plays and playlists when those modules are on.
autoplaylists = true
# "Watch video" in full screen, for songs with an official music video on YouTube Music.
# A song is looked up only while it's on screen there.
videos = true
# Ctrl+K: find or do anything from the keyboard (songs, playlists, pages, actions).
# Off, Ctrl+K goes to the search box.
palette = true
# Edit layout: move, hide, dock and float the parts of the window, and keep layouts to
# switch between (Settings, Appearance). Off, the window keeps its default layout.
layout = true
# The Stats page and the yearly Wrapped, from your play log and ratings.
stats = true
# Producers, writers and engineers of a song, in Now Playing and Song info: from your files,
# the song's own page and MusicBrainz, only when they surely belong to the song.
song_credits = true
# Artists you might like, mixes built from songs and artists you pick, and new releases by
# artists you have. Needs search.
discovery = true

[downloads]
# Where downloaded songs land: Murmur's own folder, so its files never mix
# with ones it didn't make. Murmur never writes over a file that exists.
library_dir = 'Music/Murmur'
# Tools: a path set here always wins. Otherwise Murmur uses the copy that
# came with the installer, then PATH. 'yt-dlp' means "not set": Murmur's own
# yt-dlp, which it keeps up to date. A yt-dlp path set here is never updated.
yt_dlp = 'yt-dlp'
# ffmpeg, and Node as yt-dlp's JavaScript runtime. Unset: the bundled
# ffmpeg and Deno, or PATH.
# ffmpeg = 'C:/Tools/ffmpeg/bin/ffmpeg.exe'
# node = 'C:/Program Files/nodejs/node.exe'
# Optional cookies file. Use a throwaway account only, never your own.
# Its path is never written to the log.
# cookies_file = 'D:/Murmur/cookies.txt'
# How many songs download at the same time.
max_concurrent = 2

[playback]
# mpv plays everything. 'mpv': the bundled copy, or PATH. A path wins.
mpv = 'mpv'
# yt-dlp, which mpv uses to play YouTube and SoundCloud links without
# downloading them.
yt_dlp = 'yt-dlp'
# ffmpeg draws waveforms and measures loudness. Unset: bundled, or PATH.
# ffmpeg = 'C:/Tools/ffmpeg/bin/ffmpeg.exe'
# node = 'C:/Program Files/nodejs/node.exe'
# Normalize volume between songs: ReplayGain tags when a file has them,
# otherwise Murmur's own measurement. Off unless turned on here or in Settings.
# normalize = true

[search]
# yt-dlp searches SoundCloud, and YouTube Music when its own search fails.
yt_dlp = 'yt-dlp'
# How many results each source shows (at most 50).
results = 20

[playlist_import]
# yt-dlp reads YouTube and SoundCloud playlists.
yt_dlp = 'yt-dlp'

[library]
# Folders whose music Murmur reads into your library, with every folder
# inside them. Files are only read: never changed, moved or deleted.
folders = ['Music']
# Folders inside them to skip, for example ['D:/Music/Samples'].
exclude = []
# Skip files smaller than this many KB (0 reads every file).
min_size_kb = 0
# Notice new, changed and removed files while Murmur runs.
watch = true
"#;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct ServerSection {
    port: Option<u16>,
    data_dir: Option<PathBuf>,
    allowed_origins: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Config {
    /// The file this config was read from.
    pub path: PathBuf,
    pub port: u16,
    pub data_dir: PathBuf,
    pub allowed_origins: Vec<String>,
    /// There was no database yet when the config was read: a new install.
    pub first_run: bool,
    modules: BTreeMap<String, bool>,
    raw: toml::Table,
}

/// A trial build (`npm run build:trial`), for trying an installed Murmur beside
/// the real one: it has folders, a database and a port of its own, takes
/// nothing over from older names and ignores the `MURMUR_*` settings.
pub const TRIAL: bool = option_env!("MURMUR_TRIAL").is_some();

pub const DEFAULT_PORT: u16 = if TRIAL { 8663 } else { 8643 };
/// Development builds use another port, so they never talk to a real backend.
pub const DEV_PORT: u16 = 8653;

/// Development builds (`cargo run`, `npm run tauri dev`) keep their config,
/// database and downloads in `.dev/` at the repository root, so they never
/// touch the real library. Release builds return `None`.
pub fn dev_dir() -> Option<PathBuf> {
    if !cfg!(debug_assertions) {
        return None;
    }
    // crates/core -> repository root.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent()?.parent()?;
    Some(root.join(".dev"))
}

/// The two music paths written in [`DEFAULT_CONFIG`], replaced by real ones
/// when the file is written.
const LIBRARY_DIR_LINE: &str = "library_dir = 'Music/Murmur'";
const FOLDERS_LINE: &str = "folders = ['Music']";

/// Takes out a `normalize = true` that Murmur itself wrote. Up to 1.0 the
/// config file written on first start turned normalizing on, so that line,
/// under the comment it came with, is nobody's choice and the default applies.
/// The file itself is left as it is.
fn drop_written_normalize(raw: &mut toml::Table, text: &str) {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let written = lines.windows(3).any(|w| {
        (w[0] == "# Normalize volume between songs: ReplayGain tags when a file has them,"
            || w[0] == "# Even out loudness between songs: ReplayGain tags when a file has them,")
            && ["Murmur", "Yayue", "Strata"]
                .iter()
                .any(|name| w[1] == format!("# otherwise {name}'s own measurement."))
            && w[2] == "normalize = true"
    });
    if let Some(toml::Value::Table(playback)) = raw.get_mut("playback") {
        if written {
            playback.remove("normalize");
        }
    }
}

/// This person's Music folder (`%USERPROFILE%\Music` on Windows, the XDG
/// music folder on Linux).
pub fn music_dir() -> PathBuf {
    dirs::audio_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Music")))
        .unwrap_or_else(|| PathBuf::from("Music"))
}

/// A path as a TOML string, quoted safely whatever it holds.
fn toml_path(p: &Path) -> String {
    toml::Value::String(p.display().to_string().replace('\\', "/")).to_string()
}

/// The config file written on first start: music in the user's own Music
/// folder.
fn release_config(music: &Path) -> String {
    let (folder, downloads) = if TRIAL {
        // A trial reads only a folder of its own, so trying tag editing or
        // organizing in it can't change real files.
        let own = music.join("Murmur Trial");
        if let Err(e) = std::fs::create_dir_all(&own) {
            tracing::warn!("couldn't make the trial's music folder: {e}");
        }
        (own.clone(), own)
    } else {
        (music.to_path_buf(), music.join("Murmur"))
    };
    DEFAULT_CONFIG
        .replacen(
            LIBRARY_DIR_LINE,
            &format!("library_dir = {}", toml_path(&downloads)),
            1,
        )
        .replacen(
            FOLDERS_LINE,
            &format!("folders = [{}]", toml_path(&folder)),
            1,
        )
        .replacen("port = 8643", &format!("port = {DEFAULT_PORT}"), 1)
}

/// The commented default config for development builds.
fn dev_config(dev: &Path) -> String {
    let p = |sub: &str| dev.join(sub).display().to_string().replace('\\', "/");
    DEFAULT_CONFIG
        .replacen(
            "# Murmur backend configuration.",
            "# Murmur backend configuration for DEVELOPMENT builds.\n# Release builds use %APPDATA%\\Murmur\\config.toml and the real library.",
            1,
        )
        .replacen("port = 8643", &format!("port = {DEV_PORT}"), 1)
        .replacen(
            "# data_dir = 'D:/Murmur'",
            &format!("data_dir = '{}'", p("data")),
            1,
        )
        .replacen(
            LIBRARY_DIR_LINE,
            &format!("library_dir = '{}'", p("library")),
            1,
        )
        .replacen(FOLDERS_LINE, &format!("folders = ['{}']", p("library")), 1)
}

/// Names the app had before Murmur: its folders and database files.
const OLD_FOLDERS: [&str; 2] = ["Strata", "Yayue"];
const OLD_DATABASES: [&str; 2] = ["strata.db", "yayue.db"];

/// `<base>/Murmur`, the app's folder. When only an old folder (`Strata`, or
/// `Yayue`) exists it is renamed, and when that fails it is used as it is.
/// Never copies or deletes anything.
fn carried_over(base: Option<PathBuf>) -> PathBuf {
    let base = base.unwrap_or_else(|| PathBuf::from("."));
    let new = base.join("Murmur");
    if new.exists() {
        return new;
    }
    let Some(old) = OLD_FOLDERS
        .iter()
        .map(|n| base.join(n))
        .find(|o| o.is_dir())
    else {
        return new;
    };
    match std::fs::rename(&old, &new) {
        Ok(()) => {
            tracing::info!(from = %old.display(), to = %new.display(), "moved the app folder to its new name");
            new
        }
        Err(e) => {
            tracing::warn!(old = %old.display(), "couldn't rename the old app folder to Murmur ({e}); using it as it is");
            old
        }
    }
}

/// True when a database, under any of the app's names, is in the folder.
fn has_database(data_dir: &Path) -> bool {
    std::iter::once("murmur.db")
        .chain(OLD_DATABASES)
        .any(|n| data_dir.join(n).is_file())
}

/// Where the database goes. On Windows the installer puts the program in
/// `%LOCALAPPDATA%\Murmur`, so a new install keeps its data beside it, in
/// `Murmur Data`; one that already has a database keeps it where it is.
fn data_folder(base: Option<PathBuf>, trial: bool, windows: bool) -> PathBuf {
    if trial {
        let base = base.unwrap_or_else(|| PathBuf::from("."));
        return base.join(if windows {
            "Murmur Trial Data"
        } else {
            "Murmur Trial"
        });
    }
    let folder = carried_over(base.clone());
    if !windows || has_database(&folder) {
        return folder;
    }
    base.unwrap_or_else(|| PathBuf::from("."))
        .join("Murmur Data")
}

/// Renames an old database and its `-wal` / `-shm` side files to the new
/// name, all or nothing.
fn move_database(old: &Path, new: &Path) -> bool {
    let suffixed = |p: &Path, s: &str| {
        let mut o = p.as_os_str().to_os_string();
        o.push(s);
        PathBuf::from(o)
    };
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    for s in ["", "-wal", "-shm"] {
        let (from, to) = (suffixed(old, s), suffixed(new, s));
        if !from.exists() {
            continue;
        }
        if std::fs::rename(&from, &to).is_err() {
            for (f, t) in done.iter().rev() {
                let _ = std::fs::rename(t, f);
            }
            return false;
        }
        done.push((from, to));
    }
    true
}

/// A setting from the environment: `MURMUR_<name>`, or the old `YAYUE_<name>`
/// or `STRATA_<name>`.
pub fn env_setting(name: &str) -> Option<std::ffi::OsString> {
    if TRIAL {
        return None;
    }
    ["MURMUR", "YAYUE", "STRATA"]
        .iter()
        .find_map(|p| std::env::var_os(format!("{p}_{name}")))
}

impl Config {
    /// Default location: `%APPDATA%\Murmur\config.toml` on Windows, or
    /// `.dev/config.toml` in the repository for development builds.
    pub fn default_path() -> PathBuf {
        if let Some(dev) = dev_dir() {
            return dev.join("config.toml");
        }
        if TRIAL {
            let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
            return base.join("Murmur Trial").join("config.toml");
        }
        carried_over(dirs::config_dir()).join("config.toml")
    }

    fn default_data_dir() -> PathBuf {
        data_folder(dirs::data_local_dir(), TRIAL, cfg!(windows))
    }

    /// Reads the config file, writing the commented default first if there is none.
    pub fn load_or_create(path: &Path) -> Result<Config> {
        let created = !path.exists();
        if created {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .with_context(|| format!("creating {}", parent.display()))?;
            }
            let text = match dev_dir() {
                Some(dev) if path == dev.join("config.toml") => dev_config(&dev),
                _ => release_config(&music_dir()),
            };
            std::fs::write(path, text)
                .with_context(|| format!("writing default config to {}", path.display()))?;
            tracing::info!(path = %path.display(), "wrote default config");
        }
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading config {}", path.display()))?;
        let mut config = Self::parse(path, &text)?;
        config.first_run = !has_database(&config.data_dir);
        Ok(config)
    }

    pub fn parse(path: &Path, text: &str) -> Result<Config> {
        let mut raw: toml::Table =
            toml::from_str(text).with_context(|| format!("parsing config {}", path.display()))?;
        drop_written_normalize(&mut raw, text);
        let server: ServerSection = match raw.get("server") {
            Some(v) => v.clone().try_into().context("in [server]")?,
            None => ServerSection::default(),
        };
        let modules: BTreeMap<String, bool> = match raw.get("modules") {
            Some(v) => v
                .clone()
                .try_into()
                .context("in [modules]: each entry must be `name = true` or `name = false`")?,
            None => BTreeMap::new(),
        };
        Ok(Config {
            path: path.to_path_buf(),
            port: server.port.unwrap_or(DEFAULT_PORT),
            data_dir: server.data_dir.unwrap_or_else(Self::default_data_dir),
            allowed_origins: server.allowed_origins,
            first_run: false,
            modules,
            raw,
        })
    }

    /// Modules are on unless the config turns them off.
    pub fn module_enabled(&self, name: &str) -> bool {
        self.modules.get(name).copied().unwrap_or(true)
    }

    /// The module's own `[name]` section, or its defaults when the section is absent.
    pub fn module_section<T: DeserializeOwned + Default>(&self, name: &str) -> Result<T> {
        match self.raw.get(name) {
            Some(v) => v
                .clone()
                .try_into()
                .with_context(|| format!("in [{name}] of {}", self.path.display())),
            None => Ok(T::default()),
        }
    }

    /// The database file. Before the rename it was `strata.db` (or, in a
    /// short-lived build, `yayue.db`): if only an old one exists it is moved
    /// (with its `-wal` / `-shm` files) to the new name, and if the move fails
    /// the old file keeps being used. Nothing is deleted.
    pub fn database_path(&self) -> PathBuf {
        let new = self.data_dir.join("murmur.db");
        if new.exists() {
            return new;
        }
        for old in OLD_DATABASES.iter().map(|n| self.data_dir.join(n)) {
            if !old.is_file() {
                continue;
            }
            if move_database(&old, &new) {
                return new;
            }
            tracing::warn!(old = %old.display(), "couldn't rename the database to murmur.db; keeping the old name");
            return old;
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_normalize_line_murmur_wrote_is_not_a_choice() {
        let normalize = |text: &str| {
            let c = Config::parse(Path::new("x.toml"), text).unwrap();
            c.raw["playback"].get("normalize").and_then(|v| v.as_bool())
        };
        for (first, name) in [
            ("Normalize volume", "Murmur"),
            ("Even out loudness", "Strata"),
        ] {
            let written = format!(
                "[playback]\r\n# {first} between songs: ReplayGain tags when a file has them,\r\n\
                 # otherwise {name}'s own measurement.\r\nnormalize = true\r\n"
            );
            assert_eq!(normalize(&written), None);
        }
        assert_eq!(normalize("[playback]\nnormalize = true\n"), Some(true));
        assert_eq!(normalize(DEFAULT_CONFIG), None);
    }

    #[test]
    fn default_config_parses() {
        let c = Config::parse(Path::new("x.toml"), DEFAULT_CONFIG).unwrap();
        assert_eq!(c.port, 8643);
        assert!(c.module_enabled("downloads"));
        assert!(c.module_enabled("not-mentioned"));
    }

    fn path_at<'a>(c: &'a Config, section: &str, key: &str) -> &'a toml::Value {
        &c.raw[section][key]
    }

    #[test]
    fn a_new_install_uses_the_persons_music_folder() {
        // A quote and a backslash, as a Windows user name can bring.
        let text = release_config(Path::new("C:\\Users\\O'Brien\\Music"));
        let c = Config::parse(Path::new("x.toml"), &text).unwrap();
        assert_eq!(
            path_at(&c, "downloads", "library_dir").as_str(),
            Some("C:/Users/O'Brien/Music/Murmur")
        );
        assert_eq!(
            path_at(&c, "library", "folders")[0].as_str(),
            Some("C:/Users/O'Brien/Music")
        );
    }

    #[test]
    fn data_stays_out_of_the_folder_the_program_installs_into() {
        let t = tempfile::tempdir().unwrap();
        let base = || Some(t.path().to_path_buf());
        // New on Windows: apart from %LOCALAPPDATA%\Murmur, where the program goes.
        assert_eq!(
            data_folder(base(), false, true),
            t.path().join("Murmur Data")
        );
        assert_eq!(data_folder(base(), false, false), t.path().join("Murmur"));
        // A trial shares nothing with the real app.
        assert_eq!(
            data_folder(base(), true, true),
            t.path().join("Murmur Trial Data")
        );
        // An install that already has its database there keeps it.
        std::fs::create_dir_all(t.path().join("Strata")).unwrap();
        std::fs::write(t.path().join("Strata/strata.db"), b"x").unwrap();
        assert_eq!(
            data_folder(base(), true, true),
            t.path().join("Murmur Trial Data")
        );
        assert!(
            t.path().join("Strata").is_dir(),
            "a trial takes nothing over"
        );
        assert_eq!(data_folder(base(), false, true), t.path().join("Murmur"));
    }

    #[test]
    fn a_first_run_is_one_with_no_database_yet() {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("config.toml");
        let data = t
            .path()
            .join("data")
            .display()
            .to_string()
            .replace('\\', "/");
        std::fs::write(&path, format!("[server]\ndata_dir = '{data}'\n")).unwrap();
        assert!(Config::load_or_create(&path).unwrap().first_run);
        std::fs::create_dir_all(t.path().join("data")).unwrap();
        std::fs::write(t.path().join("data/strata.db"), b"x").unwrap();
        assert!(!Config::load_or_create(&path).unwrap().first_run);
    }

    #[test]
    fn dev_config_stays_out_of_the_real_library() {
        let dev = Path::new("E:/src/murmur/.dev");
        let text = dev_config(dev);
        let c = Config::parse(Path::new("x.toml"), &text).unwrap();
        assert_eq!(c.port, DEV_PORT);
        assert_eq!(c.data_dir, Path::new("E:/src/murmur/.dev/data"));
        let lib = c.raw["downloads"]["library_dir"].as_str().unwrap();
        assert_eq!(lib, "E:/src/murmur/.dev/library");
    }

    #[test]
    fn tests_run_as_a_development_build() {
        let dev = dev_dir().expect("debug build");
        assert!(dev.ends_with(".dev"));
        assert!(dev.parent().unwrap().join("Cargo.toml").is_file());
    }

    #[test]
    fn old_folder_and_database_carry_over() {
        let t = tempfile::tempdir().unwrap();
        let old = t.path().join("Strata");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("strata.db"), b"data").unwrap();
        std::fs::write(old.join("strata.db-wal"), b"wal").unwrap();
        let dir = carried_over(Some(t.path().to_path_buf()));
        assert_eq!(dir, t.path().join("Murmur"));
        assert!(!old.exists());
        let toml = format!(
            "[server]\ndata_dir = '{}'\n",
            dir.display().to_string().replace('\\', "/")
        );
        let c = Config::parse(Path::new("x.toml"), &toml).unwrap();
        let db = c.database_path();
        assert_eq!(db, dir.join("murmur.db"));
        assert_eq!(std::fs::read(&db).unwrap(), b"data");
        assert_eq!(std::fs::read(dir.join("murmur.db-wal")).unwrap(), b"wal");
        assert!(!dir.join("strata.db").exists());
    }

    #[test]
    fn a_yayue_folder_carries_over_too_and_new_names_are_left_alone() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join("Yayue")).unwrap();
        assert_eq!(
            carried_over(Some(t.path().to_path_buf())),
            t.path().join("Murmur")
        );
        assert!(!t.path().join("Yayue").exists());
        std::fs::create_dir_all(t.path().join("Strata")).unwrap();
        assert_eq!(
            carried_over(Some(t.path().to_path_buf())),
            t.path().join("Murmur")
        );
        assert!(
            t.path().join("Strata").is_dir(),
            "an existing Murmur folder wins"
        );
        let f = tempfile::tempdir().unwrap();
        assert_eq!(
            carried_over(Some(f.path().to_path_buf())),
            f.path().join("Murmur")
        );
        assert!(!f.path().join("Strata").exists());
    }

    #[test]
    fn module_can_be_turned_off() {
        let c = Config::parse(Path::new("x.toml"), "[modules]\ndownloads = false\n").unwrap();
        assert!(!c.module_enabled("downloads"));
    }

    #[test]
    fn unknown_server_keys_are_errors() {
        assert!(Config::parse(Path::new("x.toml"), "[server]\nhost = '0.0.0.0'\n").is_err());
    }
}
