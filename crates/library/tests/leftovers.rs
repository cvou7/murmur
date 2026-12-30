//! Leftover files, on made-up files in a temp folder: what's listed and why,
//! and that only listed files are ever touched.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use murmur_core::files::{self, Bin};
use murmur_core::{merge, tracks, Database};
use murmur_library::leftovers::Why;
use murmur_library::{Library, ScanOptions};

/// A tiny WAV: `n` tenths of a second of silence.
fn wav(path: &Path, n: u32) {
    let data = vec![0u8; 1600 * n as usize];
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    for x in [1u16, 1] {
        b.extend_from_slice(&x.to_le_bytes());
    }
    b.extend_from_slice(&8000u32.to_le_bytes());
    b.extend_from_slice(&16000u32.to_le_bytes());
    for x in [2u16, 16] {
        b.extend_from_slice(&x.to_le_bytes());
    }
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(data.len() as u32).to_le_bytes());
    b.extend_from_slice(&data);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b).unwrap();
}

#[derive(Default)]
struct TestBin(Mutex<HashMap<PathBuf, Vec<u8>>>);

impl Bin for TestBin {
    fn recycle(&self, p: &Path) -> Result<(), String> {
        let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
        std::fs::remove_file(p).map_err(|e| e.to_string())?;
        self.0.lock().unwrap().insert(p.into(), bytes);
        Ok(())
    }
    fn put_back(&self, p: &Path) -> Result<bool, String> {
        match self.0.lock().unwrap().remove(p) {
            Some(b) => std::fs::write(p, b)
                .map(|()| true)
                .map_err(|e| e.to_string()),
            None => Ok(false),
        }
    }
}

struct Set {
    dir: tempfile::TempDir,
    db: Arc<Database>,
    lib: Library,
    bin: Arc<TestBin>,
}

impl Set {
    /// A library folder with these songs, scanned.
    fn new(songs: &[&str]) -> Set {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        std::fs::create_dir_all(&music).unwrap();
        for (i, s) in songs.iter().enumerate() {
            wav(&music.join(s), i as u32 + 1);
        }
        let db = Arc::new(Database::open_in_memory().unwrap());
        let bin = Arc::new(TestBin::default());
        let opts = ScanOptions {
            folders: vec![music],
            exclude: vec![dir.path().join("Music/Skipped")],
            ..Default::default()
        };
        let lib = Library::with_options(db.clone(), opts)
            .unwrap()
            .with_bin(bin.clone());
        lib.scan_now();
        Set { dir, db, lib, bin }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join("Music").join(name)
    }
    fn text(&self, name: &str) -> String {
        files::stored_path(&self.path(name))
    }
    fn id(&self, name: &str) -> i64 {
        let want = self.text(name);
        tracks::list(&self.db.conn(), 100)
            .unwrap()
            .into_iter()
            .find(|t| t.file_path.as_deref() == Some(&want))
            .unwrap()
            .id
    }
    fn remove(&self, name: &str) {
        let id = self.id(name);
        tracks::remove_keeping_file(&self.db.conn(), id).unwrap();
    }
    fn listed(&self) -> Vec<(String, Why)> {
        self.lib
            .leftovers()
            .unwrap()
            .into_iter()
            .map(|l| (l.path, l.why))
            .collect()
    }
}

#[test]
fn lists_what_was_left_behind_and_why() {
    let s = Set::new(&["a.wav", "b.wav", "c.wav", "d.wav", "e.wav", "f.wav"]);
    std::fs::write(s.path("cover.jpg"), b"jpg").unwrap();
    wav(&s.path("Skipped/x.wav"), 1);
    assert_eq!(s.listed(), []);

    let (a, b) = (s.id("a.wav"), s.id("b.wav"));
    merge::merge(&s.db.conn(), &[(a, b)]).unwrap();
    s.remove("c.wav");
    // Left out by a Murmur from before it noted why.
    let e = s.id("e.wav");
    tracks::remove_keeping_file(&s.db.conn(), e).unwrap();
    s.db.conn()
        .execute(
            "DELETE FROM left_out_reasons WHERE path_key LIKE '%e.wav'",
            [],
        )
        .unwrap();
    // Swapped for another file of the same length.
    std::fs::copy(s.path("f.wav"), s.path("f2.wav")).unwrap();
    let f = s.id("f.wav");
    s.lib.swap_file(f, &s.text("f2.wav")).unwrap().unwrap();
    // A file that arrived since the last scan.
    wav(&s.path("new.wav"), 9);

    let want = [
        ("b.wav", Why::Merged),
        ("c.wav", Why::Removed),
        ("e.wav", Why::Earlier),
        ("f.wav", Why::Swapped),
        ("new.wav", Why::NotAdded),
    ];
    assert_eq!(s.listed(), want.map(|(n, w)| (s.text(n), w)));
    let list = s.lib.leftovers().unwrap();
    assert_eq!(list[0].song.as_ref().unwrap().id, a);
    assert_eq!(list[3].song.as_ref().unwrap().id, f);
    assert!(list[0].size > 0);
    // Scans still leave the left-out ones alone.
    s.lib.scan_now();
    assert_eq!(s.listed().len(), 4);
}

