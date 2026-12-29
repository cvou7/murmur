//! The library scan against real (tiny) audio files in a temp folder.

use std::path::Path;
use std::sync::Arc;

use lofty::config::WriteOptions;
use lofty::prelude::*;
use lofty::tag::{ItemKey, Tag, TagType};
use murmur_core::tracks::{self, NewTrack};
use murmur_core::Database;
use murmur_library::Library;

/// A tiny valid WAV file: 3 s of silence at 8 kHz.
fn write_wav(path: &Path) {
    let samples = 8000u32 * 3;
    let data_len = samples * 2;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&8000u32.to_le_bytes());
    b.extend_from_slice(&16000u32.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(b.len() + data_len as usize, 0);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b).unwrap();
}

fn tag(path: &Path, title: &str, artist: &str, comment: Option<&str>) {
    let mut t = Tag::new(TagType::Id3v2);
    t.insert_text(ItemKey::TrackTitle, title.into());
    t.insert_text(ItemKey::TrackArtist, artist.into());
    if let Some(c) = comment {
        t.insert_text(ItemKey::Comment, c.into());
    }
    t.save_to_path(path, WriteOptions::default()).unwrap();
}

fn fingerprint(dir: &Path) -> Vec<(String, Vec<u8>, std::time::SystemTime)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let m = std::fs::metadata(&p).unwrap().modified().unwrap();
                out.push((p.display().to_string(), std::fs::read(&p).unwrap(), m));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn scan_reads_songs_links_and_lengths_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    let rap = music.join("Rap");
    write_wav(&rap.join("a.wav"));
    tag(&rap.join("a.wav"), "Song A", "Artist; Guest", None);
    write_wav(&music.join("Rock").join("Deep").join("b.wav"));
    tag(
        &music.join("Rock").join("Deep").join("b.wav"),
        "Song B",
        "Band",
        Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
    );
    write_wav(&music.join("no tags.wav"));
    std::fs::write(music.join("broken.mp3"), b"not audio").unwrap();
    std::fs::write(music.join("cover.jpg"), b"jpg").unwrap();
    write_wav(&music.join("Downloads").join("murmur.wav"));

    let db = Arc::new(Database::open_in_memory().unwrap());
    // A Murmur download, stored with other slashes and case.
    let murmur_file = music.join("Downloads").join("murmur.wav");
    tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some("aaaaaaaaaaa".into()),
            title: "Downloaded".into(),
            file_path: Some(
                murmur_file
                    .display()
                    .to_string()
                    .replace('\\', "/")
                    .to_uppercase(),
            ),
            ..Default::default()
        },
    )
    .unwrap();
    // A streaming entry for the song whose link is in b.wav.
    let (streaming, _) = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some("dQw4w9WgXcQ".into()),
            source_url: Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ".into()),
            title: "Streaming B".into(),
            ..Default::default()
        },
    )
    .unwrap();

    let before = fingerprint(&music);
    let missing = dir.path().join("Nope");
    let lib = Library::new(db.clone(), vec![music.clone(), missing.clone()]);
    let r = lib.scan_now();
    assert_eq!(fingerprint(&music), before, "the scan never writes");
    assert_eq!(r.found, 5, "{r:?}");
    // a, no tags, broken: new songs. b: the streaming entry got its file.
    assert_eq!(r.added, 4, "{r:?}");
    assert_eq!(r.unreadable, 1);
    assert_eq!(r.missing_folders, vec![missing.display().to_string()]);

    let all = tracks::list(&db.conn(), 100).unwrap();
    assert_eq!(all.len(), 5);
    let a = all.iter().find(|t| t.title == "Song A").unwrap();
    assert_eq!(a.source, "local");
    assert_eq!(a.artist.as_deref(), Some("Artist, Guest"));
    assert!((a.duration.unwrap() - 3.0).abs() < 0.1);
    assert_eq!(a.format.as_deref(), Some("wav"));
    assert!(all.iter().any(|t| t.title == "no tags"));
    assert!(all.iter().any(|t| t.title == "broken"));
    let b = tracks::get(&db.conn(), streaming.id).unwrap().unwrap();
    assert!(b.file_path.as_deref().unwrap().ends_with("b.wav"));
    assert_eq!(b.title, "Streaming B", "what the user saw stays");

    // A rescan reads only new files.
    write_wav(&music.join("c.wav"));
    let r = lib.scan_now();
    assert_eq!((r.found, r.added), (6, 1));
    let r = lib.scan_now();
    assert_eq!(r.added, 0);
    let s = lib.status();
    assert!(!s.scanning);
    assert_eq!(s.last_scan.unwrap().found, 6);
}

