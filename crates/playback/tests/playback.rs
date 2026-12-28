//! The playback module through its HTTP routes.
//!
//! The first tests need no mpv: queue editing, saving and link checks work
//! without it. The last ones play real files through mpv with a silent audio
//! output, and are skipped where mpv isn't installed.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
#[cfg(unix)]
use murmur_core::module::BoxFuture;
#[cfg(unix)]
use murmur_core::related::{Related, RelatedSlot, RelatedSong, Seed};
use murmur_core::sound::Sound;
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{Database, Module};
use murmur_playback::{Playback, PlaybackConfig};
use serde_json::{json, Value};
use tower::ServiceExt;

fn no_mpv() -> PlaybackConfig {
    PlaybackConfig {
        mpv: "/definitely/not/here/mpv".into(),
        yt_dlp: "/definitely/not/here/yt-dlp".into(),
        ffmpeg: Some("/definitely/not/here/ffmpeg".into()),
        ..Default::default()
    }
}

fn add_track(db: &Database, dir: &Path, name: &str, secs: f64) -> i64 {
    let path = dir.join(format!("{name}.wav"));
    murmur_playback::testing::write_wav(&path, secs, 0.1);
    let (t, _) = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some(format!("{name:_<11}")),
            source_url: Some(format!("https://www.youtube.com/watch?v={name:_<11}")),
            title: name.into(),
            artist: Some("Tester".into()),
            file_path: Some(path.display().to_string()),
            format: Some("wav".into()),
            ..Default::default()
        },
    )
    .unwrap();
    t.id
}

async fn call(p: &Playback, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(b) => {
            req = req.header("content-type", "application/json");
            Body::from(b.to_string())
        }
        None => Body::empty(),
    };
    let res = p.router().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let v = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, v)
}

async fn state(p: &Playback) -> Value {
    call(p, "GET", "/state", None).await.1
}

fn titles(state: &Value) -> Vec<String> {
    state["queue"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap_or("").to_string())
        .collect()
}

#[tokio::test]
async fn queue_edits_work_without_mpv_and_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("t.db");
    let db = Arc::new(Database::open(&db_path).unwrap());
    let ids: Vec<i64> = ["a", "b", "c", "d"]
        .iter()
        .map(|n| add_track(&db, dir.path(), n, 1.0))
        .collect();

    let p = Playback::start_with(db.clone(), no_mpv()).await.unwrap();
    let (status, err) = call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": ids[0]}, {"track_id": ids[1]}], "start": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let msg = err["error"].as_str().unwrap();
    assert!(msg.starts_with("mpv was not found"), "{msg}");

    // The queue was set even though nothing could play.
    let s = state(&p).await;
    assert_eq!(titles(&s), ["a", "b"]);
    assert_eq!(s["index"], 1);
    assert_eq!(s["playing"], false);
    assert!(s["error"]
        .as_str()
        .unwrap()
        .starts_with("Mpv was not found"));

    let (st, _) = call(
        &p,
        "POST",
        "/queue/add",
        Some(json!({"items": [{"track_id": ids[3]}]})),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    call(
        &p,
        "POST",
        "/queue/next",
        Some(json!({"items": [{"track_id": ids[2]}]})),
    )
    .await;
    assert_eq!(titles(&state(&p).await), ["a", "b", "c", "d"]);

    let s = state(&p).await;
    let uid_of = |t: &str| {
        s["queue"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"] == t)
            .unwrap()["uid"]
            .as_u64()
            .unwrap()
    };
    call(
        &p,
        "POST",
        "/queue/move",
        Some(json!({"uid": uid_of("d"), "to": 0})),
    )
    .await;
    assert_eq!(titles(&state(&p).await), ["d", "a", "b", "c"]);
    let (st, e) = call(
        &p,
        "POST",
        "/queue/remove",
        Some(json!({"uid": uid_of("b")})),
    )
    .await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "the current song can't be removed"
    );
    assert!(e["error"].as_str().unwrap().contains("skip it instead"));
    call(
        &p,
        "POST",
        "/queue/remove",
        Some(json!({"uid": uid_of("a")})),
    )
    .await;
    call(&p, "POST", "/repeat", Some(json!({"mode": "all"}))).await;
    call(&p, "POST", "/volume", Some(json!({"volume": 35}))).await;
    call(&p, "POST", "/seek", Some(json!({"position": 0.5}))).await;
    let before = state(&p).await;
    assert_eq!(titles(&before), ["d", "b", "c"]);
    assert_eq!(before["current"]["title"], "b");
    p.shutdown().await;
    drop(p);

    // A new backend on the same database picks up where this one stopped.
    let p = Playback::start_with(db, no_mpv()).await.unwrap();
    let after = state(&p).await;
    assert_eq!(titles(&after), ["d", "b", "c"]);
    assert_eq!(after["current"]["title"], "b");
    assert_eq!(after["position"], 0.5);
    assert_eq!(after["repeat"], "all");
    assert_eq!(after["volume"], 35.0);
    assert_eq!(after["queue"], before["queue"]);

    call(&p, "POST", "/queue/clear", None).await;
    assert_eq!(titles(&state(&p).await), ["b"]);
}

#[tokio::test]
async fn the_rest_of_a_list_joins_only_the_play_it_belongs_to() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let a = add_track(&db, dir.path(), "a", 1.0);
    let b = add_track(&db, dir.path(), "b", 1.0);
    let p = Playback::start_with(db, no_mpv()).await.unwrap();
    let one = |id: i64| json!([{ "track_id": id }]);
    let add = |of: u64| json!({ "items": [{ "track_id": b }], "of": of });

    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": one(a), "more": 7 })),
    )
    .await;
    call(&p, "POST", "/queue/add", Some(add(7))).await;
    assert_eq!(titles(&state(&p).await), ["a", "b"]);
    // Another list's rest, and one from before something else played.
    call(&p, "POST", "/queue/add", Some(add(8))).await;
    call(&p, "POST", "/play", Some(json!({ "items": one(a) }))).await;
    call(&p, "POST", "/queue/add", Some(add(7))).await;
    assert_eq!(titles(&state(&p).await), ["a"]);
    // Clearing the queue ends it too.
    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": one(a), "more": 9 })),
    )
    .await;
    call(&p, "POST", "/queue/clear", None).await;
    let left = titles(&state(&p).await);
    call(&p, "POST", "/queue/add", Some(add(9))).await;
    assert_eq!(titles(&state(&p).await), left);
}

