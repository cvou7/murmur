//! Watching the library folders while Murmur runs. Only notices changes: the
//! scan that follows does the reading (and only reading).

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use notify::{RecursiveMode, Watcher as _};

/// Changes are gathered this long before one scan runs.
const SETTLE: Duration = Duration::from_secs(3);

pub struct Watcher {
    _inner: notify::RecommendedWatcher,
}

impl Watcher {
    pub fn start(
        folders: &[PathBuf],
        on_change: impl Fn() + Send + 'static,
    ) -> notify::Result<Watcher> {
        let (tx, rx) = mpsc::channel::<()>();
        let mut w = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
            if let Ok(ev) = ev {
                if !ev.kind.is_access() {
                    let _ = tx.send(());
                }
            }
        })?;
        for f in folders {
            if let Err(e) = w.watch(f, RecursiveMode::Recursive) {
                tracing::warn!(folder = %f.display(), "not watched: {e}");
            }
        }
        std::thread::spawn(move || {
            while rx.recv().is_ok() {
                // Let a burst (a folder copied in) settle into one scan.
                while rx.recv_timeout(SETTLE).is_ok() {}
                on_change();
            }
        });
        Ok(Watcher { _inner: w })
    }
}