#[test]
fn a_link_in_the_tags_ties_the_file_to_the_song() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("x.wav");
    write_wav(&f);
    tag(
        &f,
        "Song",
        "Artist",
        Some("Downloaded from https://soundcloud.com/artist/song?si=abc&utm_source=x"),
    );
    let g = dir.path().join("y.wav");
    write_wav(&g);
    tag(
        &g,
        "Other",
        "Artist",
        Some("https://music.youtube.com/watch?v=abcdefghijk&si=1"),
    );
    let db = Arc::new(Database::open_in_memory().unwrap());
    Library::new(db.clone(), vec![dir.path().to_path_buf()]).scan_now();
    let conn = db.conn();
    let sc = tracks::find_song(
        &conn,
        "soundcloud",
        None,
        Some("https://soundcloud.com/artist/song"),
    )
    .unwrap()
    .unwrap();
    assert_eq!(sc.title, "Song");
    let yt = tracks::find_song(&conn, "youtube", Some("abcdefghijk"), None)
        .unwrap()
        .unwrap();
    assert_eq!(yt.title, "Other");
    assert!(yt.file_path.is_some());
}

fn opts(folders: Vec<std::path::PathBuf>) -> murmur_library::ScanOptions {
    murmur_library::ScanOptions {
        folders,
        ..Default::default()
    }
}

#[test]
fn changed_moved_and_gone_files_are_followed_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    write_wav(&music.join("Downloads").join("a.wav"));
    tag(
        &music.join("Downloads").join("a.wav"),
        "Song A",
        "Artist",
        None,
    );
    write_wav(&music.join("b.wav"));
    tag(&music.join("b.wav"), "Song B", "Band", None);
    write_wav(&music.join("c.wav"));
    tag(&music.join("c.wav"), "Song C", "Band", None);

    let db = Arc::new(Database::open_in_memory().unwrap());
    let lib = Library::with_options(db.clone(), opts(vec![music.clone()])).unwrap();
    let r = lib.scan_now();
    assert_eq!(r.added, 3, "{r:?}");
    let id = |title: &str| {
        tracks::list(&db.conn(), 100)
            .unwrap()
            .into_iter()
            .find(|t| t.title == title)
            .unwrap()
            .id
    };
    let (a, c) = (id("Song A"), id("Song C"));

    // The user, in MusicBee: retags b, moves a into a genre folder, deletes c.
    std::thread::sleep(std::time::Duration::from_millis(20));
    tag(&music.join("b.wav"), "Song B (Remastered)", "Band", None);
    std::fs::create_dir_all(music.join("Rap")).unwrap();
    std::fs::rename(
        music.join("Downloads").join("a.wav"),
        music.join("Rap").join("a.wav"),
    )
    .unwrap();
    std::fs::remove_file(music.join("c.wav")).unwrap();

    let before = fingerprint(&music);
    let r = lib.scan_now();
    assert_eq!(fingerprint(&music), before, "the scan never writes");
    assert_eq!(
        (r.added, r.changed, r.moved, r.missing),
        (0, 1, 1, 1),
        "{r:?}"
    );
    let all = tracks::list(&db.conn(), 100).unwrap();
    assert_eq!(all.len(), 3);
    assert!(all.iter().any(|t| t.title == "Song B (Remastered)"));
    let moved = tracks::get(&db.conn(), a).unwrap().unwrap();
    assert!(moved.file_path.unwrap().ends_with("a.wav"));
    assert!(tracks::get(&db.conn(), a)
        .unwrap()
        .unwrap()
        .file_path
        .unwrap()
        .contains("Rap"));

    let check = murmur_library::check::report(&db.conn()).unwrap();
    assert_eq!(check.missing.len(), 1);
    assert_eq!(
        check.missing[0].track_id, c,
        "missing songs stay in the library"
    );

    // It comes back: no longer missing.
    write_wav(&music.join("c.wav"));
    let r = lib.scan_now();
    assert_eq!(r.missing, 0, "{r:?}");
    assert!(murmur_library::check::report(&db.conn())
        .unwrap()
        .missing
        .is_empty());
}