#[tokio::test]
async fn stream_links_follow_the_download_rules() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let p = Playback::start_with(db.clone(), no_mpv()).await.unwrap();

    for bad in [
        "https://evil.example/watch?v=dQw4w9WgXcQ",
        "https://www.youtube.com/playlist?list=PL123",
        "https://soundcloud.com/artist/sets/album",
        "file:///C:/Windows/system.ini",
        "--exec=calc",
    ] {
        let (st, e) = call(
            &p,
            "POST",
            "/queue/add",
            Some(json!({"items": [{"url": bad}]})),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{bad}: {e}");
    }
    assert!(state(&p).await["queue"].as_array().unwrap().is_empty());

    // Tracking parameters are dropped before anything is stored.
    let (st, _) = call(
        &p,
        "POST",
        "/queue/add",
        Some(json!({"items": [{"url": "https://soundcloud.com/Artist/Track-Name?si=abc&utm_source=x"}]})),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let s = state(&p).await;
    assert_eq!(s["queue"][0]["kind"], "stream");
    assert_eq!(
        s["queue"][0]["url"],
        "https://soundcloud.com/artist/track-name"
    );

    // A link to a song already in the library plays the local file.
    let id = add_track(&db, dir.path(), "localsong", 1.0);
    call(
        &p,
        "POST",
        "/queue/add",
        Some(json!({"items": [{"url": "https://youtu.be/localsong__?si=share"}]})),
    )
    .await;
    let s = state(&p).await;
    assert_eq!(s["queue"][1]["kind"], "track");
    assert_eq!(s["queue"][1]["track_id"], id);

    let (st, _) = call(
        &p,
        "POST",
        "/queue/add",
        Some(json!({"items": [{"track_id": 1, "url": "https://youtu.be/x"}]})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "one or the other");
    let (st, _) = call(
        &p,
        "POST",
        "/queue/add",
        Some(json!({"items": [{"track_id": 9999}]})),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn streaming_library_entries_and_search_hints_play_as_streams() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let p = Playback::start_with(db.clone(), no_mpv()).await.unwrap();
    // In the library from search, not downloaded yet.
    let (t, _) = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "soundcloud".into(),
            source_id: Some("42".into()),
            source_url: Some("https://soundcloud.com/a/b".into()),
            title: "Streamed".into(),
            artist: Some("A".into()),
            duration: Some(90.0),
            cover_url: Some("https://i1.sndcdn.com/x.jpg".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let (st, e) = call(
        &p,
        "POST",
        "/queue/add",
        Some(json!({"items": [
            {"track_id": t.id},
            {"url": "https://music.youtube.com/watch?v=LUjGtyYEi90", "title": "Weird Fishes",
             "artist": "Radiohead", "cover_url": "https://lh3.googleusercontent.com/x", "duration": 319.0,
             "pages": {"artist": {"site": "youtube", "id": "UCr_iyUANcn9OX_yy9piYoLw"},
                       "release": {"site": "youtube", "id": "MPREb_R6C9lU4QEg2"}}},
            {"url": "https://youtu.be/dQw4w9WgXcQ", "cover_url": "http://not-https.example/x.jpg"},
        ]})),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
    let s = state(&p).await;
    let q = s["queue"].as_array().unwrap();
    assert_eq!(q[0]["kind"], "stream");
    assert_eq!(q[0]["url"], "https://soundcloud.com/a/b");
    assert_eq!(q[0]["title"], "Streamed");
    assert_eq!(q[0]["cover_url"], "https://i1.sndcdn.com/x.jpg");
    assert_eq!(q[1]["title"], "Weird Fishes");
    assert_eq!(q[1]["artist"], "Radiohead");
    assert_eq!(q[1]["duration"], 319.0);
    assert_eq!(q[2]["cover_url"], Value::Null);
    // The player keeps where the song links to, for the UI.
    assert_eq!(q[1]["pages"]["release"]["id"], "MPREb_R6C9lU4QEg2");
    assert_eq!(q[1]["pages"]["artist"]["id"], "UCr_iyUANcn9OX_yy9piYoLw");
    assert_eq!(q[2].get("pages"), None);
}

// ----- With mpv -------------------------------------------------------------

fn with_mpv() -> Option<PlaybackConfig> {
    murmur_core::process::find_program("mpv")?;
    Some(PlaybackConfig {
        audio_output: Some("null".into()),
        ..Default::default()
    })
}

/// Polls the state until `f` holds, for up to ten seconds.
async fn wait_for(p: &Playback, what: &str, f: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..200 {
        let s = state(p).await;
        if f(&s) {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}: {}", state(p).await);
}

#[tokio::test]
async fn plays_through_the_queue_gaplessly_with_mpv() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let a = add_track(&db, dir.path(), "first", 1.0);
    let b = add_track(&db, dir.path(), "second", 1.0);
    let p = Playback::start_with(db, cfg).await.unwrap();

    let (st, e) = call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}, {"track_id": b}] })),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
    wait_for(&p, "first song playing", |s| {
        s["playing"] == true && s["current"]["title"] == "first"
    })
    .await;
    // mpv moves to the preloaded song by itself; the queue follows.
    wait_for(&p, "second song", |s| s["current"]["title"] == "second").await;
    let end = wait_for(&p, "the end of the queue", |s| s["playing"] == false).await;
    assert_eq!(end["index"], 1);
    assert!(end["error"].is_null(), "{end}");
    p.shutdown().await;
}

#[tokio::test]
async fn announces_now_playing_and_a_counted_play_for_other_modules_with_mpv() {
    use murmur_core::listens::{ListenBus, ListenEvent};
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    // 30 seconds is the shortest song that counts; a quarter of it is enough.
    let a = add_track(&db, dir.path(), "announced", 30.0);
    let bus = ListenBus::default();
    let mut rx = bus.subscribe();
    let p = Playback::start_with_bus(db, cfg, murmur_core::Tools::path_only(), bus)
        .await
        .unwrap();
    let (st, e) = call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}] })),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
    let mut now_playing = 0;
    let played = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            match rx.recv().await.unwrap() {
                ListenEvent::NowPlaying(s) => {
                    assert_eq!(
                        (s.title.as_deref(), s.artist.as_deref()),
                        (Some("announced"), Some("Tester"))
                    );
                    now_playing += 1;
                }
                ListenEvent::Played(s) => break s,
                // Pausing and stopping are for presence-style modules.
                ListenEvent::Paused | ListenEvent::Resumed { .. } | ListenEvent::Stopped => {}
            }
        }
    })
    .await
    .expect("a play within 30 seconds");
    assert_eq!(
        now_playing, 1,
        "now playing is announced once, before the play"
    );
    assert_eq!(played.track_id, Some(a));
    assert!(played.started > 1_700_000_000);
    p.shutdown().await;
}

/// Waits for the next listen event named `want` ("now", "paused", "resumed").
async fn next(
    rx: &mut tokio::sync::broadcast::Receiver<murmur_core::listens::ListenEvent>,
    want: &str,
) -> Result<(), tokio::time::error::Elapsed> {
    use murmur_core::listens::ListenEvent;
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let name = match rx.recv().await.unwrap() {
                ListenEvent::NowPlaying(_) => "now",
                ListenEvent::Paused => "paused",
                ListenEvent::Resumed { .. } => "resumed",
                _ => continue,
            };
            if name == want {
                return;
            }
        }
    })
    .await
}

#[tokio::test]
async fn pausing_and_resuming_from_the_app_tell_the_listen_bus() {
    use murmur_core::listens::ListenBus;
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let a = add_track(&db, dir.path(), "pausable", 30.0);
    let bus = ListenBus::default();
    let mut rx = bus.subscribe();
    let p = Playback::start_with_bus(db, cfg, murmur_core::Tools::path_only(), bus)
        .await
        .unwrap();
    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}] })),
    )
    .await;
    next(&mut rx, "now").await.expect("announced");
    call(&p, "POST", "/pause", None).await;
    next(&mut rx, "paused").await.expect("told it paused");
    call(&p, "POST", "/play", None).await;
    next(&mut rx, "resumed").await.expect("told it resumed");
    p.shutdown().await;
}

