//! Every place in Murmur's code that can write, rename or delete a file is
//! listed here. A new one fails this test until it's added on purpose, with
//! the reason it can't touch the user's music: file changes outside
//! Murmur's own folders go through `murmur_core::files`.

use std::path::{Path, PathBuf};

/// (file, why it's allowed). Paths from the repository root.
const ALLOWED: &[(&str, &str)] = &[
    ("crates/core/src/files.rs", "the gate itself"),
    (
        "crates/core/src/tags.rs",
        "called only by files.rs, on a temporary copy",
    ),
    (
        "crates/core/src/tagedit.rs",
        "the tag editor's writes, called only by files.rs, on a temporary copy",
    ),
    (
        "crates/library/src/lib.rs",
        "import_dropped: a new file in the library's own Dropped folder, create_new so nothing is overwritten (only when the file's path can't be known)",
    ),
    ("crates/core/src/config.rs", "Murmur's own config file, and the one-time rename of its own folders and database after the app rename"),
    (
        "crates/core/src/app_key.rs",
        "Murmur's own key file, beside its config file",
    ),
    ("crates/core/src/db.rs", "the database folder"),
    (
        "crates/core/src/ytdlp_update.rs",
        "Murmur's own copy of yt-dlp, in its data folder",
    ),
    (
        "crates/downloads/src/lib.rs",
        "the downloads work folder in Murmur's data folder",
    ),
    (
        "crates/downloads/src/worker.rs",
        "job files and staging in the work folder; the library only through files::place_new",
    ),
    (
        "crates/lyrics/src/autotime/files.rs",
        "downloaded auto-timing files in Murmur's data folder: writes and removes only its own named files",
    ),
    (
        "crates/lyrics/src/translate/models.rs",
        "downloaded translation models in Murmur's data folder: writes and removes only its own named files",
    ),
    (
        "crates/playback/src/mpv.rs",
        "removes the socket it named for its own mpv in the system's temp folder (not on Windows)",
    ),
    (
        "crates/discord/src/ipc.rs",
        "opens Discord's local named pipe to talk to it; no file is written",
    ),
    (
        "crates/backup/src/store.rs",
        "Murmur's own backups folder beside the database, and the database itself on restore",
    ),
    (
        "crates/videos/src/lib.rs",
        "removes the temporary file it made itself to hear a video's sound (Fetched)",
    ),
    (
        "crates/videos/src/proxy.rs",
        "save: that temporary file, in the system's temp folder, create_new so nothing is overwritten",
    ),
    (
        "crates/subsonic/src/media.rs",
        "songs with no file, fetched for a phone app, in their own phone-streams folder in Murmur's data folder; library files are only opened for reading",
    ),
    (
        "app/src-tauri/src/lib.rs",
        "renames the web view's own storage folder after the app rename; nothing of the user's",
    ),
    (
        "app/src-tauri/src/backend.rs",
        "the backend log in Murmur's data folder",
    ),
    (
        "app/src-tauri/src/shell_log.rs",
        "the window's close log in Murmur's data folder",
    ),
    (
        "app/src-tauri/src/picture.rs",
        "Save image: a PNG to the .png file the user names in the dialog it opens",
    ),
];

const WRITES: &[&str] = &[
    "fs::write",
    "File::create",
    "fs::rename",
    "fs::remove_file",
    "fs::remove_dir",
    "fs::copy",
    "fs::create_dir",
    "OpenOptions",
    "save_to_path",
    "save_to(",
    "set_permissions",
    "hard_link",
    "MoveFileEx",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .to_path_buf()
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if !matches!(name.as_str(), "target" | "tests" | "node_modules" | "gen") {
                sources(&p, out);
            }
        } else if name.ends_with(".rs") {
            out.push(p);
        }
    }
}

#[test]
fn every_file_writer_is_known() {
    let root = root();
    let mut files = Vec::new();
    sources(&root.join("crates"), &mut files);
    sources(&root.join("app/src-tauri/src"), &mut files);
    assert!(files.len() > 20, "found the sources");
    let mut unknown = Vec::new();
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .display()
            .to_string()
            .replace('\\', "/");
        if ALLOWED.iter().any(|(a, _)| *a == rel) || rel.contains("/testing.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        // Unit tests at the bottom write to temporary folders.
        let code = text.split("#[cfg(test)]").next().unwrap_or("");
        for (n, line) in code.lines().enumerate() {
            let l = line.trim_start();
            if l.starts_with("//") {
                continue;
            }
            if WRITES.iter().any(|w| l.contains(w)) {
                unknown.push(format!("{rel}:{}: {}", n + 1, l));
            }
        }
    }
    assert!(
        unknown.is_empty(),
        "file writes outside the known places (use murmur_core::files, or add to ALLOWED with a reason):\n{}",
        unknown.join("\n")
    );
}
