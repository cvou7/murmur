//! The tag editor end to end, on files made in a temporary folder.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use lofty::prelude::*;
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{Database, Module};
use murmur_library::Library;
use murmur_tag_editor::TagEditor;
use serde_json::{json, Value};
use tower::ServiceExt;

/// Two seconds of silence.
fn write_wav(path: &Path) {
    let len = 32_000u32;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&8000u32.to_le_bytes());
    b.extend_from_slice(&16000u32.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&len.to_le_bytes());
    b.resize(b.len() + len as usize, 0);
    std::fs::write(path, b).unwrap();
}

struct Setup {
    dir: tempfile::TempDir,
    db: Arc<Database>,
    editor: TagEditor,
}

impl Setup {
    fn new() -> Setup {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("murmur.db")).unwrap());
        let editor = TagEditor::with_db(db.clone()).unwrap();
        Setup { dir, db, editor }
    }

    fn song(&self, title: &str, file: Option<&Path>) -> i64 {
        let t = NewTrack {
            source: if file.is_some() { "local" } else { "youtube" }.into(),
            title: title.into(),
            file_path: file.map(|p| p.display().to_string()),
            ..Default::default()
        };
        tracks::insert_or_get(&self.db.conn(), &t).unwrap().0.id
    }

    fn wav(&self, name: &str) -> (PathBuf, i64) {
        let folder = self.dir.path().join("music");
        std::fs::create_dir_all(&folder).unwrap();
        let p = folder.join(name);
        write_wav(&p);
        let id = self.song(name, Some(&p));
        (p, id)
    }

    async fn call(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = self.editor.router().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn save(&self, ids: &[i64], changes: Value) -> (StatusCode, Value) {
        self.call(
            "POST",
            "/save",
            json!({ "track_ids": ids, "changes": changes }),
        )
        .await
    }

    async fn undo(&self, batch: &Value) -> (StatusCode, Value) {
        let uri = format!("/batch/{}/undo", batch.as_str().unwrap());
        self.call("POST", &uri, json!({})).await
    }

    async fn one(&self, id: i64) -> Value {
        let (s, v) = self
            .call("GET", &format!("/songs?ids={id}"), json!({}))
            .await;
        assert_eq!(s, StatusCode::OK);
        v["songs"][0].clone()
    }
}