#[tokio::test]
async fn previous_restarts_after_three_seconds_and_resume_works_with_mpv() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let a = add_track(&db, dir.path(), "one", 20.0);
    let b = add_track(&db, dir.path(), "two", 20.0);
    let p = Playback::start_with(db.clone(), cfg.clone()).await.unwrap();

    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}, {"track_id": b}], "start": 1 })),
    )
    .await;
    wait_for(&p, "playing", |s| {
        s["playing"] == true && s["loading"] == false
    })
    .await;
    // Anything that moves with the music waits for this.
    wait_for(&p, "sound coming out", |s| s["sounding"] == true).await;

    call(&p, "POST", "/seek", Some(json!({"position": 8.0}))).await;
    wait_for(&p, "seeked", |s| s["position"].as_f64().unwrap() >= 8.0).await;
    call(&p, "POST", "/previous", None).await;
    let s = wait_for(&p, "restarted", |s| s["position"].as_f64().unwrap() < 3.0).await;
    assert_eq!(s["current"]["title"], "two", "more than 3 s in: same song");

    call(&p, "POST", "/previous", None).await;
    wait_for(&p, "previous song", |s| s["current"]["title"] == "one").await;

    call(&p, "POST", "/seek", Some(json!({"position": 6.0}))).await;
    call(&p, "POST", "/pause", None).await;
    let paused = wait_for(&p, "paused", |s| s["playing"] == false).await;
    assert_eq!(paused["sounding"], false);
    p.shutdown().await;
    drop(p);

    // After a restart, play resumes in the same song at the same place.
    let p = Playback::start_with(db, cfg).await.unwrap();
    let s = state(&p).await;
    assert_eq!(s["current"]["title"], "one");
    let saved = s["position"].as_f64().unwrap();
    assert!(
        (saved - paused["position"].as_f64().unwrap()).abs() < 0.5,
        "{saved}"
    );
    call(&p, "POST", "/play", None).await;
    let s = wait_for(&p, "resumed", |s| {
        s["playing"] == true && s["loading"] == false
    })
    .await;
    assert!(s["position"].as_f64().unwrap() >= 5.5, "{s}");
    p.shutdown().await;
}

#[tokio::test]
async fn switching_songs_never_shows_the_last_songs_place_with_mpv() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let a = add_track(&db, dir.path(), "long", 20.0);
    let b = add_track(&db, dir.path(), "short", 5.0);
    let p = Playback::start_with(db, cfg).await.unwrap();

    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}, {"track_id": b}] })),
    )
    .await;
    wait_for(&p, "playing", |s| {
        s["playing"] == true && s["starting"] == false
    })
    .await;
    call(&p, "POST", "/seek", Some(json!({"position": 15.0}))).await;
    wait_for(&p, "seeked", |s| s["position"].as_f64().unwrap() >= 15.0).await;

    // Jump to the next song and watch every state until it has started:
    // the first song's place and length never show up as the second's.
    call(&p, "POST", "/next", None).await;
    let mut started = false;
    for _ in 0..2000 {
        let s = state(&p).await;
        if s["current"]["title"] == "short" {
            assert!(s["position"].as_f64().unwrap() < 3.0, "{s}");
            if let Some(d) = s["duration"].as_f64() {
                assert!(d < 6.0, "{s}");
            }
            if s["starting"] == false {
                started = true;
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        started,
        "the second song never started: {}",
        state(&p).await
    );
    p.shutdown().await;
}

#[tokio::test]
async fn where_a_queue_came_from_is_kept_and_checked() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("t.db");
    let db = Arc::new(Database::open(&db_path).unwrap());
    let a = add_track(&db, dir.path(), "a", 1.0);
    let p = Playback::start_with(db.clone(), no_mpv()).await.unwrap();
    let from = json!({"screen": "playlist", "playlist": {"id": 4, "name": "Mix"}});

    // Saved with the queue even when mpv can't play.
    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}], "from": from })),
    )
    .await;
    assert_eq!(state(&p).await["from"], from);

    // Not an object, or too big: refused, and the old one stays.
    let (st, _) = call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}], "from": "songs" })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let big = json!({"screen": "x".repeat(5000)});
    let (st, _) = call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}], "from": big })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(state(&p).await["from"], from);
    p.shutdown().await;

    // It survives a restart.
    let p = Playback::start_with(db.clone(), no_mpv()).await.unwrap();
    assert_eq!(state(&p).await["from"], from);

    // Playing without one, or a preview, forgets it.
    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}], "from": from })),
    )
    .await;
    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}], "preview": true, "from": from })),
    )
    .await;
    assert!(state(&p).await["from"].is_null());
    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}], "from": from })),
    )
    .await;
    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}] })),
    )
    .await;
    assert!(state(&p).await["from"].is_null());
    p.shutdown().await;
}

#[tokio::test]
async fn stop_after_and_devices_without_mpv() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let a = add_track(&db, dir.path(), "a", 1.0);
    let p = Playback::start_with(db, no_mpv()).await.unwrap();

    // Nothing in the queue: nothing to stop after.
    let (st, _) = call(&p, "POST", "/stop-after", Some(json!({"on": true}))).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}] })),
    )
    .await;
    let (st, e) = call(&p, "POST", "/stop-after", Some(json!({"on": true}))).await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
    assert_eq!(state(&p).await["stop_after"], true);
    call(&p, "POST", "/stop-after", Some(json!({"on": false}))).await;
    assert_eq!(state(&p).await["stop_after"], false);

    // Devices need mpv; without it they say so.
    let (st, _) = call(&p, "GET", "/devices", None).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    let (st, _) = call(&p, "POST", "/device", Some(json!({"name": "x"}))).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    let (st, _) = call(&p, "POST", "/device", Some(json!({"device": "x"}))).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    p.shutdown().await;
}

#[tokio::test]
async fn stop_after_this_song_stops_and_waits_on_the_next_with_mpv() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let a = add_track(&db, dir.path(), "first", 1.5);
    let b = add_track(&db, dir.path(), "second", 1.0);
    let p = Playback::start_with(db, cfg).await.unwrap();

    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}, {"track_id": b}] })),
    )
    .await;
    wait_for(&p, "first song playing", |s| {
        s["playing"] == true && s["current"]["title"] == "first"
    })
    .await;
    let (st, e) = call(&p, "POST", "/stop-after", Some(json!({"on": true}))).await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
    // Stops, with the next song ready and the switch off again.
    let end = wait_for(&p, "stopped", |s| {
        s["playing"] == false && s["stop_after"] == false
    })
    .await;
    assert_eq!(end["current"]["title"], "second", "{end}");
    assert_eq!(end["position"], 0.0);
    // Play goes on from there.
    call(&p, "POST", "/play", None).await;
    wait_for(&p, "second song playing", |s| {
        s["playing"] == true && s["current"]["title"] == "second"
    })
    .await;

    // Moving to another song turns it off.
    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}, {"track_id": b}] })),
    )
    .await;
    call(&p, "POST", "/stop-after", Some(json!({"on": true}))).await;
    call(&p, "POST", "/next", None).await;
    assert_eq!(state(&p).await["stop_after"], false);

    // Devices: mpv's own "auto" is left out; an unknown one is refused.
    let (st, d) = call(&p, "GET", "/devices", None).await;
    assert_eq!(st, StatusCode::OK, "{d}");
    assert!(d["devices"]
        .as_array()
        .unwrap()
        .iter()
        .all(|x| x["name"] != "auto"));
    assert!(d["chosen"].is_null());
    let (st, _) = call(&p, "POST", "/device", Some(json!({"name": "nope/none"}))).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, e) = call(&p, "POST", "/device", Some(json!({"name": null}))).await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
    p.shutdown().await;
}

#[tokio::test]
async fn a_song_whose_file_is_gone_streams_from_its_link_when_it_has_one() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let linked = add_track(&db, dir.path(), "linked", 1.0);
    std::fs::remove_file(dir.path().join("linked.wav")).unwrap();
    let (t, _) = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "local".into(),
            title: "alone".into(),
            file_path: Some(dir.path().join("alone.wav").display().to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    let p = Playback::start_with(db, no_mpv()).await.unwrap();

    // With a link it gets as far as asking mpv to stream (not installed here).
    let (_, e) = call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": linked}] })),
    )
    .await;
    let msg = e["error"].as_str().unwrap_or_default().to_string();
    assert!(
        !msg.contains("is missing"),
        "should have tried the link: {msg}"
    );
    // Queued as a stream, so its waveform is measured from the stream.
    let st = state(&p).await;
    assert_eq!(st["current"]["kind"], "stream", "{st}");
    // Without one, the file's absence is the answer.
    let (_, e) = call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": t.id}] })),
    )
    .await;
    assert!(
        e["error"]
            .as_str()
            .unwrap_or_default()
            .contains("is missing"),
        "{e}"
    );
    p.shutdown().await;
}

