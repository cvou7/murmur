//! Auto-organize against real (tiny) audio files in a temp folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lofty::config::WriteOptions;
use lofty::prelude::*;
use lofty::tag::{ItemKey, Tag, TagType};
use murmur_core::{tracks, Database};
use murmur_library::organize::{RunError, Scope, Status};
use murmur_library::Library;

fn write_wav(path: &Path, extra: u32) {
    let samples = 8000u32 * 3 + extra;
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

fn song(path: &Path, title: &str, artist: Option<&str>, album: Option<&str>, track: Option<u32>) {
    write_wav(path, title.len() as u32);
    let mut t = Tag::new(TagType::Id3v2);
    t.insert_text(ItemKey::TrackTitle, title.into());
    if let Some(a) = artist {
        t.insert_text(ItemKey::TrackArtist, a.into());
    }
    if let Some(a) = album {
        t.insert_text(ItemKey::AlbumTitle, a.into());
    }
    if let Some(n) = track {
        t.insert_text(ItemKey::TrackNumber, n.to_string());
    }
    t.save_to_path(path, WriteOptions::default()).unwrap();
}

type Print = Vec<(String, Vec<u8>, std::time::SystemTime)>;

fn fingerprint(dir: &Path) -> (Print, Vec<String>) {
    let mut out = Vec::new();
    let mut dirs = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p.display().to_string());
                stack.push(p);
            } else {
                let m = std::fs::metadata(&p).unwrap().modified().unwrap();
                out.push((p.display().to_string(), std::fs::read(&p).unwrap(), m));
            }
        }
    }
    out.sort();
    dirs.sort();
    (out, dirs)
}

struct Setup {
    _dir: tempfile::TempDir,
    root: PathBuf,
    db: Arc<Database>,
    lib: Library,
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Library");
    song(
        &root.join("loose/a.wav"),
        "Glass",
        Some("Otuka"),
        Some("Mirror Lake"),
        Some(3),
    );
    std::fs::write(root.join("loose/a.lrc"), b"[00:01.00]la").unwrap();
    song(
        &root.join("loose/sub/b.wav"),
        "Paper Moon",
        Some("Otuka"),
        None,
        None,
    );
    song(&root.join("rap/noartist.wav"), "Nobody", None, None, None);
    // The same song twice: both would go to one place.
    song(
        &root.join("rap/d1.wav"),
        "Twice",
        Some("Key"),
        Some("EP"),
        Some(1),
    );
    song(
        &root.join("rap/sub/d2.wav"),
        "Twice",
        Some("Key"),
        Some("EP"),
        Some(1),
    );
    // Its new place is taken already.
    song(&root.join("rap/c.wav"), "Taken", Some("Lucy"), None, None);
    std::fs::create_dir_all(root.join("Lucy/Singles")).unwrap();
    std::fs::write(root.join("Lucy/Singles/Taken.wav"), b"someone else's").unwrap();
    // Already in place.
    song(
        &root.join("Otuka/Mirror Lake/01 Intro.wav"),
        "Intro",
        Some("Otuka"),
        Some("Mirror Lake"),
        Some(1),
    );
    let db = Arc::new(Database::open_in_memory().unwrap());
    let lib = Library::new(db.clone(), vec![root.clone()]);
    let r = lib.scan_now();
    assert_eq!(r.added, 8, "{r:?}");
    Setup {
        _dir: dir,
        root,
        db,
        lib,
    }
}

fn w(p: &Path) -> String {
    murmur_core::files::stored_path(p)
}

