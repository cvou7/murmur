//! Reading playlists through the routes, against a stand-in for the sites.

use std::ffi::OsString;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur_core::module::BoxFuture;
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{Database, Module};
use murmur_playlist_import::source::{Fetch, Output};
use murmur_playlist_import::PlaylistImport;
use serde_json::{json, Value};
use tower::ServiceExt;

#[derive(Default)]
struct Fake {
    pages: Vec<(String, String)>,
    /// yt-dlp answers, by a word found in the arguments.
    runs: Vec<(String, String, String)>,
    seen: Mutex<Vec<Vec<String>>>,
}

impl Fetch for Fake {
    fn page(&self, url: String) -> BoxFuture<'_, anyhow::Result<String>> {
        Box::pin(async move {
            self.pages
                .iter()
                .find(|(u, _)| *u == url)
                .map(|(_, p)| p.clone())
                .ok_or_else(|| anyhow::anyhow!("the site answered 404 Not Found"))
        })
    }

    fn yt_dlp(&self, args: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Output>> {
        Box::pin(async move {
            let args: Vec<String> = args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            self.seen.lock().unwrap().push(args.clone());
            let joined = args.join(" ");
            for (needle, out, err) in &self.runs {
                if joined.contains(needle.as_str()) {
                    return Ok(Output {
                        stdout: out.clone(),
                        stderr: err.clone(),
                    });
                }
            }
            anyhow::bail!("ERROR: The playlist does not exist")
        })
    }
}

