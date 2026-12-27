//! Windows media keys and the media overlay (System Media Transport
//! Controls). The UI tells the shell what's playing; key presses and overlay
//! buttons go back to the UI as `media-control` events, and the UI sends the
//! matching command to the backend, which owns playback.

use std::sync::Mutex;
use std::time::Duration;

use serde::Deserialize;
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, PlatformConfig};
use tauri::{Emitter, Manager};

#[derive(Default)]
pub struct Media(Mutex<Option<MediaControls>>);

#[derive(Debug, Deserialize)]
pub struct MediaInfo {
    title: Option<String>,
    artist: Option<String>,
    cover: Option<String>,
    duration: Option<f64>,
    playing: bool,
    active: bool,
}

/// Registers with the system. Without it (an unsupported system) the app
/// works the same, just without media keys.
pub fn setup(app: &tauri::App) {
    let Some(hwnd) = window_handle(app) else {
        return;
    };
    let config = PlatformConfig {
        dbus_name: "app.murmur.desktop",
        display_name: "Murmur",
        hwnd,
    };
    let mut controls = match MediaControls::new(config) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("media keys unavailable: {e:?}");
            return;
        }
    };
    let handle = app.handle().clone();
    let attached = controls.attach(move |event| {
        let action = match event {
            MediaControlEvent::Play => "play",
            MediaControlEvent::Pause => "pause",
            MediaControlEvent::Toggle => "toggle",
            MediaControlEvent::Next => "next",
            MediaControlEvent::Previous => "previous",
            MediaControlEvent::Stop => "stop",
            _ => return,
        };
        let _ = handle.emit("media-control", action);
    });
    if let Err(e) = attached {
        eprintln!("media keys unavailable: {e:?}");
        return;
    }
    *app.state::<Media>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(controls);
}

#[cfg(windows)]
fn window_handle(app: &tauri::App) -> Option<Option<*mut std::ffi::c_void>> {
    let window = app.get_webview_window("main")?;
    let hwnd = window.hwnd().ok()?;
    Some(Some(hwnd.0))
}

#[cfg(not(windows))]
fn window_handle(_app: &tauri::App) -> Option<Option<*mut std::ffi::c_void>> {
    Some(None)
}

/// What's playing, from the UI.
#[tauri::command]
pub fn media_update(state: tauri::State<'_, Media>, info: MediaInfo) -> Result<(), String> {
    let mut guard = state.0.lock().unwrap_or_else(|e| e.into_inner());
    let Some(controls) = guard.as_mut() else {
        return Ok(());
    };
    if !info.active {
        return controls
            .set_playback(MediaPlayback::Stopped)
            .map_err(|e| format!("{e:?}"));
    }
    controls
        .set_metadata(MediaMetadata {
            title: info.title.as_deref(),
            artist: info.artist.as_deref(),
            album: None,
            cover_url: info.cover.as_deref(),
            duration: info
                .duration
                .filter(|d| d.is_finite() && *d > 0.0)
                .map(Duration::from_secs_f64),
        })
        .map_err(|e| format!("{e:?}"))?;
    let playback = if info.playing {
        MediaPlayback::Playing { progress: None }
    } else {
        MediaPlayback::Paused { progress: None }
    };
    controls
        .set_playback(playback)
        .map_err(|e| format!("{e:?}"))
}
