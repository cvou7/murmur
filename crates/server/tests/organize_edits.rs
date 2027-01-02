//! Files that follow the user's edits: Edit tags, Look up metadata and artist
//! credits change a song, and auto-organize moves its file. Made-up files in a
//! temp folder only.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use lofty::config::WriteOptions;
use lofty::prelude::*;
use lofty::tag::{ItemKey, Tag, TagType};
use murmur::{build_router, App};
use murmur_core::{files, song_edits, tracks, Config, CoreContext, Database, Module};
use murmur_library::organize::Organizer;
use murmur_library::Library;
use serde_json::{json, Value};
use tower::ServiceExt;

/// Long enough after an edit for its file to move.
const LATER: i64 = 60_000;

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

struct Song<'a> {
    file: &'a str,
    title: &'a str,
    artist: &'a str,
    album: Option<&'a str>,
    album_artist: Option<&'a str>,
}

const PLAIN: Song = Song {
    file: "loose/a.wav",
    title: "Glass",
    artist: "Otuka",
    album: Some("Mirror Lake"),
    album_artist: None,
};

struct Api {
    _dir: tempfile::TempDir,
    root: PathBuf,
    r: axum::Router,
    db: Arc<Database>,
    lib: Library,
    organizer: Organizer,
}

impl Api {
    fn new(songs: &[Song]) -> Api {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Library");
        for (n, s) in songs.iter().enumerate() {
            let p = root.join(s.file);
            write_wav(&p, n as u32);
            let mut t = Tag::new(TagType::Id3v2);
            t.insert_text(ItemKey::TrackTitle, s.title.into());
            t.insert_text(ItemKey::TrackArtist, s.artist.into());
            if let Some(a) = s.album {
                t.insert_text(ItemKey::AlbumTitle, a.into());
            }
            if let Some(a) = s.album_artist {
                t.insert_text(ItemKey::AlbumArtist, a.into());
            }
            t.insert_text(ItemKey::TrackNumber, (n + 1).to_string());
            t.save_to_path(&p, WriteOptions::default()).unwrap();
        }
        let db = Arc::new(Database::open(&dir.path().join("murmur.db")).unwrap());
        let ctx = CoreContext {
            sound: Default::default(),
            config: Arc::new(Config::parse(Path::new("t.toml"), "").unwrap()),
            db: db.clone(),
            tools: murmur_core::Tools::path_only(),
            listens: Default::default(),
            related: Default::default(),
            catalog: Default::default(),
            artist_order: Default::default(),
            shared_lists: Default::default(),
            parts: Default::default(),
        };
        let lib = Library::new(db.clone(), vec![root.clone()]);
        assert_eq!(lib.scan_now().added as usize, songs.len());
        let organizer = lib.organizer().unwrap();
        let modules: Vec<Arc<dyn Module>> = vec![
            Arc::new(organizer.clone()),
            Arc::new(murmur_tag_editor::TagEditor::start(&ctx).unwrap()),
            Arc::new(murmur_metadata::Metadata::start(&ctx).unwrap()),
        ];
        let r = common::as_app(build_router(App {
            ctx,
            modules: Arc::new(modules),
            bin: Arc::new(files::SystemBin),
            key: common::key(),
        }));
        Api {
            _dir: dir,
            root,
            r,
            db,
            lib,
            organizer,
        }
    }

    async fn ok(&self, method: &str, uri: &str, body: Value) -> Value {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api{uri}"))
            .header("host", "127.0.0.1:8643")
            .header("content-type", "application/json")
            .body(match body {
                Value::Null => Body::empty(),
                v => Body::from(v.to_string()),
            })
            .unwrap();
        let res = self.r.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        assert!(status.is_success(), "{method} {uri}: {status} {v}");
        assert_ne!(status, StatusCode::ACCEPTED);
        v
    }

    async fn turn_on(&self) {
        let v = self
            .ok("PUT", "/organize/settings", json!({ "auto": true }))
            .await;
        assert_eq!(v["auto"], true);
    }

    fn id(&self, title: &str) -> i64 {
        self.db
            .conn()
            .query_row("SELECT id FROM tracks WHERE title = ?1", [title], |r| {
                r.get(0)
            })
            .unwrap()
    }