/// A stand-in for yt-dlp and the site: links whose id starts with "good"
/// resolve to a short tone served here; any other resolves to nothing.
#[cfg(unix)]
async fn fake_site(dir: &Path, cfg: PlaybackConfig) -> PlaybackConfig {
    fake_site_of(dir, cfg, 1.0).await
}

/// The same, with songs `secs` long.
#[cfg(unix)]
async fn fake_site_of(dir: &Path, mut cfg: PlaybackConfig, secs: f64) -> PlaybackConfig {
    use std::os::unix::fs::PermissionsExt;

    let wav = dir.join("tone.wav");
    murmur_playback::testing::write_wav(&wav, secs, 0.2);
    let bytes = std::fs::read(&wav).unwrap();
    let app = axum::Router::new().route(
        "/tone.wav",
        axum::routing::get(move || {
            let bytes = bytes.clone();
            async move { ([("content-type", "audio/wav")], bytes) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let script = dir.join("yt-dlp");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nfor last; do :; done\n[ \"$last\" = - ] && read -r last\ncase \"$last\" in\n\
             *v=good*) echo '{{\"url\":\"{base}/tone.wav\",\"title\":\"tone\"}}' ;;\n\
             *) echo '{{\"url\":\"{base}/missing\",\"title\":\"gone\"}}' ;;\nesac\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    cfg.yt_dlp = script.display().to_string();
    cfg
}

#[cfg(unix)]
fn streams(ids: &[&str]) -> Vec<Value> {
    ids.iter()
        .map(|id| json!({ "url": format!("https://www.youtube.com/watch?v={id}"), "title": id }))
        .collect()
}

#[cfg(unix)]
#[tokio::test]
async fn a_stream_that_wont_start_is_skipped_within_limits_with_mpv() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let cfg = fake_site(dir.path(), cfg).await;
    let p = Playback::start_with(db, cfg).await.unwrap();
    let play = |body: Value| call(&p, "POST", "/play", Some(body));
    let stopped = |s: &Value| s["playing"] == false && s["error"].is_string();

    // In a list, the bad one is passed over and the rest plays to the end.
    let (st, e) =
        play(json!({ "items": streams(&["good0000001", "bad00000001", "good0000002"]) })).await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
    let end = wait_for(&p, "the song after the bad one", |s| {
        s["index"] == 2 && s["playing"] == false
    })
    .await;
    assert!(end["error"].is_null(), "{end}");

    // Picked by hand, it stops there and says so.
    play(json!({ "items": streams(&["bad00000001", "good0000001"]), "picked": true })).await;
    let end = wait_for(&p, "a stop on the picked song", stopped).await;
    assert_eq!(end["index"], 0, "{end}");
    assert!(
        end["error"]
            .as_str()
            .unwrap()
            .contains("instead of skipping"),
        "{end}"
    );

    // Three failures running stop it, with a good song still to come.
    play(
        json!({ "items": streams(&["bad00000001", "bad00000002", "bad00000003", "good0000001"]) }),
    )
    .await;
    let end = wait_for(&p, "a stop after three", stopped).await;
    assert_eq!(end["index"], 2, "{end}");
    assert!(
        end["error"].as_str().unwrap().contains("3 songs in a row"),
        "{end}"
    );
    p.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_library_stream_that_wont_start_has_its_link_looked_at_next_with_mpv() {
    use murmur_core::track_sources;

    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let add = |id: &str| {
        let song = NewTrack {
            source: "youtube".into(),
            source_id: Some(id.into()),
            source_url: Some(format!("https://www.youtube.com/watch?v={id}")),
            title: id.into(),
            ..Default::default()
        };
        tracks::insert_or_get(&db.conn(), &song).unwrap().0.id
    };
    let (_first, bad) = (add("good0000001"), add("bad00000001"));
    let cfg = fake_site(dir.path(), cfg).await;
    let p = Playback::start_with(db.clone(), cfg).await.unwrap();
    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{ "track_id": bad }] })),
    )
    .await;
    wait_for(&p, "a stop", |s| s["error"].is_string()).await;
    let due = track_sources::next_due(&db.conn(), &[]).unwrap().unwrap();
    assert_eq!(due.0, bad);
    p.shutdown().await;
}

#[tokio::test]
async fn the_sound_settings_are_taken_by_mpv_before_and_during_songs() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let a = add_track(&db, dir.path(), "first", 3.0);
    let b = add_track(&db, dir.path(), "second", 1.0);
    let c = add_track(&db, dir.path(), "third", 1.0);
    let p = Playback::start_with(db, cfg).await.unwrap();
    let mut eq = [0.0; 10];
    eq[0] = 6.0;
    eq[5] = -4.0;
    let loud = Sound {
        eq: Some(eq),
        speed: 1.5,
        normalize: Some(true),
        target_lufs: -12.0,
        ..Sound::default()
    };
    p.engine().set_sound(loud.clone()).await;

    let items = json!({ "items": [{"track_id": a}, {"track_id": b}, {"track_id": c}] });
    let (st, e) = call(&p, "POST", "/play", Some(items)).await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
    let s = wait_for(&p, "first song playing", |s| s["sounding"] == true).await;
    assert_eq!(s["speed"], 1.5);
    // Everything off, then a different mix, while it plays.
    p.engine().set_sound(Sound::default()).await;
    p.engine()
        .set_sound(Sound {
            keep_pitch: false,
            speed: 2.0,
            normalize: Some(false),
            ..loud
        })
        .await;
    wait_for(&p, "the third song", |s| s["current"]["title"] == "third").await;
    let end = wait_for(&p, "the end of the queue", |s| s["playing"] == false).await;
    assert!(end["error"].is_null(), "{end}");
    p.shutdown().await;
}

// ----- Crossfade -----------------------------------------------------------

/// A player with a two second crossfade over five second songs.
async fn fading(
    names: &[&str],
    album: Option<&str>,
) -> Option<(tempfile::TempDir, Playback, Vec<Value>)> {
    let cfg = with_mpv()?;
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let ids: Vec<i64> = names
        .iter()
        .map(|n| add_track(&db, dir.path(), n, 5.0))
        .collect();
    if let Some(album) = album {
        db.conn()
            .execute("UPDATE tracks SET album = ?1", [album])
            .unwrap();
    }
    let p = Playback::start_with(db, cfg).await.unwrap();
    p.engine()
        .set_sound(Sound {
            crossfade: 2.0,
            ..Sound::default()
        })
        .await;
    let items = ids.iter().map(|id| json!({ "track_id": id })).collect();
    Some((dir, p, items))
}

async fn start(p: &Playback, items: &[Value]) {
    let (st, e) = call(p, "POST", "/play", Some(json!({ "items": items }))).await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
}