fn song(
    db: &Database,
    title: &str,
    artist: &str,
    duration: f64,
    file: bool,
    link: Option<(&str, &str)>,
) -> i64 {
    let (t, _) = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: if file {
                "local".into()
            } else {
                link.map(|l| l.0).unwrap_or("youtube").into()
            },
            source_id: link.map(|l| l.1.to_string()),
            source_url: link.map(|l| {
                if l.0 == "youtube" {
                    format!("https://www.youtube.com/watch?v={}", l.1)
                } else {
                    l.1.to_string()
                }
            }),
            title: title.into(),
            artist: Some(artist.into()),
            file_path: file.then(|| format!("E:/lib/{title}.mp3")),
            duration: Some(duration),
            ..Default::default()
        },
    )
    .unwrap();
    t.id
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let req = Request::builder().method(method).uri(uri);
    let req = match body {
        Some(b) => req
            .header("content-type", "application/json")
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn finished(app: &axum::Router, id: u64) -> Value {
    for _ in 0..200 {
        let (_, v) = call(app, "GET", &format!("/jobs/{id}"), None).await;
        if v["state"] != "reading" {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the job didn't finish");
}

#[tokio::test]
async fn youtube_playlist_matches_library_by_link_then_by_name() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let by_link = song(
        &db,
        "Old Name",
        "Someone",
        200.0,
        false,
        Some(("youtube", "aaaaaaaaaaa")),
    );
    let file = song(&db, "Lucid Dreams", "Juice WRLD", 240.0, true, None);
    // Two files of the same song: the user picks.
    let d1 = song(&db, "Twice", "Band", 100.0, true, None);
    let d2 = song(&db, "Twice", "Band", 101.0, true, None);
    let listing = json!({
        "title": "Mix of mine", "channel": "me", "playlist_count": 5,
        "entries": [
            {"id": "aaaaaaaaaaa", "title": "Whatever", "channel": "x", "duration": 200.0},
            {"id": "bbbbbbbbbbb", "title": "Juice WRLD - Lucid Dreams (Official Video)", "channel": "Lyrical Lemonade", "duration": 239.0},
            {"id": "ccccccccccc", "title": "Twice", "channel": "Band - Topic", "duration": 100.0},
            {"id": "ddddddddddd", "title": "New Song", "channel": "Band - Topic", "duration": 90.0},
            {"id": "eeeeeeeeeee", "title": "[Deleted video]"}
        ]
    });
    let fake = Fake {
        runs: vec![(
            "PLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG".into(),
            listing.to_string(),
            String::new(),
        )],
        ..Default::default()
    };
    let m = PlaylistImport::start_with(db, Arc::new(fake)).unwrap();
    let app = m.router();

    let (st, v) = call(&app, "POST", "/read", Some(json!({"url": "https://music.youtube.com/playlist?list=PLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG&si=x"}))).await;
    assert_eq!(st, StatusCode::ACCEPTED);
    let v = finished(&app, v["id"].as_u64().unwrap()).await;
    assert_eq!(v["state"], "done", "{v}");
    let r = &v["review"];
    assert_eq!(r["title"], "Mix of mine");
    assert_eq!(
        r["link"]["url"],
        "https://www.youtube.com/playlist?list=PLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG"
    );
    let items = r["items"].as_array().unwrap();
    assert_eq!(items[0]["library"]["kind"], "matched");
    assert_eq!(items[0]["library"]["song"]["track_id"], by_link);
    assert_eq!(items[1]["library"]["song"]["track_id"], file);
    assert_eq!(items[2]["library"]["kind"], "choose");
    let opts: Vec<i64> = items[2]["library"]["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["track_id"].as_i64().unwrap())
        .collect();
    assert_eq!(opts, vec![d1, d2]);
    assert_eq!(items[3]["library"]["kind"], "none");
    assert_eq!(
        items[3]["stream"]["url"],
        "https://www.youtube.com/watch?v=ddddddddddd"
    );
    assert_eq!(items[4]["unavailable"], true);
}

#[tokio::test]
async fn soundcloud_set_is_read_in_batches_and_protected_songs_are_marked() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let listing = json!({
        "title": "dark rap", "uploader": "thesoundmessiah",
        "entries": [
            {"id": "1", "url": "https://soundcloud.com/a/one"},
            {"id": "2", "url": "https://api-v2.soundcloud.com/tracks/2"}
        ]
    });
    let one = json!({"id": "1", "title": "one", "uploader": "a", "duration": 120.0, "webpage_url": "https://soundcloud.com/a/one"});
    let two = json!({"id": "2", "title": "Big Artist - two", "uploader": "Big Artist", "duration": 130.0, "webpage_url": "https://soundcloud.com/bigartist/two"});
    let fake = Arc::new(Fake {
        runs: vec![
            ("--flat-playlist".into(), listing.to_string(), String::new()),
            (
                "--dump-json".into(),
                format!("{one}\n{two}\n"),
                "WARNING: [soundcloud] 2: This video is DRM protected\n".into(),
            ),
        ],
        ..Default::default()
    });
    let m = PlaylistImport::start_with(db, fake.clone()).unwrap();
    let app = m.router();
    let (_, v) = call(
        &app,
        "POST",
        "/read",
        Some(json!({"url": "https://soundcloud.com/thesoundmessiah/sets/dark-rap"})),
    )
    .await;
    let v = finished(&app, v["id"].as_u64().unwrap()).await;
    assert_eq!(v["state"], "done", "{v}");
    let items = v["review"]["items"].as_array().unwrap();
    assert_eq!(items[0]["protected"], false);
    assert_eq!(items[1]["protected"], true);
    assert_eq!(items[1]["title"], "two");
    assert_eq!(items[1]["artists"], json!(["Big Artist"]));
    // Every link reaches yt-dlp after "--", and the details run asks for no formats.
    let seen = fake.seen.lock().unwrap();
    let details = seen
        .iter()
        .find(|a| a.contains(&"--dump-json".to_string()))
        .unwrap();
    let dash = details.iter().position(|a| a == "--").unwrap();
    assert_eq!(
        &details[dash + 1..],
        &[
            "https://soundcloud.com/a/one",
            "https://api-v2.soundcloud.com/tracks/2"
        ]
    );
    assert!(details.contains(&"soundcloud:formats=none".to_string()));
}

#[tokio::test]
async fn bad_links_and_unreadable_playlists_say_why() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let m = PlaylistImport::start_with(db, Arc::new(Fake::default())).unwrap();
    let app = m.router();
    let (st, v) = call(
        &app,
        "POST",
        "/read",
        Some(json!({"url": "https://example.com/x"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(v["error"].as_str().unwrap().contains("Only YouTube"));
    let (_, v) = call(
        &app,
        "POST",
        "/read",
        Some(json!({"url": "https://open.spotify.com/playlist/37i9dQZF1DX0XUsuxWHRQd"})),
    )
    .await;
    let v = finished(&app, v["id"].as_u64().unwrap()).await;
    assert_eq!(v["state"], "failed");
    assert!(v["error"].as_str().unwrap().contains("public"), "{v}");
}

#[tokio::test]
async fn judge_and_imports_round_trip() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let m = PlaylistImport::start_with(db, Arc::new(Fake::default())).unwrap();
    let app = m.router();
    let (st, v) = call(
        &app,
        "POST",
        "/judge",
        Some(json!({
            "song": {"title": "HUMBLE.", "artists": ["Kendrick Lamar"], "duration": 177.0},
            "results": [
                {"title": "HUMBLE. (Skrillex Remix)", "artist": "Kendrick Lamar", "duration": 290.0},
                {"title": "HUMBLE.", "artist": "Kendrick Lamar", "duration": 177.4}
            ]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["exact"], 1);
    let rec = json!({"link": "https://open.spotify.com/playlist/x", "site": "Spotify", "name": "Rap", "playlist_id": 4,
                     "added_track_ids": [1, 2], "songs": 2, "left_out": [{"title": "gone", "artist": null}]});
    let (st, v) = call(&app, "POST", "/imports", Some(rec)).await;
    assert_eq!(st, StatusCode::CREATED);
    let id = v["id"].as_i64().unwrap();
    let (_, list) = call(&app, "GET", "/imports", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    let (_, v) = call(&app, "POST", &format!("/imports/{id}/undo"), None).await;
    assert!(v["undone_at"].is_string());
    let (_, list) = call(&app, "GET", "/imports", None).await;
    assert!(list.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn a_pasted_song_link_comes_back_as_a_result() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let info = json!({"id": "fffffffffff", "title": "asaco nasu - 魔法の庭", "uploader": "someone", "duration": 201.0});
    let fake = Arc::new(Fake {
        runs: vec![("--no-playlist".into(), info.to_string(), String::new())],
        ..Default::default()
    });
    let m = PlaylistImport::start_with(db, fake.clone()).unwrap();
    let app = m.router();
    let (st, v) = call(
        &app,
        "POST",
        "/song",
        Some(json!({"url": "https://youtu.be/fffffffffff?si=x"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["url"], "https://www.youtube.com/watch?v=fffffffffff");
    assert_eq!(v["duration"], 201.0);
    assert_eq!(v["source_id"], "fffffffffff");
    let (st, _) = call(
        &app,
        "POST",
        "/song",
        Some(json!({"url": "https://example.com/x"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let seen = fake.seen.lock().unwrap();
    assert_eq!(
        seen[0].last().unwrap(),
        "https://www.youtube.com/watch?v=fffffffffff"
    );
}

#[tokio::test]
async fn a_song_found_later_leaves_the_left_out_list() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let m = PlaylistImport::start_with(db, Arc::new(Fake::default())).unwrap();
    let app = m.router();
    let rec = json!({"link": "l", "site": "Spotify", "name": "Rap", "playlist_id": 4, "songs": 1,
    "placed": [{"index": 0, "track_id": 1}],
    "left_out": [
        {"title": "Two", "artist": "A", "index": 1, "artists": ["A"], "duration": 100.0},
        {"title": "Three", "artist": "A", "index": 2}
    ]});
    let (_, v) = call(&app, "POST", "/imports", Some(rec)).await;
    let id = v["id"].as_i64().unwrap();

    let (_, v) = call(&app, "GET", "/imports/for/4", None).await;
    assert_eq!(v["record"]["left_out"][0]["duration"], 100.0);
    let (_, none) = call(&app, "GET", "/imports/for/5", None).await;
    assert!(none.is_null());

    let body = json!({"index": 1, "title": "Two", "track_id": 9, "added": true});
    let (st, v) = call(&app, "POST", &format!("/imports/{id}/settle"), Some(body)).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["record"]["songs"], 2);
    assert_eq!(v["record"]["added_track_ids"], json!([9]));
    assert_eq!(v["record"]["placed"][1], json!({"index": 1, "track_id": 9}));

    // Forgotten: nothing else changes.
    let body = json!({"index": 2, "title": "Three"});
    let (_, v) = call(&app, "POST", &format!("/imports/{id}/settle"), Some(body)).await;
    assert_eq!(v["record"]["songs"], 2);
    assert!(v["record"]["left_out"].as_array().unwrap().is_empty());
}