    /// Where the song's file is, inside the library folder. It's really there.
    fn file(&self, id: i64) -> String {
        let t = tracks::get(&self.db.conn(), id).unwrap().unwrap();
        let p = PathBuf::from(t.file_path.unwrap());
        assert!(p.is_file(), "{}", p.display());
        p.strip_prefix(&self.root)
            .unwrap()
            .display()
            .to_string()
            .replace('\\', "/")
    }

    /// Edit tags, as its Save button does. Returns the batch, for Undo.
    async fn tags(&self, ids: &[i64], changes: Value) -> String {
        let v = self
            .ok(
                "POST",
                "/tag_editor/save",
                json!({ "track_ids": ids, "changes": changes }),
            )
            .await;
        assert_eq!(v["failed"], json!([]));
        v["batch"].as_str().unwrap().to_string()
    }

    async fn undo_tags(&self, batch: &str) {
        let v = self
            .ok(
                "POST",
                &format!("/tag_editor/batch/{batch}/undo"),
                Value::Null,
            )
            .await;
        assert_eq!(v["failed"], json!([]));
    }

    /// What the background look does, a while after the last edit.
    fn follow(&self) -> Option<murmur_library::organize::store::Run> {
        self.organizer
            .organize_edited(song_edits::now_ms() + LATER)
            .unwrap()
    }
}

#[tokio::test]
async fn a_new_artist_takes_the_song_to_their_folder() {
    let a = Api::new(&[PLAIN]);
    let id = a.id("Glass");
    a.turn_on().await;
    a.tags(&[id], json!({ "artist": "Lucy Bedroque" })).await;
    assert!(
        a.organizer
            .organize_edited(song_edits::now_ms())
            .unwrap()
            .is_none(),
        "not while the user may still be typing"
    );
    let run = a.follow().expect("a run");
    assert_eq!((run.moved, run.scope.as_str()), (1, "Edited songs"));
    assert_eq!(a.file(id), "Lucy Bedroque/Mirror Lake/01 Glass.wav");
    assert!(!a.root.join("loose").exists(), "the emptied folder is gone");
    assert!(a.follow().is_none(), "once");
    // The scan sees the same song, with its new artist.
    let r = a.lib.scan_now();
    assert_eq!((r.added, r.missing, r.changed), (0, 0, 0), "{r:?}");

    // Undo in History puts the file back, and it stays there.
    a.ok(
        "POST",
        &format!("/organize/runs/{}/undo", run.id),
        Value::Null,
    )
    .await;
    assert_eq!(a.file(id), "loose/a.wav");
    assert!(a.follow().is_none());
    assert_eq!(a.file(id), "loose/a.wav");
}

#[tokio::test]
async fn off_means_nothing_moves_and_earlier_edits_never_do() {
    let a = Api::new(&[PLAIN]);
    let id = a.id("Glass");
    let v = a.ok("GET", "/organize", Value::Null).await;
    assert_eq!(v["auto"], false, "off by default");
    a.tags(&[id], json!({ "artist": "Lucy" })).await;
    a.turn_on().await;
    assert!(a.follow().is_none());
    assert_eq!(a.file(id), "loose/a.wav");
}

#[tokio::test]
async fn details_that_are_not_in_a_path_move_nothing() {
    let a = Api::new(&[PLAIN]);
    let id = a.id("Glass");
    a.turn_on().await;
    let batch = a.tags(&[id], json!({ "genre": "Shoegaze" })).await;
    assert!(a.follow().is_none());
    a.undo_tags(&batch).await;
    assert!(a.follow().is_none());
    assert_eq!(a.file(id), "loose/a.wav");
}

#[tokio::test]
async fn title_album_and_track_number_count_too() {
    let a = Api::new(&[PLAIN]);
    let id = a.id("Glass");
    a.turn_on().await;
    a.tags(&[id], json!({ "title": "Glass II", "album": "Lakes" }))
        .await;
    a.follow().unwrap();
    assert_eq!(a.file(id), "Otuka/Lakes/01 Glass II.wav");
    a.tags(&[id], json!({ "track": "7" })).await;
    a.follow().unwrap();
    assert_eq!(a.file(id), "Otuka/Lakes/07 Glass II.wav");
}