async fn until_fading(p: &Playback) {
    for _ in 0..300 {
        if p.engine().is_crossfading().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("no crossfade: {}", state(p).await);
}

/// Watches until the queue reaches `title`, and says whether it ever faded.
async fn faded_on_the_way_to(p: &Playback, title: &str) -> bool {
    let mut faded = false;
    for _ in 0..600 {
        faded |= p.engine().is_crossfading().await;
        if state(p).await["current"]["title"] == title {
            return faded || p.engine().is_crossfading().await;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never reached {title}: {}", state(p).await);
}

#[tokio::test]
async fn songs_fade_into_each_other_with_mpv() {
    let Some((_dir, p, items)) = fading(&["first", "second", "third"], None).await else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    start(&p, &items).await;
    until_fading(&p).await;
    // The next song is already the current one, near its start.
    let s = state(&p).await;
    assert_eq!(s["current"]["title"], "second", "{s}");
    assert!(s["position"].as_f64().unwrap() < 1.0, "{s}");
    assert!(faded_on_the_way_to(&p, "third").await);
    let end = wait_for(&p, "the end of the queue", |s| s["playing"] == false).await;
    assert!(end["error"].is_null(), "{end}");
    assert_eq!(end["index"], 2);
    assert!(!p.engine().is_crossfading().await);
    p.shutdown().await;
}

#[tokio::test]
async fn a_faded_song_counts_once_and_is_never_a_skip_with_mpv() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    // Songs under half a minute never count.
    let a = add_track(&db, dir.path(), "first", 32.0);
    let b = add_track(&db, dir.path(), "second", 32.0);
    let p = Playback::start_with(db.clone(), cfg).await.unwrap();
    p.engine()
        .set_sound(Sound {
            crossfade: 2.0,
            speed: 2.0,
            ..Sound::default()
        })
        .await;
    start(&p, &[json!({ "track_id": a }), json!({ "track_id": b })]).await;
    // Past a quarter of the song, then close to its end.
    wait_for(&p, "counted", |s| s["position"].as_f64() > Some(9.0)).await;
    call(&p, "POST", "/seek", Some(json!({ "position": 26.0 }))).await;
    until_fading(&p).await;
    wait_for(&p, "the second counted", |s| {
        s["position"].as_f64() > Some(10.0)
    })
    .await;
    let counts = call(&p, "GET", "/plays/counts", None).await.1["counts"].clone();
    assert_eq!(counts[a.to_string()], 1, "{counts}");
    assert_eq!(counts[b.to_string()], 1, "{counts}");
    let skips: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM playback_plays WHERE kind = 'skip'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(skips, 0);
    p.shutdown().await;
}

#[tokio::test]
async fn pausing_seeking_and_skipping_end_the_fade_with_mpv() {
    let Some((_dir, p, items)) = fading(&["first", "second", "third"], None).await else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    for (what, body, lands_on) in [
        ("/pause", None, "second"),
        ("/seek", Some(json!({ "position": 0.5 })), "second"),
        ("/next", None, "third"),
        ("/previous", None, "first"),
        ("/mute", Some(json!({ "muted": false })), "second"),
    ] {
        start(&p, &items).await;
        until_fading(&p).await;
        let (st, e) = call(&p, "POST", what, body).await;
        assert!(st.is_success(), "{what}: {e}");
        assert!(!p.engine().is_crossfading().await, "{what}");
        let s = wait_for(&p, what, |s| s["current"]["title"] == lands_on).await;
        assert!(s["error"].is_null(), "{what}: {s}");
        if what == "/pause" {
            // mpv's own report of the unpause can still be on its way in.
            wait_for(&p, "paused", |s| s["playing"] == false).await;
            call(&p, "POST", "/play", None).await;
        }
        wait_for(&p, "sound again", |s| s["sounding"] == true).await;
    }
    p.shutdown().await;
}

#[tokio::test]
async fn seeking_in_the_song_fading_out_goes_back_to_it_with_mpv() {
    let Some((_dir, p, items)) = fading(&["first", "second"], None).await else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    start(&p, &items).await;
    wait_for(&p, "the first song", |s| s["sounding"] == true).await;
    let first = state(&p).await["current"]["uid"].clone();
    until_fading(&p).await;
    assert_eq!(state(&p).await["current"]["title"], "second");
    // The click was on the first song's bar.
    let (st, e) = call(
        &p,
        "POST",
        "/seek",
        Some(json!({ "position": 1.0, "uid": first })),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
    let s = state(&p).await;
    assert_eq!(s["current"]["title"], "first", "{s}");
    assert!(!p.engine().is_crossfading().await);
    wait_for(&p, "on from there", |s| {
        s["sounding"] == true && s["position"].as_f64() > Some(1.3)
    })
    .await;
    // And the second still comes, faded into, when the first ends.
    assert!(faded_on_the_way_to(&p, "second").await);
    // A seek for a song that's gone does nothing.
    wait_for(&p, "the fade over", |s| s["fade"].is_null()).await;
    let before = state(&p).await["position"].as_f64().unwrap();
    call(
        &p,
        "POST",
        "/seek",
        Some(json!({ "position": 0.0, "uid": first })),
    )
    .await;
    let s = state(&p).await;
    assert_eq!(s["current"]["title"], "second");
    assert!(s["position"].as_f64().unwrap() >= before, "{s}");
    p.shutdown().await;
}

#[tokio::test]
async fn some_songs_are_never_faded_with_mpv() {
    // One album in order.
    let Some((_dir, p, items)) = fading(&["first", "second"], Some("An Album")).await else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    start(&p, &items).await;
    assert!(!faded_on_the_way_to(&p, "second").await, "one album");
    p.shutdown().await;

    let (_dir, p, items) = fading(&["first", "second"], None).await.unwrap();
    // Repeat one.
    start(&p, &items).await;
    call(&p, "POST", "/repeat", Some(json!({ "mode": "one" }))).await;
    wait_for(&p, "playing", |s| s["position"].as_f64() > Some(3.5)).await;
    wait_for(&p, "round again", |s| s["position"].as_f64() < Some(2.0)).await;
    assert!(!p.engine().is_crossfading().await);
    assert_eq!(state(&p).await["current"]["title"], "first");
    // Stop after this song.
    call(&p, "POST", "/repeat", Some(json!({ "mode": "off" }))).await;
    start(&p, &items).await;
    wait_for(&p, "playing", |s| s["sounding"] == true).await;
    call(&p, "POST", "/stop-after", Some(json!({ "on": true }))).await;
    assert!(!faded_on_the_way_to(&p, "second").await, "stop after");
    let s = wait_for(&p, "stopped", |s| s["playing"] == false).await;
    assert_eq!(s["position"], 0.0, "{s}");
    // Off.
    p.engine().set_sound(Sound::default()).await;
    start(&p, &items).await;
    assert!(!faded_on_the_way_to(&p, "second").await, "off");
    p.shutdown().await;
}

/// Two songs of an album that don't run into each other (the first one dies
/// away before it ends) fade like any others.
#[tokio::test]
async fn album_songs_that_end_in_silence_still_fade_with_mpv() {
    let Some((dir, p, items)) = fading(&["first", "second"], Some("An Album")).await else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    if murmur_core::process::find_program("ffmpeg").is_none() {
        eprintln!("ffmpeg not installed; skipping");
        return;
    }
    // The first song: four seconds of tone, then a second of nothing.
    let path = dir.path().join("first.wav");
    let mut wav = std::fs::read(&path).unwrap();
    let silent = wav.len() - 44_100 * 4;
    wav[silent..].fill(0);
    std::fs::write(&path, wav).unwrap();
    start(&p, &items).await;
    assert!(faded_on_the_way_to(&p, "second").await);
    p.shutdown().await;
}

/// Streams being evened out are read ahead of what's heard, so mpv is done
/// with one seconds early. The fade still happens, even a short one.
#[cfg(unix)]
#[tokio::test]
async fn evened_out_streams_still_fade_with_mpv() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let cfg = fake_site_of(dir.path(), cfg, 16.0).await;
    let p = Playback::start_with(db, cfg).await.unwrap();
    p.engine()
        .set_sound(Sound {
            crossfade: 2.0,
            normalize: Some(true),
            ..Sound::default()
        })
        .await;
    start(&p, &streams(&["good0000001", "good0000002"])).await;
    wait_for(&p, "the first stream", |s| s["sounding"] == true).await;
    tokio::time::sleep(Duration::from_secs(8)).await;
    until_fading(&p).await;
    let s = state(&p).await;
    assert_eq!(s["index"], 1, "{s}");
    p.shutdown().await;
}

/// Seeking or pausing close to the end still fades, even when the next song
/// takes a while to open: it was opened long before.
#[cfg(unix)]
#[tokio::test]
async fn seeking_near_the_end_still_fades_into_a_slow_stream_with_mpv() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let cfg = fake_site_of(dir.path(), cfg, 60.0).await;
    // Each song takes five seconds to open, longer than what's left after
    // the seek below.
    let script = std::fs::read_to_string(&cfg.yt_dlp).unwrap();
    std::fs::write(&cfg.yt_dlp, script.replacen('\n', "\nsleep 5\n", 1)).unwrap();
    let p = Playback::start_with(db, cfg).await.unwrap();
    p.engine()
        .set_sound(Sound {
            crossfade: 4.0,
            normalize: Some(false),
            ..Sound::default()
        })
        .await;
    start(&p, &streams(&["good0000001", "good0000002"])).await;
    let position = |s: &Value| s["position"].as_f64().unwrap_or(0.0);
    for _ in 0..2 {
        if position(&state(&p).await) < 12.0 {
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
    }
    let (st, e) = call(&p, "POST", "/pause", None).await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
    let (st, e) = call(&p, "POST", "/seek", Some(json!({ "position": 56.0 }))).await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
    let (st, e) = call(&p, "POST", "/toggle", None).await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
    until_fading(&p).await;
    assert_eq!(state(&p).await["index"], 1);
    p.shutdown().await;
}

/// A next stream that has waited in the standby too long is opened again, for
/// an address that still works, and is still faded into.
#[cfg(unix)]
#[tokio::test]
async fn a_stream_held_too_long_is_opened_again_with_mpv() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let cfg = fake_site_of(dir.path(), cfg, 30.0).await;
    // Note every address the site is asked for.
    let asked = dir.path().join("asked");
    let script = std::fs::read_to_string(&cfg.yt_dlp).unwrap();
    // Put before the script's `case`, where `$last` is the link however it
    // was handed over.
    let note = format!("echo \"$last\" >> '{}'\ncase ", asked.display());
    std::fs::write(&cfg.yt_dlp, script.replacen("case ", &note, 1)).unwrap();
    let p = Playback::start_with(db, cfg).await.unwrap();
    p.engine()
        .set_standby_lifetime(Duration::from_secs(4))
        .await;
    p.engine()
        .set_sound(Sound {
            crossfade: 2.0,
            normalize: Some(false),
            ..Sound::default()
        })
        .await;
    start(&p, &streams(&["good0000001", "good0000002"])).await;
    wait_for(&p, "the first stream", |s| s["sounding"] == true).await;
    tokio::time::sleep(Duration::from_secs(16)).await;
    let opens = std::fs::read_to_string(&asked)
        .unwrap()
        .matches("good0000002")
        .count();
    assert!(opens >= 2, "opened {opens} times");
    tokio::time::sleep(Duration::from_secs(8)).await;
    until_fading(&p).await;
    assert_eq!(state(&p).await["index"], 1);
    p.shutdown().await;
}

/// A next stream that won't open: no fade, and it's dealt with as ever.
#[cfg(unix)]
#[tokio::test]
async fn a_next_song_that_cant_open_is_not_faded_into_with_mpv() {
    let Some((dir, p0, items)) = fading(&["first", "second"], None).await else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    p0.shutdown().await;
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let cfg = fake_site(dir.path(), with_mpv().unwrap()).await;
    let p = Playback::start_with(db, cfg).await.unwrap();
    p.engine()
        .set_sound(Sound {
            crossfade: 2.0,
            ..Sound::default()
        })
        .await;
    let mut queue = vec![items[0].clone()];
    queue.extend(streams(&["bad00000001"]));
    queue.push(items[1].clone());
    start(&p, &queue).await;
    // The bad one is skipped, as without crossfade.
    assert!(!faded_on_the_way_to(&p, "second").await);
    let end = wait_for(&p, "the end of the queue", |s| s["playing"] == false).await;
    assert!(end["error"].is_null(), "{end}");
    p.shutdown().await;
}

// ----- Autoplay ----------------------------------------------------------

/// Stands in for search: always offers the same links, or can't be reached.
#[cfg(unix)]
struct FakeRelated {
    ids: &'static [&'static str],
    offline: bool,
    asked: std::sync::atomic::AtomicUsize,
}

