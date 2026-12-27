//! Updating the app from inside it.
//!
//! An update is downloaded from the address built into the app and installed
//! only if it was signed with the user's private key; this build holds the
//! public half, taken from the environment when the installer is built:
//!
//! - `MURMUR_UPDATE_PUBKEY`: the public key from `tauri signer generate`.
//! - `MURMUR_UPDATE_URL`: where `latest.json` is served, if not the public
//!   releases of the Murmur repository.
//!
//! A build without a key (every build until one is made) never looks for
//! updates and shows nothing about them, and neither does a trial build.
//! Nothing is installed until the user presses Install.

use serde::Serialize;
use tauri::{Manager, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::backend::{Backend, TRIAL};

const RELEASES: &str = "https://github.com/cvou7/murmur/releases/latest/download/latest.json";
const URL: &str = match option_env!("MURMUR_UPDATE_URL") {
    Some(url) => url,
    None => RELEASES,
};
// A trial never updates: the update would be the real Murmur.
const PUBKEY: Option<&str> = if TRIAL {
    None
} else {
    option_env!("MURMUR_UPDATE_PUBKEY")
};

/// The address and key, when this build has both.
fn source(url: Option<&str>, pubkey: Option<&str>) -> Option<(Url, String)> {
    let url = Url::parse(url?.trim()).ok()?;
    let pubkey = pubkey?.trim();
    (url.scheme() == "https" && !pubkey.is_empty()).then(|| (url, pubkey.to_string()))
}

#[derive(Serialize)]
pub struct AppInfo {
    version: String,
    updates: bool,
}

#[tauri::command]
pub fn app_info(app: tauri::AppHandle) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        updates: source(Some(URL), PUBKEY).is_some(),
    }
}

async fn newer(app: &tauri::AppHandle) -> Result<Option<Update>, String> {
    let Some((url, pubkey)) = source(Some(URL), PUBKEY) else {
        return Ok(None);
    };
    let handle = app.clone();
    app.updater_builder()
        .pubkey(pubkey)
        .endpoints(vec![url])
        .map_err(|e| e.to_string())?
        // The installer replaces the backend's file, so it has to be closed
        // (which also stops the music) before the app exits to install.
        .on_before_exit(move || handle.state::<Backend>().stop())
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| format!("Couldn't check for updates: {e}"))
}

/// The newer version's number, or nothing when this is the latest.
#[tauri::command]
pub async fn update_check(app: tauri::AppHandle) -> Result<Option<String>, String> {
    Ok(newer(&app).await?.map(|u| u.version))
}

/// Downloads the newer version, checks its signature, installs it and opens
/// Murmur again.
#[tauri::command]
pub async fn update_install(app: tauri::AppHandle) -> Result<(), String> {
    let Some(update) = newer(&app).await? else {
        return Err("Murmur is already up to date.".into());
    };
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| format!("Couldn't install the update: {e}"))?;
    // Windows has already exited into the installer by now.
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::source;

    #[test]
    fn updates_need_a_key_and_an_https_address() {
        let url = "https://example.com/latest.json";
        assert!(source(Some(url), Some("key")).is_some());
        assert!(source(None, Some("key")).is_none());
        assert!(source(Some(url), None).is_none());
        assert!(source(Some(url), Some("  ")).is_none());
        assert!(source(Some("http://example.com/latest.json"), Some("key")).is_none());
    }
}