fn path_of(db: &Database, title: &str) -> String {
    db.conn()
        .query_row(
            "SELECT file_path FROM tracks WHERE title = ?1",
            [title],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn preview_changes_nothing_and_flags_what_stays() {
    let s = setup();
    let before = fingerprint(&s.root);
    let o = s.lib.organizer().unwrap();
    let plan = o
        .preview(&Scope::Library, "{artist}/{album}/{track} {title}")
        .unwrap();
    assert_eq!(fingerprint(&s.root), before, "a preview writes nothing");
    assert_eq!(plan.in_place, 1, "{:#?}", plan);
    assert_eq!(plan.to_move, 2, "{:#?}", plan.items);
    let get = |t: &str| plan.items.iter().find(|i| i.title == t).unwrap();
    assert!(get("Glass")
        .to
        .as_ref()
        .unwrap()
        .ends_with(&w(Path::new("/Otuka/Mirror Lake/03 Glass.wav"))));
    assert!(get("Paper Moon")
        .to
        .as_ref()
        .unwrap()
        .ends_with(&w(Path::new("/Otuka/Singles/Paper Moon.wav"))));
    for t in ["Nobody", "Twice", "Taken"] {
        assert_eq!(get(t).status, Status::Left, "{t}");
    }
    let lucy = plan
        .items
        .iter()
        .find(|i| i.artist.as_deref() == Some("Lucy"))
        .unwrap();
    assert!(
        lucy.reason.as_ref().unwrap().contains("already"),
        "{lucy:?}"
    );
    assert!(get("Twice").reason.as_ref().unwrap().contains("same place"));
    assert!(o.preview(&Scope::Library, "{artist}/../{title}").is_err());
}

#[test]
fn a_run_moves_files_and_undo_puts_everything_back() {
    let s = setup();
    let before = fingerprint(&s.root);
    let glass_id: i64 =
        s.db.conn()
            .query_row("SELECT id FROM tracks WHERE title = 'Glass'", [], |r| {
                r.get(0)
            })
            .unwrap();
    let o = s.lib.organizer().unwrap();
    let plan = o
        .preview(&Scope::Library, murmur_library::organize::pattern::DEFAULT)
        .unwrap();
    let ids: Vec<i64> = plan
        .items
        .iter()
        .filter(|i| i.status == Status::Move)
        .map(|i| i.track_id)
        .collect();
    let run = o
        .run(
            &Scope::Library,
            murmur_library::organize::pattern::DEFAULT,
            &ids,
            true,
        )
        .unwrap();
    assert_eq!(run.moved, 2, "{run:?}");
    assert!(run.failed.is_empty());
    let glass = s.root.join("Otuka/Mirror Lake/03 Glass.wav");
    assert!(glass.is_file());
    assert!(
        s.root.join("Otuka/Mirror Lake/03 Glass.lrc").is_file(),
        "the lyrics file moves with it"
    );
    assert!(s.root.join("Otuka/Singles/Paper Moon.wav").is_file());
    assert!(
        !s.root.join("loose").exists(),
        "the emptied folders are gone"
    );
    assert!(s.root.join("rap").exists(), "a folder with files stays");
    // The song is the same library entry, at its new place (stored the way the scan stores paths).
    assert_eq!(
        tracks::get(&s.db.conn(), glass_id)
            .unwrap()
            .unwrap()
            .file_path
            .unwrap(),
        w(&glass)
    );
    // The next scan sees nothing new and nothing missing.
    let r = s.lib.scan_now();
    assert_eq!((r.added, r.missing), (0, 0), "{r:?}");
    assert_eq!(tracks::count(&s.db.conn()).unwrap(), 8);

    let undone = o.undo(run.id).unwrap();
    assert_eq!(undone.moved_back, 2, "{undone:?}");
    assert!(undone.undo_left.is_empty());
    assert_eq!(
        fingerprint(&s.root),
        before,
        "every file and folder is back"
    );
    assert!(path_of(&s.db, "Glass").ends_with("a.wav"));
    assert!(o.undo(run.id).is_err(), "a run is undone once");
}

#[test]
fn an_older_run_waits_until_the_newer_one_is_undone() {
    let s = setup();
    let before = fingerprint(&s.root);
    let o = s.lib.organizer().unwrap();
    let id = |title: &str| -> i64 {
        s.db.conn()
            .query_row("SELECT id FROM tracks WHERE title = ?1", [title], |r| {
                r.get(0)
            })
            .unwrap()
    };
    let (glass, moon) = (id("Glass"), id("Paper Moon"));
    let default = murmur_library::organize::pattern::DEFAULT;
    let first = o
        .run(&Scope::Library, default, &[glass, moon], true)
        .unwrap();
    let second = o
        .run(
            &Scope::Songs { ids: vec![glass] },
            "{artist}/{artist} - {title}",
            &[glass],
            true,
        )
        .unwrap();
    assert_eq!((first.moved, second.moved), (2, 1));
    let sorted_twice = fingerprint(&s.root);

    // Undone the wrong way round: refused, and nothing changes.
    match o.undo(first.id) {
        Err(RunError::Bad(m)) => assert!(m.contains("newer run"), "{m}"),
        r => panic!("{r:?}"),
    }
    assert_eq!(fingerprint(&s.root), sorted_twice);

    // The newer one first, then the older one still works, after a restart too.
    assert_eq!(o.undo(second.id).unwrap().moved_back, 1);
    let undone = s.lib.organizer().unwrap().undo(first.id).unwrap();
    assert_eq!((undone.moved_back, undone.undo_left.len()), (2, 0));
    assert_eq!(
        fingerprint(&s.root),
        before,
        "every file and folder is back"
    );
}

#[test]
fn a_newer_run_of_other_songs_does_not_hold_up_undo() {
    let s = setup();
    let o = s.lib.organizer().unwrap();
    let id = |title: &str| -> i64 {
        s.db.conn()
            .query_row("SELECT id FROM tracks WHERE title = ?1", [title], |r| {
                r.get(0)
            })
            .unwrap()
    };
    let (glass, moon) = (id("Glass"), id("Paper Moon"));
    let default = murmur_library::organize::pattern::DEFAULT;
    let first = o.run(&Scope::Library, default, &[glass], true).unwrap();
    o.run(&Scope::Library, default, &[moon], true).unwrap();
    assert_eq!(o.undo(first.id).unwrap().moved_back, 1);
}

#[test]
fn undo_leaves_a_file_changed_since() {
    let s = setup();
    let o = s.lib.organizer().unwrap();
    let only: Vec<i64> = vec![s
        .db
        .conn()
        .query_row("SELECT id FROM tracks WHERE title = 'Glass'", [], |r| {
            r.get(0)
        })
        .unwrap()];
    let run = o
        .run(
            &Scope::Library,
            murmur_library::organize::pattern::DEFAULT,
            &only,
            false,
        )
        .unwrap();
    assert_eq!(run.moved, 1);
    assert!(
        s.root.join("loose/sub/b.wav").is_file(),
        "unticked songs stay"
    );
    let moved = s.root.join("Otuka/Mirror Lake/03 Glass.wav");
    std::thread::sleep(std::time::Duration::from_millis(20));
    let mut bytes = std::fs::read(&moved).unwrap();
    bytes.push(0);
    std::fs::write(&moved, bytes).unwrap();
    let undone = o.undo(run.id).unwrap();
    assert_eq!(undone.moved_back, 0);
    assert_eq!(undone.undo_left.len(), 1);
    assert!(moved.is_file());
}

#[test]
fn songs_and_folders_scopes() {
    let s = setup();
    let o = s.lib.organizer().unwrap();
    let rap = s.root.join("rap").display().to_string();
    let plan = o
        .preview(
            &Scope::Folder { path: rap },
            murmur_library::organize::pattern::DEFAULT,
        )
        .unwrap();
    assert_eq!(plan.to_move, 0);
    assert_eq!(plan.left, 4);
    let outside = s._dir.path().display().to_string();
    assert!(o
        .preview(
            &Scope::Folder { path: outside },
            murmur_library::organize::pattern::DEFAULT
        )
        .is_err());
    let id: i64 =
        s.db.conn()
            .query_row(
                "SELECT id FROM tracks WHERE title = 'Paper Moon'",
                [],
                |r| r.get(0),
            )
            .unwrap();
    let plan = o
        .preview(
            &Scope::Songs { ids: vec![id] },
            murmur_library::organize::pattern::DEFAULT,
        )
        .unwrap();
    assert_eq!((plan.to_move, plan.items.len()), (1, 1));
}

#[test]
fn removed_folders_can_hide_their_songs() {
    let s = setup();
    let other = s._dir.path().join("Other");
    std::fs::create_dir_all(&other).unwrap();
    s.lib
        .set_folders(vec![other.display().to_string()], true)
        .unwrap();
    assert_eq!(tracks::count(&s.db.conn()).unwrap(), 0);
    assert!(s.root.join("loose/a.wav").is_file(), "files untouched");
    s.lib
        .set_folders(
            vec![other.display().to_string(), s.root.display().to_string()],
            false,
        )
        .unwrap();
    assert_eq!(tracks::count(&s.db.conn()).unwrap(), 8);
    // Without hiding, songs stay.
    s.lib
        .set_folders(vec![other.display().to_string()], false)
        .unwrap();
    assert_eq!(tracks::count(&s.db.conn()).unwrap(), 8);
}

fn download(s: &Setup, rel: &str, title: &str, artist: &str, album: Option<&str>) -> i64 {
    let p = s.root.join(rel);
    song(&p, title, Some(artist), album, Some(2));
    // Old enough that its name cleanup and artist check are done.
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(600);
    std::fs::File::options()
        .write(true)
        .open(&p)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let (t, _) = tracks::insert_or_get(
        &s.db.conn(),
        &tracks::NewTrack {
            source: "youtube".into(),
            source_id: Some(title.into()),
            title: title.into(),
            artist: Some(artist.into()),
            album: album.map(str::to_string),
            file_path: Some(w(&p)),
            raw_metadata: Some("{}".into()),
            ..Default::default()
        },
    )
    .unwrap();
    t.id
}

#[test]
fn new_downloads_move_on_their_own_once_turned_on() {
    let s = setup();
    let o = s.lib.organizer().unwrap();
    download(&s, "Murmur/old.wav", "Old", "Otuka", Some("Mirror Lake"));
    o.set_auto(true, Some(murmur_library::organize::pattern::DEFAULT))
        .unwrap();
    assert!(
        o.organize_new_downloads().unwrap().is_none(),
        "downloads from before stay"
    );
    download(&s, "Murmur/new.wav", "New", "Otuka", Some("Mirror Lake"));
    // Its place is taken: it stays and is listed.
    std::fs::create_dir_all(s.root.join("Key/EP")).unwrap();
    std::fs::write(s.root.join("Key/EP/02 Clash.wav"), b"x").unwrap();
    download(&s, "Murmur/clash.wav", "Clash", "Key", Some("EP"));
    let run = o.organize_new_downloads().unwrap().expect("a run");
    assert_eq!(run.moved, 1, "{run:?}");
    assert_eq!(run.scope, "New downloads");
    assert_eq!(run.left_in_place.len(), 1);
    assert!(s.root.join("Otuka/Mirror Lake/02 New.wav").is_file());
    assert!(s.root.join("Murmur/clash.wav").is_file());
    assert!(s.root.join("Murmur").is_dir(), "the downloads folder stays");
    assert!(
        o.organize_new_downloads().unwrap().is_none(),
        "each download is dealt with once"
    );
    assert!(path_of(&s.db, "Old").ends_with("old.wav"));
    // And it can be undone like any run.
    o.undo(run.id).unwrap();
    assert!(s.root.join("Murmur/new.wav").is_file());
}

#[test]
fn a_song_downloaded_again_moves_like_a_new_one() {
    let s = setup();
    let o = s.lib.organizer().unwrap();
    let lost = download(&s, "Murmur/lost.wav", "Lost", "Otuka", Some("Mirror Lake"));
    std::fs::remove_file(s.root.join("Murmur/lost.wav")).unwrap();
    o.set_auto(true, None).unwrap();

    // Its file was gone when this was turned on; then it's downloaded again.
    let again = |rel: &str| {
        let p = s.root.join(rel);
        song(&p, "Lost", Some("Otuka"), Some("Mirror Lake"), Some(2));
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(600);
        std::fs::File::options()
            .write(true)
            .open(&p)
            .unwrap()
            .set_modified(old)
            .unwrap();
        let conn = s.db.conn();
        let file = tracks::NewTrack {
            file_path: Some(w(&p)),
            raw_metadata: Some("{}".into()),
            ..Default::default()
        };
        tracks::replace_file(&conn, lost, &file).unwrap();
        tracks::file_downloaded(&conn, lost).unwrap();
    };
    again("Murmur/lost.wav");
    let sorted = s.root.join("Otuka/Mirror Lake/02 Lost.wav");
    let run = o.organize_new_downloads().unwrap().expect("a run");
    assert_eq!(run.moved, 1);
    assert!(sorted.is_file());

    // Lost and downloaded once more, after it was sorted already.
    std::fs::remove_file(&sorted).unwrap();
    again("Murmur/lost (2).wav");
    let run = o.organize_new_downloads().unwrap().expect("a run");
    assert!(sorted.is_file());

    // Undo leaves it be: that isn't a new file.
    o.undo(run.id).unwrap();
    assert!(o.organize_new_downloads().unwrap().is_none());
    assert!(s.root.join("Murmur/lost (2).wav").is_file());
}

#[test]
fn a_release_of_several_songs_gets_its_folder_and_numbers() {
    let s = setup();
    let o = s.lib.organizer().unwrap();
    o.set_auto(true, Some(murmur_library::organize::pattern::DEFAULT))
        .unwrap();
    let p = s.root.join("Murmur/mantras.wav");
    song(&p, "Mantras", Some("Otuka"), Some("Mantras"), None);
    // Downloaded five minutes ago.
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(300);
    std::fs::File::options()
        .write(true)
        .open(&p)
        .unwrap()
        .set_modified(then)
        .unwrap();
    let (t, _) = tracks::insert_or_get(
        &s.db.conn(),
        &tracks::NewTrack {
            source: "youtube".into(),
            source_id: Some("d1lnHb6Ntv8".into()),
            source_url: Some("https://www.youtube.com/watch?v=d1lnHb6Ntv8".into()),
            title: "Mantras".into(),
            artist: Some("Otuka".into()),
            album: Some("Mantras".into()),
            file_path: Some(w(&p)),
            raw_metadata: Some("{}".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        o.organize_new_downloads().unwrap().is_none(),
        "waits for the release lookup"
    );
    let found = tracks::FoundRelease {
        site: "youtube".into(),
        release_id: "MPREb_x".into(),
        title: "Mantras".into(),
        kind: Some("single".into()),
    };
    tracks::set_release(&s.db.conn(), t.id, Some(&found)).unwrap();
    tracks::set_release_place(&s.db.conn(), t.id, Some(2), 3).unwrap();
    let run = o.organize_new_downloads().unwrap().expect("a run");
    assert_eq!(run.moved, 1, "{run:?}");
    assert!(s.root.join("Otuka/Mantras/02 Mantras.wav").is_file());
}