#[cfg(unix)]
impl Related for FakeRelated {
    fn related<'a>(&'a self, _: &'a Seed) -> BoxFuture<'a, anyhow::Result<Vec<RelatedSong>>> {
        self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if self.offline {
                anyhow::bail!("no connection");
            }
            Ok(self
                .ids
                .iter()
                .map(|id| RelatedSong {
                    url: format!("https://www.youtube.com/watch?v={id}"),
                    title: id.to_string(),
                    artist: Some("Radio".into()),
                    cover_url: Some("https://example.invalid/c.jpg".into()),
                    ..Default::default()
                })
                .collect())
        })
    }
}

#[cfg(unix)]
async fn autoplaying(
    dir: &Path,
    ids: &'static [&'static str],
    offline: bool,
) -> Option<(Playback, Arc<Database>, Arc<FakeRelated>)> {
    let cfg = with_mpv()?;
    let db = Arc::new(Database::open(&dir.join("t.db")).unwrap());
    let cfg = fake_site(dir, cfg).await;
    let fake = Arc::new(FakeRelated {
        ids,
        offline,
        asked: Default::default(),
    });
    let slot = RelatedSlot::default();
    slot.provide(fake.clone());
    let p = Playback::start_in(
        db.clone(),
        cfg,
        murmur_core::Tools::path_only(),
        Default::default(),
        slot,
    )
    .await
    .unwrap();
    Some((p, db, fake))
}

#[cfg(unix)]
fn autoplay_titles(s: &Value) -> Vec<String> {
    s["queue"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["autoplay"] == true)
        .map(|i| i["title"].as_str().unwrap_or("").to_string())
        .collect()
}

#[cfg(unix)]
#[tokio::test]
async fn autoplay_plays_on_when_the_list_ends_with_mpv() {
    let dir = tempfile::tempdir().unwrap();
    let ids = &["good0000001", "good0000002", "good0000003"];
    let Some((p, db, _)) = autoplaying(dir.path(), ids, false).await else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let a = add_track(&db, dir.path(), "mine", 1.0);
    let tracks_before = tracks::count(&db.conn()).unwrap();

    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}] })),
    )
    .await;
    let s = wait_for(&p, "Autoplay's songs", |s| autoplay_titles(s).len() == 3).await;
    assert_eq!(s["current"]["title"], "mine");
    // It goes on into them by itself, without repeats, and ends quietly.
    let end = wait_for(&p, "the last of them", |s| {
        s["index"] == 3 && s["playing"] == false
    })
    .await;
    assert!(end["error"].is_null(), "{end}");
    assert_eq!(autoplay_titles(&end), ids);
    // Nothing was added to the library or downloaded.
    assert_eq!(tracks::count(&db.conn()).unwrap(), tracks_before);
    p.shutdown().await;

    // The saved queue remembers which were Autoplay's.
    let saved = murmur_playback::store::load(&db.conn()).unwrap();
    assert_eq!(saved.queue.items().iter().filter(|i| i.autoplay).count(), 3);
}

