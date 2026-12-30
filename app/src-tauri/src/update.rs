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
//! Nothing is installed until the user presses Install. A check or an install
//! that fails is written to `shell.log`.

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{Manager, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::backend::{Backend, TRIAL};
use crate::shell_log;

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
        // The update opens Murmur again with the arguments it started with; a
        // window that was asked to start minimized should come back to view.
        .installer_args([crate::startup::SHOW])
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

/// Writes a failure down on its way to the page.
fn logged(app: &tauri::AppHandle, why: String) -> String {
    shell_log::write(app, &why);
    why
}

/// The newer version's number, or nothing when this is the latest.
#[tauri::command]
pub async fn update_check(app: tauri::AppHandle) -> Result<Option<String>, String> {
    match newer(&app).await {
        Ok(update) => Ok(update.map(|u| u.version)),
        Err(why) => Err(logged(&app, why)),
    }
}

/// How much of the installer has arrived.
#[derive(Clone, Serialize)]
pub struct Progress {
    downloaded: u64,
    /// Not every server says how big the file is.
    total: Option<u64>,
    /// All of it is here; the installer is next.
    done: bool,
}

/// Whether there is anything new to show: a whole percent more, or a whole
/// megabyte more when the size isn't known.
fn step(downloaded: u64, total: Option<u64>) -> u64 {
    match total {
        Some(total) if total > 0 => downloaded.saturating_mul(100) / total,
        _ => downloaded / 1_000_000,
    }
}

/// Downloads the newer version, checks its signature, installs it and opens
/// Murmur again.
#[tauri::command]
pub async fn update_install(
    app: tauri::AppHandle,
    on_progress: Channel<Progress>,
) -> Result<(), String> {
    let Some(update) = newer(&app).await.map_err(|why| logged(&app, why))? else {
        return Err("Murmur is already up to date.".into());
    };
    let (mut downloaded, mut size, mut shown) = (0u64, None, None);
    let finished = on_progress.clone();
    update
        .download_and_install(
            |chunk, total| {
                downloaded += chunk as u64;
                size = total;
                let now = step(downloaded, total);
                if shown != Some(now) {
                    shown = Some(now);
                    // A page that's gone misses it; the update carries on.
                    let _ = on_progress.send(Progress {
                        downloaded,
                        total,
                        done: false,
                    });
                }
            },
            move || {
                let _ = finished.send(Progress {
                    downloaded: 0,
                    total: None,
                    done: true,
                });
            },
        )
        .await
        .map_err(|e| logged(&app, format!("Couldn't install the update: {e}")))?;
    // Windows has already exited into the installer by now.
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::{source, step};

    #[test]
    fn progress_moves_by_percent_or_by_megabyte() {
        assert_eq!(step(0, Some(200)), 0);
        assert_eq!(step(99, Some(200)), 49);
        assert_eq!(step(200, Some(200)), 100);
        assert_eq!(step(2_500_000, None), 2);
        assert_eq!(step(2_500_000, Some(0)), 2);
    }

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