#[test]
fn a_damaged_file_keeps_its_names_and_an_untagged_rename_is_followed() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    write_wav(&music.join("a.wav"));
    tag(&music.join("a.wav"), "Song A", "Artist", None);
    write_wav(&music.join("no tags.wav"));

    let db = Arc::new(Database::open_in_memory().unwrap());
    let lib = Library::with_options(db.clone(), opts(vec![music.clone()])).unwrap();
    assert_eq!(lib.scan_now().added, 2);
    let all = || tracks::list(&db.conn(), 100).unwrap();
    let named = |t: &str| all().into_iter().find(|x| x.title == t);
    let (a, untagged) = (named("Song A").unwrap().id, named("no tags").unwrap().id);

    // Another program leaves one half written and renames the other.
    let whole = std::fs::read(music.join("a.wav")).unwrap();
    std::fs::write(music.join("a.wav"), &whole[..10]).unwrap();
    std::fs::rename(music.join("no tags.wav"), music.join("new name.wav")).unwrap();
    let r = lib.scan_now();
    assert_eq!(
        (r.added, r.moved, r.missing, r.changed),
        (0, 1, 0, 0),
        "{r:?}"
    );
    let kept = named("Song A").unwrap();
    assert_eq!((kept.id, kept.artist.as_deref()), (a, Some("Artist")));
    let moved = all().into_iter().find(|t| t.id == untagged).unwrap();
    assert!(moved.file_path.unwrap().ends_with("new name.wav"));

    // Finished writing: read again.
    std::fs::write(music.join("a.wav"), whole).unwrap();
    tag(&music.join("a.wav"), "Song A (fixed)", "Artist", None);
    assert_eq!(lib.scan_now().changed, 1);
    assert_eq!(named("Song A (fixed)").unwrap().id, a);
}

#[test]
fn excluded_folders_and_tiny_files_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    write_wav(&music.join("a.wav"));
    write_wav(&music.join("Samples").join("kick.wav"));
    std::fs::write(music.join("tiny.mp3"), b"x").unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let lib = Library::with_options(
        db.clone(),
        murmur_library::ScanOptions {
            folders: vec![music.clone()],
            exclude: vec![music.join("Samples")],
            min_size: 1024,
        },
    )
    .unwrap();
    let r = lib.scan_now();
    assert_eq!((r.found, r.added), (1, 1), "{r:?}");
}

#[test]
fn the_same_song_twice_is_kept_twice() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    for p in ["Rap/a.wav", "Downloads/a copy.wav", "other.wav"] {
        write_wav(&music.join(p));
    }
    tag(&music.join("Rap/a.wav"), "Song", "Artist", None);
    tag(&music.join("Downloads/a copy.wav"), "song", "ARTIST", None);
    tag(&music.join("other.wav"), "Song", "Someone else", None);
    let db = Arc::new(Database::open_in_memory().unwrap());
    let lib = Library::with_options(db.clone(), opts(vec![music.clone()])).unwrap();
    lib.scan_now();
    assert_eq!(tracks::list(&db.conn(), 100).unwrap().len(), 3);
}