#[tokio::test]
async fn undoing_edits_takes_the_file_back_the_way_it_came() {
    let a = Api::new(&[PLAIN]);
    let id = a.id("Glass");
    a.turn_on().await;
    let first = a.tags(&[id], json!({ "artist": "Lucy" })).await;
    a.follow().unwrap();
    let second = a.tags(&[id], json!({ "artist": "Key" })).await;
    a.follow().unwrap();
    assert_eq!(a.file(id), "Key/Mirror Lake/01 Glass.wav");
    a.undo_tags(&second).await;
    a.follow();
    assert_eq!(a.file(id), "Lucy/Mirror Lake/01 Glass.wav");
    assert!(!a.root.join("Key").exists());
    a.undo_tags(&first).await;
    a.follow();
    assert_eq!(
        a.file(id),
        "loose/a.wav",
        "not in the layout, but where it was"
    );
    assert!(!a.root.join("Lucy").exists());
    let v = a.ok("GET", "/organize", Value::Null).await;
    for r in v["runs"].as_array().unwrap() {
        assert!(r["undone_at"].is_string(), "{r}");
    }
}

#[tokio::test]
async fn both_edits_undone_at_once_go_all_the_way_back() {
    let a = Api::new(&[PLAIN]);
    let id = a.id("Glass");
    a.turn_on().await;
    let first = a.tags(&[id], json!({ "artist": "Lucy" })).await;
    a.follow().unwrap();
    let second = a.tags(&[id], json!({ "artist": "Key" })).await;
    a.follow().unwrap();
    a.undo_tags(&second).await;
    a.undo_tags(&first).await;
    a.follow();
    assert_eq!(a.file(id), "loose/a.wav");
}

#[tokio::test]
async fn an_edit_undone_right_away_never_moves_the_file() {
    let a = Api::new(&[PLAIN]);
    let id = a.id("Glass");
    a.turn_on().await;
    let batch = a.tags(&[id], json!({ "artist": "Lucy" })).await;
    a.undo_tags(&batch).await;
    assert!(a.follow().is_none());
    assert_eq!(a.file(id), "loose/a.wav");
}

#[tokio::test]
async fn runs_can_be_undone_after_more_edits() {
    let a = Api::new(&[PLAIN]);
    let id = a.id("Glass");
    a.turn_on().await;
    a.tags(&[id], json!({ "artist": "Lucy" })).await;
    let first = a.follow().unwrap();
    a.tags(&[id], json!({ "title": "Glass II" })).await;
    let second = a.follow().unwrap();
    for r in [second, first] {
        let v = a
            .ok(
                "POST",
                &format!("/organize/runs/{}/undo", r.id),
                Value::Null,
            )
            .await;
        assert_eq!((&v["moved_back"], &v["undo_left"]), (&json!(1), &json!([])));
    }
    assert_eq!(a.file(id), "loose/a.wav");
}

#[tokio::test]
async fn a_taken_place_is_never_replaced() {
    let a = Api::new(&[
        PLAIN,
        Song {
            file: "loose/b.wav",
            title: "Other",
            ..PLAIN
        },
    ]);
    let id = a.id("Glass");
    let taken = a.root.join("Lucy/Mirror Lake/01 Glass.wav");
    std::fs::create_dir_all(taken.parent().unwrap()).unwrap();
    std::fs::write(&taken, b"someone else's").unwrap();
    a.turn_on().await;
    a.tags(&[id], json!({ "artist": "Lucy" })).await;
    let run = a.follow().expect("listed in History");
    assert_eq!((run.moved, run.left_in_place.len()), (0, 1), "{run:?}");
    assert_eq!(a.file(id), "loose/a.wav");
    assert_eq!(std::fs::read(&taken).unwrap(), b"someone else's");
}