#[test]
fn a_merge_from_before_reasons_were_kept_is_still_known() {
    let s = Set::new(&["a.wav", "b.wav"]);
    let pair = (s.id("a.wav"), s.id("b.wav"));
    merge::merge(&s.db.conn(), &[pair]).unwrap();
    s.db.conn()
        .execute("DELETE FROM left_out_reasons", [])
        .unwrap();
    assert_eq!(s.listed(), [(s.text("b.wav"), Why::Merged)]);
}

#[test]
fn murmurs_own_download_outside_the_folders_is_listed_but_a_dropped_file_isnt() {
    let s = Set::new(&[]);
    let (mine, theirs) = (
        s.dir.path().join("Own/m.wav"),
        s.dir.path().join("Desk/t.wav"),
    );
    for p in [&mine, &theirs] {
        wav(p, 3);
        let id = murmur_library::scan::add_file(&s.db, p).unwrap();
        tracks::remove_keeping_file(&s.db.conn(), id).unwrap();
    }
    files::record_made(&s.db.conn(), &mine).unwrap();
    assert_eq!(s.listed(), [(files::stored_path(&mine), Why::Removed)]);
}

#[test]
fn deletes_only_listed_files_and_undo_brings_them_back() {
    let s = Set::new(&["a.wav", "b.wav"]);
    let outside = s.dir.path().join("private.txt");
    std::fs::write(&outside, b"mine").unwrap();
    s.remove("b.wav");
    let was = std::fs::read(s.path("b.wav")).unwrap();

    let ask = [
        s.text("b.wav"),
        s.text("a.wav"),
        files::stored_path(&outside),
        s.text("../private.txt"),
    ];
    let r = s.lib.delete_leftovers(&ask).unwrap();
    assert_eq!((r.deleted, r.failed.len()), (1, 3));
    assert!(!s.path("b.wav").exists());
    assert!(s.path("a.wav").exists() && outside.exists());
    assert_eq!(s.bin.0.lock().unwrap().len(), 1);
    assert_eq!(s.listed(), []);

    assert_eq!(s.lib.undo_delete(r.undo.unwrap()), Some((1, 0)));
    assert_eq!(std::fs::read(s.path("b.wav")).unwrap(), was);
    assert_eq!(s.listed(), [(s.text("b.wav"), Why::Removed)]);
    // Once only, and a scan doesn't make it a song again.
    assert_eq!(s.lib.undo_delete(r.undo.unwrap()), None);
    assert_eq!(s.lib.scan_now().added, 0);
}

#[test]
fn added_back_its_a_song_again() {
    let s = Set::new(&["a.wav"]);
    s.remove("a.wav");
    s.lib.leave_leftovers(&[s.text("a.wav")], true).unwrap();
    let r = s.lib.add_leftovers(&[s.text("a.wav")]).unwrap();
    assert_eq!(r.track_ids, [s.id("a.wav")]);
    assert_eq!(s.listed(), []);
    // Taken out once more, it's asked about again.
    s.remove("a.wav");
    assert!(!s.lib.leftovers().unwrap()[0].kept);
}

#[test]
fn left_alone_it_stays_set_aside() {
    let s = Set::new(&["a.wav"]);
    s.remove("a.wav");
    let a = [s.text("a.wav")];
    assert_eq!(s.lib.leave_leftovers(&a, true), Ok(1));
    assert!(s.lib.leftovers().unwrap()[0].kept);
    assert_eq!(s.lib.leave_leftovers(&a, false), Ok(1));
    assert!(!s.lib.leftovers().unwrap()[0].kept);
    assert!(s.path("a.wav").exists());
}