#[tokio::test]
async fn saving_changes_the_file_and_the_app_and_undo_puts_both_back() {
    let s = Setup::new();
    let (p, id) = s.wav("a.wav");
    let original = std::fs::read(&p).unwrap();
    assert_eq!(s.one(id).await["state"], "file");
    assert_eq!(s.one(id).await["last_edit"], Value::Null);

    let (st, v) = s
        .save(
            &[id],
            json!({ "title": " New  name ", "artist": "Tyler, the Creator; Frank Ocean",
                    "album": "Album", "album_artist": "Tyler, the Creator", "track": "03",
                    "track_total": "12", "date": "2017-07-21", "genre": "Rap; Soul" }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let now = s.one(id).await;
    assert_eq!(now["title"], "New name");
    assert_eq!(now["artist"], "Tyler, the Creator, Frank Ocean");
    assert_eq!(now["album"], "Album");
    assert_eq!(now["released"], "2017-07-21");
    assert_eq!(
        now["tags"],
        json!({ "title": "New name", "artist": "Tyler, the Creator; Frank Ocean",
                "album": "Album", "album_artist": "Tyler, the Creator", "track": "3",
                "track_total": "12", "date": "2017-07-21", "genre": "Rap; Soul" })
    );
    assert_eq!(now["last_edit"]["can_undo"], true);

    let (st, _) = s.undo(&v["batch"]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(std::fs::read(&p).unwrap(), original);
    let now = s.one(id).await;
    assert_eq!(now["title"], "a.wav");
    assert_eq!(now["artist"], Value::Null);
    assert_eq!(now["released"], Value::Null);
    // Only once.
    assert_eq!(s.undo(&v["batch"]).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn edits_are_undone_last_one_first() {
    let s = Setup::new();
    let (p, id) = s.wav("a.wav");
    let original = std::fs::read(&p).unwrap();
    let (_, first) = s.save(&[id], json!({ "genre": "Rap" })).await;
    let after_first = std::fs::read(&p).unwrap();
    let (_, second) = s.save(&[id], json!({ "genre": null, "disc": "2" })).await;
    assert_eq!(s.undo(&first["batch"]).await.0, StatusCode::CONFLICT);
    assert_eq!(s.undo(&second["batch"]).await.0, StatusCode::OK);
    assert_eq!(std::fs::read(&p).unwrap(), after_first);
    // Now the file is as the first one left it, so that goes back too.
    assert_eq!(s.undo(&first["batch"]).await.0, StatusCode::OK);
    assert_eq!(std::fs::read(&p).unwrap(), original);
}

#[tokio::test]
async fn a_file_changed_since_is_left_alone() {
    let s = Setup::new();
    let (p, id) = s.wav("a.wav");
    let (_, v) = s.save(&[id], json!({ "title": "New" })).await;
    std::fs::write(&p, b"another program's").unwrap();
    assert_eq!(s.one(id).await["last_edit"]["can_undo"], false);
    let (st, e) = s.undo(&v["batch"]).await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert!(e["error"].as_str().unwrap().contains("changed since"));
    assert_eq!(std::fs::read(&p).unwrap(), b"another program's");
}

#[tokio::test]
async fn songs_without_a_file_are_refused() {
    let s = Setup::new();
    let streaming = s.song("Stream", None);
    let (p, gone) = s.wav("gone.wav");
    std::fs::remove_file(&p).unwrap();
    assert_eq!(s.one(streaming).await["state"], "streaming");
    for id in [streaming, gone, 999] {
        let (st, _) = s.save(&[id], json!({ "album": "X" })).await;
        assert_eq!(st, StatusCode::CONFLICT);
    }
    assert_eq!(s.one(streaming).await["album"], Value::Null);
}

#[tokio::test]
async fn what_is_typed_is_checked_before_anything_is_written() {
    let s = Setup::new();
    let (p, a) = s.wav("a.wav");
    let (_, b) = s.wav("b.wav");
    let original = std::fs::read(&p).unwrap();
    for (ids, changes) in [
        (vec![a], json!({ "title": "  " })),
        (vec![a], json!({ "track": "three" })),
        (vec![a], json!({ "date": "last year" })),
        (
            vec![a],
            json!({ "album": "Fine", "comment": "no such box" }),
        ),
        (vec![a], json!({})),
        (vec![a, b], json!({ "title": "Both" })),
        (vec![], json!({ "album": "X" })),
    ] {
        let (st, _) = s.save(&ids, changes.clone()).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{changes}");
    }
    assert_eq!(std::fs::read(&p).unwrap(), original);
}

#[tokio::test]
async fn several_songs_are_saved_and_undone_together() {
    let s = Setup::new();
    let (pa, a) = s.wav("a.wav");
    let (_, b) = s.wav("b.wav");
    let streaming = s.song("Stream", None);
    let original = std::fs::read(&pa).unwrap();
    let (st, v) = s
        .save(&[a, b, streaming], json!({ "album": "Together" }))
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["saved"], json!([a, b]));
    assert_eq!(v["failed"][0]["track_id"], streaming);
    assert_eq!(s.one(a).await["title"], "a.wav", "titles stay");
    let (_, u) = s.undo(&v["batch"]).await;
    assert_eq!(u["undone"], json!([a, b]));
    assert_eq!(std::fs::read(&pa).unwrap(), original);
}

#[tokio::test]
async fn the_next_scan_does_not_take_the_file_as_changed() {
    let s = Setup::new();
    let folder = s.dir.path().join("music");
    std::fs::create_dir_all(&folder).unwrap();
    write_wav(&folder.join("a.wav"));
    let library = Library::new(s.db.clone(), vec![folder.clone()]);
    let scan = || {
        library.scan_now();
        // The scan writes paths the Windows way; this runs on Linux too.
        if !cfg!(windows) {
            s.db.conn()
                .execute(
                    r"UPDATE tracks SET file_path = replace(file_path, '\', '/')",
                    [],
                )
                .unwrap();
        }
    };
    scan();
    let id: i64 =
        s.db.conn()
            .query_row("SELECT id FROM tracks", [], |r| r.get(0))
            .unwrap();
    // A name picked in the app only, as Look up metadata does.
    tracks::rename(&s.db.conn(), id, "Picked in the app", Some("Someone")).unwrap();
    let (st, v) = s.save(&[id], json!({ "genre": "Jazz" })).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    scan();
    assert_eq!(s.one(id).await["title"], "Picked in the app");
    s.undo(&v["batch"]).await;
    scan();
    assert_eq!(s.one(id).await["title"], "Picked in the app");
}

fn ffmpeg(args: &[&str]) -> String {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .output()
        .expect("ffmpeg");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Every tag the editor doesn't show, and the pictures, by file.
fn others(p: &Path) -> (Vec<String>, Vec<Vec<u8>>) {
    let f = lofty::read_from_path(p).unwrap();
    let t = f.primary_tag().unwrap();
    let shown = [
        ItemKey::TrackTitle,
        ItemKey::TrackArtist,
        ItemKey::TrackArtists,
        ItemKey::AlbumTitle,
        ItemKey::RecordingDate,
        ItemKey::Year,
        ItemKey::TrackNumber,
        ItemKey::TrackTotal,
        ItemKey::Genre,
    ];
    let mut kept: Vec<String> = t
        .items()
        .filter(|i| !shown.contains(&i.key()))
        .map(|i| format!("{i:?}"))
        .collect();
    kept.sort();
    let pictures = t.pictures().iter().map(|p| p.data().to_vec()).collect();
    (kept, pictures)
}

/// Needs ffmpeg: `cargo test -p murmur-tag-editor -- --ignored`.
#[tokio::test]
#[ignore = "needs ffmpeg"]
async fn every_format_keeps_its_sound_cover_and_other_tags() {
    let s = Setup::new();
    let folder = s.dir.path().join("music");
    std::fs::create_dir_all(&folder).unwrap();
    let cover = s.dir.path().join("cover.png");
    let cover = cover.to_str().unwrap();
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=red:s=64x64",
        "-frames:v",
        "1",
        cover,
    ]);
    let art: &[&str] = &[
        "-i",
        cover,
        "-map",
        "0",
        "-map",
        "1",
        "-disposition:v",
        "attached_pic",
        "-c:v",
        "copy",
    ];
    for (name, extra) in [
        ("v24.mp3", [art, &["-id3v2_version", "4"]].concat()),
        ("v23.mp3", [art, &["-id3v2_version", "3"]].concat()),
        ("v1.mp3", vec!["-id3v2_version", "0", "-write_id3v1", "1"]),
        ("a.flac", art.to_vec()),
        ("a.m4a", art.to_vec()),
        ("a.opus", vec![]),
        ("a.ogg", vec!["-c:a", "libvorbis"]),
        ("a.wav", vec!["-write_id3v2", "1"]),
        ("plain.wav", vec!["-map_metadata", "-1"]),
    ] {
        let p = folder.join(name);
        let path = p.to_str().unwrap();
        let mut args = vec!["-f", "lavfi", "-i", "sine=440:d=3:r=48000"];
        args.extend(&extra);
        args.extend([
            "-metadata",
            "title=Old",
            "-metadata",
            "artist=Somebody",
            "-metadata",
            "comment=Keep me",
            "-metadata",
            "composer=Writer",
            "-metadata",
            "TSRC=USRC17607839",
            path,
        ]);
        ffmpeg(&args);
        let sound = |p: &str| ffmpeg(&["-i", p, "-map", "0:a", "-c", "copy", "-f", "md5", "-"]);
        let (original, sound_before) = (std::fs::read(&p).unwrap(), sound(path));
        let had = lofty::read_from_path(&p).unwrap().primary_tag().is_some();
        let kept = had.then(|| others(&p));
        let id = s.song(name, Some(&p));
        let (st, v) = s
            .save(
                &[id],
                json!({ "title": "新しい Ünï", "artist": "A; B", "album": "Al", "album_artist": "AA",
                        "track": "3", "track_total": "9", "disc": "1", "disc_total": "2",
                        "date": "2020-02-03", "genre": "Rap; Soul" }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "{name}: {v}");
        assert_eq!(sound(path), sound_before, "{name}: the sound changed");
        // Taking the new ones away again leaves what the file had.
        let (st, e) = s
            .save(
                &[id],
                json!({ "album_artist": null, "disc": null, "disc_total": null }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "{name}: {e}");
        if let Some(kept) = kept {
            assert_eq!(others(&p), kept, "{name}");
        }
        if name == "v23.mp3" {
            assert_eq!(&std::fs::read(&p).unwrap()[..4], b"ID3\x03");
        }
        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "format_tags:stream_tags",
                path,
            ])
            .output()
            .unwrap();
        let probe = String::from_utf8_lossy(&probe.stdout).into_owned();
        assert!(probe.contains("新しい Ünï"), "{name}: {probe}");
        println!("{name}\n{probe}");
        s.undo(&e["batch"]).await;
        assert_eq!(s.undo(&v["batch"]).await.0, StatusCode::OK, "{name}");
        assert_eq!(std::fs::read(&p).unwrap(), original, "{name}");
    }
}
