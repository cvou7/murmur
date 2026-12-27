//! A short log of the shell's own troubles, in `shell.log` in the app's log
//! folder. The installed app has no console, so without it a window that
//! won't close leaves nothing to look at.
//!
//! It also watches the main loop. Closing, dragging and the window's buttons
//! all wait their turn there, so a loop that has stopped answering makes them
//! do nothing while the page still works.

use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager, Runtime};

/// The log starts over beyond this.
const MAX_BYTES: u64 = 100_000;
const BEAT: Duration = Duration::from_secs(5);
/// Beats in a row without an answer before it is written down. Counted rather
/// than timed, so the computer sleeping isn't mistaken for a stuck loop.
const MISSED: u32 = 4;

pub fn write<R: Runtime>(app: &AppHandle<R>, line: &str) {
    let Ok(dir) = app.path().app_log_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("shell.log");
    let full = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(!full)
        .truncate(full)
        .open(path);
    if let Ok(mut f) = file {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let _ = writeln!(f, "{now} pid {} {line}", std::process::id());
    }
}

pub fn watch_main_loop<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || {
        let answered = Arc::new(AtomicU64::new(0));
        let mut asked = 0;
        let mut missed = 0;
        loop {
            if answered.load(Ordering::Relaxed) == asked {
                if missed >= MISSED {
                    write(&app, "main loop is answering again");
                }
                missed = 0;
                asked += 1;
                let (answered, n) = (answered.clone(), asked);
                if app
                    .run_on_main_thread(move || answered.store(n, Ordering::Relaxed))
                    .is_err()
                {
                    return;
                }
            } else {
                missed += 1;
                if missed == MISSED {
                    write(&app, "main loop has stopped answering");
                }
            }
            std::thread::sleep(BEAT);
        }
    });
}