#[test]
fn folders_set_in_settings_are_checked_saved_and_scanned() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("A");
    let b = dir.path().join("B");
    write_wav(&a.join("one.wav"));
    write_wav(&b.join("two.wav"));
    let db = Arc::new(Database::open_in_memory().unwrap());
    let lib = Library::new(db.clone(), vec![a.clone()]);
    assert!(lib
        .set_folders(vec!["relative/path".into()], false)
        .is_err());
    assert!(lib
        .set_folders(vec![dir.path().join("nope").display().to_string()], false)
        .is_err());
    let s = lib
        .set_folders(
            vec![
                a.display().to_string(),
                format!("{}/", b.display()),
                a.display().to_string(),
            ],
            false,
        )
        .unwrap();
    assert_eq!(s.folders.len(), 2, "{:?}", s.folders);
    // Saved for the next start.
    let saved: Vec<std::path::PathBuf> = murmur_core::settings::get(&db.conn(), "library.folders")
        .unwrap()
        .unwrap();
    assert_eq!(saved.len(), 2);
    let r = lib.scan_now();
    assert_eq!(r.found, 2, "{r:?}");
}

#[test]
fn a_dropped_file_is_copied_in_and_added_without_inventing_an_artist() {
    let dir = tempfile::tempdir().unwrap();
    let lib_dir = dir.path().join("lib");
    std::fs::create_dir_all(&lib_dir).unwrap();
    let src = dir.path().join("my demo.wav");
    write_wav(&src);
    let bytes = std::fs::read(&src).unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let lib = Library::new(db.clone(), vec![lib_dir.clone()]);

    let id = lib
        .import_dropped("C:\\Users\\x\\my demo.wav", &bytes)
        .unwrap();
    let t = tracks::get(&db.conn(), id).unwrap().unwrap();
    assert_eq!(t.title, "my demo");
    assert_eq!(t.artist, None);
    assert!(lib_dir.join("Dropped").join("my demo.wav").exists());
    // The original is untouched, and a second drop gets its own name.
    assert!(src.exists());
    let id2 = lib.import_dropped("my demo.wav", &bytes).unwrap();
    assert_ne!(id, id2);
    assert!(lib_dir.join("Dropped").join("my demo (2).wav").exists());
    // Not music, or a path trick: refused.
    assert!(lib.import_dropped("notes.txt", b"x").is_err());
    assert!(lib.import_dropped("..\\..\\evil.exe", b"x").is_err());
}

#[test]
fn files_dropped_with_their_paths_stay_where_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let lib_dir = dir.path().join("lib");
    std::fs::create_dir_all(&lib_dir).unwrap();
    let src = dir.path().join("elsewhere").join("my demo.wav");
    write_wav(&src);
    let before = std::fs::read(&src).unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let lib = Library::new(db.clone(), vec![lib_dir.clone()]);

    let notes = dir.path().join("notes.txt");
    std::fs::write(&notes, "x").unwrap();
    let paths = vec![
        src.display().to_string(),
        notes.display().to_string(),
        "relative.wav".into(),
    ];
    let (ids, skipped) = lib.add_in_place(&paths);
    assert_eq!((ids.len(), skipped), (1, 2));
    let t = tracks::get(&db.conn(), ids[0]).unwrap().unwrap();
    assert_eq!(t.title, "my demo");
    assert_eq!(t.artist, None);
    assert_eq!(
        t.file_path
            .as_deref()
            .map(|p| p.replace('\\', "/").to_lowercase()),
        Some(src.display().to_string().replace('\\', "/").to_lowercase())
    );
    assert_eq!(std::fs::read(&src).unwrap(), before);
    assert!(!lib_dir.join("Dropped").exists());
}