#[cfg(unix)]
#[tokio::test]
async fn autoplay_leaves_a_playlist_to_end_with_mpv() {
    let dir = tempfile::tempdir().unwrap();
    let Some((p, db, fake)) = autoplaying(dir.path(), &["good0000001"], false).await else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let a = add_track(&db, dir.path(), "mine", 1.0);
    for screen in ["playlist", "folder", "autoplaylist", "webplaylist"] {
        let body = json!({ "items": [{"track_id": a}], "from": {"screen": screen} });
        call(&p, "POST", "/play", Some(body)).await;
        wait_for(&p, "the song", |s| s["sounding"] == true).await;
        let end = wait_for(&p, "the end", |s| s["playing"] == false).await;
        assert!(autoplay_titles(&end).is_empty(), "{screen}");
    }
    assert_eq!(fake.asked.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[cfg(unix)]
#[tokio::test]
async fn shuffle_can_mix_similar_songs_into_a_playlist_with_mpv() {
    let dir = tempfile::tempdir().unwrap();
    let ids = &["good0000001", "good0000002"];
    let Some((p, db, _)) = autoplaying(dir.path(), ids, false).await else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let mine: Vec<Value> = (0..5)
        .map(|i| json!({"track_id": add_track(&db, dir.path(), &format!("mine{i}"), 60.0)}))
        .collect();
    let mixed = |s: &Value| {
        s["queue"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["suggested"] == true)
            .count()
    };
    let body = json!({ "items": mine, "from": {"screen": "playlist"} });
    call(&p, "POST", "/play", Some(body)).await;
    let s = wait_for(&p, "the song", |s| s["sounding"] == true).await;
    // Plain shuffle adds nothing; it has to be asked for.
    assert_eq!((s["can_similar"].as_bool(), mixed(&s)), (Some(true), 0));
    call(&p, "POST", "/shuffle", Some(json!({"on": true}))).await;
    assert_eq!(mixed(&state(&p).await), 0);

    call(
        &p,
        "POST",
        "/shuffle",
        Some(json!({"on": true, "similar": true})),
    )
    .await;
    let s = wait_for(&p, "a suggestion", |s| mixed(s) == 1).await;
    assert_eq!(s["similar"], true);
    // One, after the third of the four still to come.
    assert_eq!(s["queue"][4]["suggested"], true);
    assert_eq!(s["queue"].as_array().unwrap().len(), 6);
    assert_eq!(tracks::count(&db.conn()).unwrap(), 5);

    call(
        &p,
        "POST",
        "/shuffle",
        Some(json!({"on": false, "similar": false})),
    )
    .await;
    let s = state(&p).await;
    assert_eq!((mixed(&s), s["queue"].as_array().unwrap().len()), (0, 5));
}

#[cfg(unix)]
#[tokio::test]
async fn autoplay_keeps_to_the_switch_repeat_and_the_owners_songs_with_mpv() {
    let dir = tempfile::tempdir().unwrap();
    let ids = &["good0000001", "good0000002"];
    let Some((p, db, _)) = autoplaying(dir.path(), ids, false).await else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let a = add_track(&db, dir.path(), "mine", 5.0);
    let b = add_track(&db, dir.path(), "also mine", 5.0);
    let play = json!({ "items": [{"track_id": a}] });
    assert_eq!(call(&p, "GET", "/autoplay", None).await.1["on"], true);
    call(&p, "POST", "/play", Some(play.clone())).await;
    wait_for(&p, "Autoplay's songs", |s| autoplay_titles(s).len() == 2).await;

    // A song added now plays before them.
    call(
        &p,
        "POST",
        "/queue/add",
        Some(json!({"items": [{"track_id": b}]})),
    )
    .await;
    let s = state(&p).await;
    assert_eq!(titles(&s)[..2], ["mine", "also mine"]);

    // Repeat means the list never runs out; off again brings them back.
    call(&p, "POST", "/repeat", Some(json!({"mode": "all"}))).await;
    assert!(autoplay_titles(&state(&p).await).is_empty());
    call(&p, "POST", "/repeat", Some(json!({"mode": "off"}))).await;
    wait_for(&p, "them again", |s| autoplay_titles(s).len() == 2).await;

    // One taken out isn't offered again.
    let s = state(&p).await;
    let uid = s["queue"][2]["uid"].as_u64().unwrap();
    call(&p, "POST", "/queue/remove", Some(json!({ "uid": uid }))).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(autoplay_titles(&state(&p).await), ["good0000002"]);

    // The switch takes them out and keeps them out.
    call(&p, "POST", "/autoplay", Some(json!({"on": false}))).await;
    call(&p, "POST", "/play", Some(play)).await;
    let end = wait_for(&p, "playing", |s| s["playing"] == true).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(autoplay_titles(&end).is_empty());
    assert!(autoplay_titles(&state(&p).await).is_empty());
    p.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn autoplay_stops_quietly_offline_with_mpv() {
    let dir = tempfile::tempdir().unwrap();
    let Some((p, db, fake)) = autoplaying(dir.path(), &[], true).await else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let a = add_track(&db, dir.path(), "mine", 1.0);
    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}] })),
    )
    .await;
    wait_for(&p, "started", |s| s["playing"] == true).await;
    let end = wait_for(&p, "stopped", |s| {
        s["playing"] == false && s["loading"] == false
    })
    .await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(end["error"].is_null(), "{end}");
    assert_eq!(titles(&state(&p).await), ["mine"]);
    // Asked when it started and once more at the end, not over and over.
    assert!(fake.asked.load(std::sync::atomic::Ordering::SeqCst) <= 2);
    p.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn autoplay_never_skips_without_end_with_mpv() {
    let dir = tempfile::tempdir().unwrap();
    let ids = &[
        "bad00000001",
        "bad00000002",
        "bad00000003",
        "bad00000004",
        "bad00000005",
    ];
    let Some((p, db, fake)) = autoplaying(dir.path(), ids, false).await else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let a = add_track(&db, dir.path(), "mine", 1.0);
    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}] })),
    )
    .await;
    let end = wait_for(&p, "a stop after three", |s| s["error"].is_string()).await;
    assert!(
        end["error"].as_str().unwrap().contains("3 songs in a row"),
        "{end}"
    );
    assert_eq!(end["index"], 3, "{end}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(state(&p).await["index"], 3);
    assert_eq!(fake.asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    p.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn the_sleep_timer_runs_out_and_can_be_turned_off() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let p = Playback::start_with(db, no_mpv()).await.unwrap();

    let (st, _) = call(&p, "POST", "/sleep", Some(json!({"minutes": 0}))).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, e) = call(&p, "POST", "/sleep", Some(json!({"minutes": 30}))).await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{e}");
    assert!(state(&p).await["sleep_ends_at"].is_i64());
    call(&p, "POST", "/sleep", Some(json!({"minutes": null}))).await;
    assert!(state(&p).await["sleep_ends_at"].is_null());

    call(&p, "POST", "/sleep", Some(json!({"minutes": 1}))).await;
    tokio::time::sleep(std::time::Duration::from_secs(61)).await;
    assert!(state(&p).await["sleep_ends_at"].is_null());
    assert_eq!(state(&p).await["playing"], false);
    p.shutdown().await;
}

// ----- Starting streams ---------------------------------------------------

/// `fake_site_of` with a yt-dlp that takes two seconds and notes each link
/// it's asked for in the returned file.
#[cfg(unix)]
async fn slow_site(dir: &Path, cfg: PlaybackConfig) -> (PlaybackConfig, std::path::PathBuf) {
    let cfg = fake_site_of(dir, cfg, 30.0).await;
    let asked = dir.join("asked");
    let script = std::fs::read_to_string(&cfg.yt_dlp).unwrap();
    let note = format!("\necho \"$last\" >> '{}'; sleep 2\ncase", asked.display());
    std::fs::write(&cfg.yt_dlp, script.replacen("\ncase", &note, 1)).unwrap();
    (cfg, asked)
}

