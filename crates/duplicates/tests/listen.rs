//! Listening to files with the real ffmpeg, on files made here.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use murmur_core::module::BoxFuture;
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{Database, Tools};
use murmur_duplicates::matching::Certainty;
use murmur_duplicates::{video, Duplicates};
use serde_json::Value;

struct Offline;
impl video::Site for Offline {
    fn player(&self, _: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { anyhow::bail!("offline") })
    }
    fn search(&self, _: String, _: Option<&'static str>) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { anyhow::bail!("offline") })
    }
}

/// Knows the video, but its search says "No results" (it's been asked too much).
struct Tired;
impl video::Site for Tired {
    fn player(&self, id: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move {
            Ok(
                serde_json::json!({ "contents": [{ "playlistPanelVideoRenderer": {
                    "videoId": id,
                    "title": { "runs": [{ "text": "Moon" }] },
                    "longBylineText": { "runs": [{ "text": "Otuka" }, { "text": " • " }, { "text": "9 views" }] },
                }}]}),
            )
        })
    }
    fn search(&self, _: String, _: Option<&'static str>) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { Ok(serde_json::json!({ "contents": [] })) })
    }
}

#[tokio::test]
async fn an_empty_search_is_not_taken_for_an_answer() {
    assert!(video::check(&Tired, "aaaaaaaaaaa").await.is_err());
}

fn ffmpeg(args: &[&str], out: &Path) -> bool {
    Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(out)
        .status()
        .is_ok_and(|s| s.success())
}

#[tokio::test]
async fn files_of_one_recording_are_found_whatever_their_names() {
    let dir = tempfile::tempdir().unwrap();
    let f = |n: &str| dir.path().join(n);
    // A made-up tune: notes that change, so there's something to tell apart.
    let tune = |a: u32, b: u32| {
        format!("aevalsrc='0.4*sin(2*PI*t*(220+40*mod(floor(t*2)*{a},11)))+0.3*sin(2*PI*t*(330+55*mod(floor(t*3)*{b},7)))':d=60")
    };
    if !ffmpeg(&["-f", "lavfi", "-i", &tune(5, 3)], &f("one.wav")) {
        eprintln!("skipped: no ffmpeg here");
        return;
    }
    assert!(ffmpeg(&["-f", "lavfi", "-i", &tune(7, 5)], &f("other.wav")));
    let one = f("one.wav");
    assert!(ffmpeg(
        &["-i", one.to_str().unwrap(), "-b:a", "96k"],
        &f("two.mp3")
    ));
    let before: Vec<Vec<u8>> = ["one.wav", "two.mp3", "other.wav"]
        .iter()
        .map(|n| std::fs::read(f(n)).unwrap())
        .collect();

    let db = Arc::new(Database::open_in_memory().unwrap());
    let add = |title: &str, path: PathBuf| {
        tracks::insert_or_get(
            &db.conn(),
            &NewTrack {
                source: "local".into(),
                title: title.into(),
                file_path: Some(path.to_string_lossy().into()),
                duration: Some(60.0),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id
    };
    let a = add("Track 01", f("one.wav"));
    let b = add("moon final", f("two.mp3"));
    add("Something else", f("other.wav"));
    let d = Duplicates::with_site(db.clone(), Tools::path_only(), Arc::new(Offline)).unwrap();
    assert!(d.groups().unwrap().is_empty());
    assert_eq!(d.sound_status().unwrap().waiting, 3);

    d.listen().await.unwrap();
    for _ in 0..600 {
        if !d.sound_status().unwrap().progress.running {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let s = d.sound_status().unwrap();
    assert_eq!((s.waiting, s.progress.error), (0, None));

    let groups = d.groups().unwrap();
    assert_eq!(groups.len(), 1);
    let ids: Vec<i64> = groups[0].songs.iter().map(|s| s.track.id).collect();
    assert_eq!(ids, [a, b]);
    // Names that don't agree at all: the user decides.
    assert_eq!(groups[0].certainty, Certainty::Maybe);
    // The lossless one.
    assert_eq!(groups[0].keep, a);
    assert!(groups[0].songs[0].file.lossless);
    // The files were only read.
    let after: Vec<Vec<u8>> = ["one.wav", "two.mp3", "other.wav"]
        .iter()
        .map(|n| std::fs::read(f(n)).unwrap())
        .collect();
    assert!(before == after);
}

#[tokio::test]
async fn a_site_that_does_not_answer_ends_the_check() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    for i in 0..5 {
        tracks::insert_or_get(
            &db.conn(),
            &NewTrack {
                source: "youtube".into(),
                source_id: Some(format!("aaaaaaaaaa{i}")),
                title: format!("Song {i}"),
                ..Default::default()
            },
        )
        .unwrap();
    }
    let d = Duplicates::with_site(db, Tools::path_only(), Arc::new(Offline)).unwrap();
    d.check_videos().unwrap();
    for _ in 0..200 {
        if !d.video_status().unwrap().progress.running {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let s = d.video_status().unwrap();
    assert!(s.progress.error.unwrap().contains("isn't answering"));
    assert_eq!(s.waiting, 5);
}