#[test]
fn a_song_removed_from_the_library_keeps_its_file_and_isnt_added_back() {
    let dir = tempfile::tempdir().unwrap();
    let lib_dir = dir.path().join("lib");
    write_wav(&lib_dir.join("demo.wav"));
    let db = Arc::new(Database::open_in_memory().unwrap());
    let lib = Library::new(db.clone(), vec![lib_dir.clone()]);
    lib.scan_now();
    let t = tracks::list(&db.conn(), 10).unwrap().remove(0);

    tracks::remove_keeping_file(&db.conn(), t.id).unwrap();
    assert!(lib_dir.join("demo.wav").exists());
    lib.scan_now();
    assert_eq!(tracks::count(&db.conn()).unwrap(), 0);

    // Dropping the file on the app again brings it back.
    let (ids, _) = lib.add_in_place(&[lib_dir.join("demo.wav").display().to_string()]);
    assert_eq!(ids.len(), 1);
    lib.scan_now();
    assert_eq!(tracks::count(&db.conn()).unwrap(), 1);
}

#[test]
fn swapping_a_songs_file_keeps_the_song_and_both_files() {
    use murmur_library::scan::{swap_file, SwapError};
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    let (a, b, short) = (
        music.join("a.wav"),
        music.join("b.wav"),
        music.join("c.wav"),
    );
    write_wav(&a);
    tag(
        &a,
        "Song A",
        "Artist",
        Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
    );
    let db = Arc::new(Database::open_in_memory().unwrap());
    let lib = Library::new(db.clone(), vec![music.clone()]);
    lib.scan_now();
    let was = tracks::list(&db.conn(), 9).unwrap().remove(0);

    // The new file has other tags: the song's own names stay.
    std::fs::copy(&a, &b).unwrap();
    tag(&b, "Other name", "Someone", None);
    let before = fingerprint(&music);
    let old = swap_file(&db, was.id, &b).unwrap();
    assert_eq!(Some(&old), was.file_path.as_ref());
    // A scan neither adds the old file nor reads the new one again.
    let r = lib.scan_now();
    assert_eq!((r.added, r.changed, r.missing), (0, 0, 0));
    let now = tracks::list(&db.conn(), 9).unwrap();
    assert_eq!(now.len(), 1);
    assert!(now[0].file_path.as_ref().unwrap().ends_with("b.wav"));
    assert_eq!(
        (now[0].id, &now[0].title, &now[0].source, &now[0].added_at),
        (was.id, &was.title, &was.source, &was.added_at)
    );
    assert_eq!(fingerprint(&music), before);

    // Back again, the same way.
    swap_file(&db, was.id, Path::new(&old)).unwrap();
    assert_eq!(lib.scan_now().added, 0);
    assert_eq!(
        tracks::get(&db.conn(), was.id).unwrap().unwrap().file_path,
        was.file_path
    );

    // Refused, with nothing changed: a missing file, one of another length,
    // one that isn't music, and another song's.
    let mut cut = std::fs::read(&a).unwrap();
    cut.truncate(44 + 8000);
    cut[40..44].copy_from_slice(&8000u32.to_le_bytes());
    std::fs::write(&short, cut).unwrap();
    std::fs::write(music.join("d.mp3"), b"not audio").unwrap();
    for bad in ["nothing.wav", "c.wav", "d.mp3", "a.wav"] {
        let r = swap_file(&db, was.id, &music.join(bad));
        assert!(matches!(r, Err(SwapError::Unfit(_))), "{bad}: {r:?}");
    }
    let other = music.join("e.wav");
    write_wav(&other);
    lib.scan_now();
    assert_eq!(swap_file(&db, was.id, &other), Err(SwapError::Taken));
    assert_eq!(swap_file(&db, 999, &b), Err(SwapError::NoSong));
    assert_eq!(
        tracks::get(&db.conn(), was.id).unwrap().unwrap().file_path,
        was.file_path
    );
}