#[tokio::test]
async fn a_file_that_cannot_move_now_is_tried_again() {
    let a = Api::new(&[PLAIN]);
    let id = a.id("Glass");
    a.turn_on().await;
    // A file where the artist's folder would go: making it fails.
    let blocker = a.root.join("Lucy");
    std::fs::write(&blocker, b"x").unwrap();
    a.tags(&[id], json!({ "artist": "Lucy" })).await;
    assert!(a.follow().is_none(), "nothing to list yet");
    assert_eq!(a.file(id), "loose/a.wav");
    std::fs::remove_file(&blocker).unwrap();
    assert_eq!(a.follow().unwrap().moved, 1);
    assert_eq!(a.file(id), "Lucy/Mirror Lake/01 Glass.wav");

    // One that never can is listed in the end, and left alone after that.
    std::fs::write(a.root.join("Key"), b"x").unwrap();
    a.tags(&[id], json!({ "artist": "Key" })).await;
    let day = song_edits::now_ms() + 24 * 60 * 60 * 1000;
    let runs: Vec<_> = (0..20)
        .filter_map(|_| a.organizer.organize_edited(day).unwrap())
        .collect();
    assert_eq!(runs.len(), 1);
    assert_eq!((runs[0].moved, runs[0].left_in_place.len()), (0, 1));
    assert_eq!(a.file(id), "Lucy/Mirror Lake/01 Glass.wav");
}

#[tokio::test]
async fn an_album_artist_counts_until_the_artist_is_changed() {
    let compilation = |file, title, artist| Song {
        file,
        title,
        artist,
        album: Some("Night Drive"),
        album_artist: Some("Various Artists"),
    };
    let a = Api::new(&[
        Song {
            album_artist: Some("Otuka"),
            ..PLAIN
        },
        compilation("loose/c.wav", "One", "Key"),
        compilation("loose/d.wav", "Two", "Wolf"),
    ]);
    a.turn_on().await;
    let (glass, one, two) = (a.id("Glass"), a.id("One"), a.id("Two"));
    a.tags(&[glass, one], json!({ "artist": "Lucy" })).await;
    a.tags(&[two], json!({ "title": "Two Two" })).await;
    a.follow().unwrap();
    assert_eq!(a.file(glass), "Lucy/Mirror Lake/01 Glass.wav");
    assert_eq!(a.file(one), "Various Artists/Night Drive/02 One.wav");
    assert_eq!(a.file(two), "Various Artists/Night Drive/03 Two Two.wav");
    // A guest added beside the album's artist leaves the song on its album.
    a.tags(
        &[glass],
        json!({ "artist": "Lucy; Key", "album_artist": "Lucy" }),
    )
    .await;
    a.tags(&[glass], json!({ "artist": "Key; Lucy" })).await;
    assert!(a.follow().is_none());
    // An album artist the user sets is what counts.
    a.tags(&[glass], json!({ "album_artist": "Lake Club" }))
        .await;
    a.follow().unwrap();
    assert_eq!(a.file(glass), "Lake Club/Mirror Lake/01 Glass.wav");
}

#[tokio::test]
async fn look_up_changes_move_a_file_it_never_writes() {
    let a = Api::new(&[Song {
        album_artist: Some("Otuka"),
        ..PLAIN
    }]);
    let id = a.id("Glass");
    let before = std::fs::read(a.root.join("loose/a.wav")).unwrap();
    a.turn_on().await;
    a.ok(
        "POST",
        &format!("/metadata/{id}/typed"),
        json!({ "artist": "Lucy, The Weeknd" }),
    )
    .await;
    a.follow().unwrap();
    let now = a.file(id);
    assert_eq!(now, "Lucy/Mirror Lake/01 Glass.wav");
    assert_eq!(std::fs::read(a.root.join(&now)).unwrap(), before);
    a.ok("POST", &format!("/metadata/{id}/undo"), Value::Null)
        .await;
    a.follow();
    assert_eq!(a.file(id), "loose/a.wav");
}

#[tokio::test]
async fn artists_changed_before_murmur_kept_picks_name_the_folder() {
    let a = Api::new(&[Song {
        album_artist: Some("Otuka"),
        ..PLAIN
    }]);
    let id = a.id("Glass");
    a.db.conn()
        .execute_batch(
            "CREATE TABLE artist_lookups (key TEXT, mbid TEXT);
             INSERT INTO artist_lookups VALUES ('local:tylerthecreator', 'x');",
        )
        .unwrap();
    tracks::rename(&a.db.conn(), id, "Glass", Some("Tyler, The Creator, Key")).unwrap();
    let v = a
        .ok(
            "POST",
            "/organize/preview",
            json!({ "scope": { "kind": "library" }, "pattern": "{artist}/{title}" }),
        )
        .await;
    let to = v["items"][0]["to"].as_str().unwrap().replace('\\', "/");
    assert!(to.ends_with("/Tyler, The Creator/Glass.wav"), "{to}");
}