/// `streams` as search sends them: with a cover, so nothing about them is
/// missing and their names stay.
#[cfg(unix)]
fn covered(ids: &[&str]) -> Vec<Value> {
    let mut items = streams(ids);
    for i in &mut items {
        i["cover_url"] = json!("https://example.invalid/c.jpg");
    }
    items
}

#[cfg(unix)]
#[tokio::test]
async fn a_picked_stream_shows_at_once_and_quick_picks_end_on_the_last_with_mpv() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let local = add_track(&db, dir.path(), "file", 20.0);
    let (cfg, _) = slow_site(dir.path(), cfg).await;
    let p = Playback::start_with(db, cfg).await.unwrap();
    start(&p, &[json!({ "track_id": local })]).await;
    wait_for(&p, "the file", |s| s["sounding"] == true).await;

    let pick = |id: &'static str| {
        let body = json!({ "items": covered(&[id]), "picked": true });
        let p = p.clone();
        async move { call(&p, "POST", "/play", Some(body)).await }
    };
    let began = std::time::Instant::now();
    pick("good0000001").await;
    assert!(began.elapsed() < Duration::from_secs(1), "a pick waits");
    let s = state(&p).await;
    assert_eq!(s["current"]["title"], "good0000001");
    assert_eq!((&s["loading"], &s["playing"]), (&json!(true), &json!(true)));
    wait_for(&p, "the file to be quiet", |s| s["sounding"] == false).await;

    for id in ["good0000002", "bad00000001", "good0000003"] {
        tokio::time::sleep(Duration::from_millis(300)).await;
        pick(id).await;
    }
    // Paused and played again on the way, it still comes.
    call(&p, "POST", "/pause", None).await;
    assert_eq!(state(&p).await["playing"], false);
    call(&p, "POST", "/play", None).await;
    let s = wait_for(&p, "the last pick", |s| s["sounding"] == true).await;
    assert_eq!(s["current"]["title"], "good0000003");
    // The ones clicked past never come back.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let s = state(&p).await;
    assert_eq!(s["current"]["title"], "good0000003");
    assert!(s["error"].is_null() && s["sounding"] == true, "{s}");
    p.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn the_next_stream_and_one_played_before_start_without_a_wait_with_mpv() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let (cfg, asked) = slow_site(dir.path(), cfg).await;
    let p = Playback::start_with(db, cfg).await.unwrap();
    start(&p, &covered(&["good0000001", "good0000002", "good0000003"])).await;
    wait_for(&p, "the first stream", |s| s["sounding"] == true).await;
    tokio::time::sleep(Duration::from_secs(4)).await;

    for (path, id) in [("/next", "good0000002"), ("/previous", "good0000001")] {
        let began = std::time::Instant::now();
        call(&p, "POST", path, None).await;
        wait_for(&p, id, |s| {
            s["sounding"] == true && s["current"]["title"] == id
        })
        .await;
        assert!(
            began.elapsed() < Duration::from_millis(1500),
            "{path} took {:?}",
            began.elapsed()
        );
    }
    // Playing asked the site once per song (measuring starts from that answer).
    let asked = std::fs::read_to_string(&asked).unwrap();
    assert_eq!(asked.matches("v=good0000001").count(), 1, "{asked}");
    assert_eq!(asked.matches("v=good0000002").count(), 1, "{asked}");
    p.shutdown().await;
}

#[tokio::test]
async fn commands_over_the_socket_run_like_requests() {
    use murmur_playback::testing::socket_command as send;
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let id = add_track(&db, dir.path(), "a", 1.0);
    let p = Playback::start_with(db, no_mpv()).await.unwrap();
    let add = json!({ "items": [{ "track_id": id }] });
    assert_eq!(send(&p, "/queue/add", add).await.0, StatusCode::NO_CONTENT);
    assert_eq!(titles(&state(&p).await), ["a"]);
    // A command without a body, one that's refused, and none at all.
    assert_eq!(
        send(&p, "/pause", Value::Null).await.0,
        StatusCode::NO_CONTENT
    );
    let (status, body) = send(&p, "/play", json!({ "items": [] })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "nothing to play");
    for path in ["/nothing", "no path", "/commands"] {
        let (status, _) = send(&p, path, Value::Null).await;
        assert!(status.is_client_error(), "{path}: {status}");
    }
    p.shutdown().await;
}

/// Its details couldn't be read while it waited in the queue: the lookup that
/// plays it still names it, never the audio's address.
#[cfg(unix)]
#[tokio::test]
async fn a_stream_without_a_title_is_never_named_after_its_address_with_mpv() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let cfg = fake_site_of(dir.path(), cfg, 5.0).await;
    // Only the details run takes the link as an argument without mpv's flag.
    let script = std::fs::read_to_string(&cfg.yt_dlp).unwrap();
    let fail = "\ncase \"$*\" in *flat-playlist*|*' -') ;; *) exit 1 ;; esac\n";
    std::fs::write(&cfg.yt_dlp, script.replacen('\n', fail, 1)).unwrap();
    let p = Playback::start_with(db, cfg).await.unwrap();
    let link = |id: &str| json!({ "url": format!("https://www.youtube.com/watch?v={id}") });
    start(&p, &[link("good0000001"), link("good0000002")]).await;
    let s = wait_for(&p, "the second stream", |s| {
        s["index"] == 1 && s["sounding"] == true && s["current"]["title"].is_string()
    })
    .await;
    assert_eq!(s["current"]["title"], "tone", "{s}");
    p.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_solo_song_takes_the_current_place_and_stops_there_with_mpv() {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let a = add_track(&db, dir.path(), "queued", 60.0);
    let b = add_track(&db, dir.path(), "waiting", 60.0);
    let c = add_track(&db, dir.path(), "top", 2.0);
    let p = Playback::start_with(db, cfg).await.unwrap();
    call(
        &p,
        "POST",
        "/play",
        Some(json!({"items": [{"track_id": a}, {"track_id": b}]})),
    )
    .await;
    let (st, _) = call(&p, "POST", "/solo", Some(json!({"item": {"track_id": c}}))).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(titles(&state(&p).await), ["top", "waiting"]);

    // It ends there; the queue doesn't start by itself.
    wait_for(&p, "stopped", |s| s["playing"] == false).await;
    assert_eq!(state(&p).await["current"]["title"], "top");

    // Once released it runs on like any song.
    assert_eq!(
        call(&p, "POST", "/solo/release", None).await.0,
        StatusCode::NO_CONTENT
    );
    call(&p, "POST", "/play", None).await;
    wait_for(&p, "the queue", |s| s["current"]["title"] == "waiting").await;
    p.shutdown().await;
}

#[tokio::test]
async fn a_seek_and_skipping_past_the_last_song_reach_the_listen_bus() {
    use murmur_core::listens::{ListenBus, ListenEvent};
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let a = add_track(&db, dir.path(), "last one", 30.0);
    let bus = ListenBus::default();
    let mut rx = bus.subscribe();
    let p = Playback::start_with_bus(db, cfg, murmur_core::Tools::path_only(), bus)
        .await
        .unwrap();
    call(
        &p,
        "POST",
        "/play",
        Some(json!({ "items": [{"track_id": a}] })),
    )
    .await;
    next(&mut rx, "now").await.expect("announced");
    call(&p, "POST", "/seek", Some(json!({"position": 20.0}))).await;
    let jumped = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let ListenEvent::Resumed { position } = rx.recv().await.unwrap() {
                return position;
            }
        }
    })
    .await
    .expect("told of the jump");
    assert_eq!(jumped, 20.0);
    call(&p, "POST", "/next", None).await;
    tokio::time::timeout(Duration::from_secs(15), async {
        while rx.recv().await.unwrap() != ListenEvent::Stopped {}
    })
    .await
    .expect("told nothing plays any more");
    p.shutdown().await;
}
