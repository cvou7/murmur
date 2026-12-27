//! The secret the desktop app and the backend share.
//!
//! Where a request says it comes from can be faked: a browser extension that
//! may rewrite web requests can pass for the app. So every request also has to
//! carry this key, and the only way to learn it is to read a file on this
//! computer, which a web page or an extension can't do.
//!
//! The backend makes the key the first time it starts and keeps it beside the
//! config file (`config.toml` -> `config.key`); the app reads it from there.
//! It stays the same until the file is deleted, so a backend that restarts
//! while the app is open is still talked to, and pictures the web view has
//! already loaded keep their addresses. It's never logged, and not part of a
//! backup (those hold the database and the config file's text).
//!
//! Pictures, video and event streams can't send a header, so their address
//! has to carry something. That is only the first half of the key: it lets
//! you read, never change anything. The whole key is only ever sent in a
//! header, so an address that gets out doesn't give the app away.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};

/// Hex digits in the whole key (256 bits), and in the half addresses carry.
const LENGTH: usize = 64;
const ADDRESS_LENGTH: usize = LENGTH / 2;

#[derive(Clone)]
pub struct AppKey(Arc<str>);

/// Never prints the key.
impl fmt::Debug for AppKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AppKey(..)")
    }
}

impl AppKey {
    /// Where the key of the backend with this config file is. The desktop app
    /// works out the same path (`app/src-tauri/src/backend.rs`).
    pub fn path_for(config: &Path) -> PathBuf {
        config.with_extension("key")
    }

    /// The key in the file, or a new one written there. Call it only once the
    /// port is taken, so two backends never write it at the same time.
    pub fn load_or_create(path: &Path) -> Result<AppKey> {
        if let Some(key) = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| AppKey::parse(&t))
        {
            only_owner(path);
            return Ok(key);
        }
        let key = AppKey::generate()?;
        key.save(path)
            .with_context(|| format!("saving the app's key to {}", path.display()))?;
        Ok(key)
    }

    pub fn generate() -> Result<AppKey> {
        let mut bytes = [0u8; LENGTH / 2];
        getrandom::fill(&mut bytes)
            .map_err(|e| anyhow::anyhow!("the system gave no random numbers: {e}"))?;
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        Ok(AppKey(hex.into()))
    }

    pub fn parse(text: &str) -> Option<AppKey> {
        let t = text.trim();
        let ok = t.len() == LENGTH && t.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
        ok.then(|| AppKey(t.into()))
    }

    /// The whole key, for the header. May do anything.
    pub fn whole(&self) -> &str {
        &self.0
    }

    /// The half that goes in addresses. May only read.
    pub fn address(&self) -> &str {
        &self.0[..ADDRESS_LENGTH]
    }

    /// Written next to the file and moved over it, so the app never reads
    /// half a key.
    fn save(&self, path: &Path) -> std::io::Result<()> {
        let new = path.with_extension("key.new");
        let _ = std::fs::remove_file(&new);
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            open.mode(0o600);
        }
        let mut file = open.open(&new)?;
        writeln!(file, "{}", self.0)?;
        drop(file);
        std::fs::rename(&new, path)
    }
}

/// Other accounts on this computer can't read it. On Windows the folder
/// (`%APPDATA%`) already keeps them out.
#[cfg(unix)]
fn only_owner(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Err(e) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
        tracing::warn!("couldn't close {} to other accounts: {e}", path.display());
    }
}

#[cfg(not(unix))]
fn only_owner(_path: &Path) {}

/// Compares without stopping at the first difference, so how long it takes
/// says nothing about how much was right.
pub(crate) fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_made_once_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = AppKey::path_for(&dir.path().join("config.toml"));
        assert_eq!(path, dir.path().join("config.key"));
        let first = AppKey::load_or_create(&path).unwrap();
        assert_eq!(first.whole().len(), 64);
        let again = AppKey::load_or_create(&path).unwrap();
        assert_eq!(first.whole(), again.whole());
        // A deleted or damaged file gets a new one.
        std::fs::write(&path, "oops").unwrap();
        let new = AppKey::load_or_create(&path).unwrap();
        assert_ne!(first.whole(), new.whole());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.key");
        let mode = || std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        AppKey::load_or_create(&path).unwrap();
        assert_eq!(mode(), 0o600);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        AppKey::load_or_create(&path).unwrap();
        assert_eq!(mode(), 0o600);
    }

    #[test]
    fn it_never_prints_itself() {
        let key = AppKey::generate().unwrap();
        assert!(!format!("{key:?}").contains(key.address()));
    }
}
