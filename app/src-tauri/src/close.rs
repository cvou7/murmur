//! A close request always closes the window.
//!
//! The page asks to hear about it first, to pause the music (see
//! `Shell.svelte`), and Tauri then leaves the closing to the page. A page that
//! can't answer would keep the window open for good: one that was reloaded and
//! hasn't got as far as listening again, one that has stopped or hung, or one
//! the system has put to sleep. So the app closes the window itself if the page
//! hasn't done it shortly after being asked.

use std::time::Duration;

use tauri::{Manager, Window, WindowEvent};

use crate::shell_log;

/// Longer than the page's own limit on pausing (0.8 s).
const PAGE_PATIENCE: Duration = Duration::from_secs(2);

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { .. } = event {
        let window = window.clone();
        std::thread::spawn(move || {
            let app = window.app_handle();
            shell_log::write(app, "close requested");
            std::thread::sleep(PAGE_PATIENCE);
            // Already gone when the page answered; this then does nothing.
            if let Err(e) = window.destroy() {
                shell_log::write(app, &format!("closing the window failed: {e}"));
            }
            std::thread::sleep(PAGE_PATIENCE);
            if app.get_webview_window(window.label()).is_some() {
                shell_log::write(app, "the window is still there after being closed");
            }
        });
    }
}
