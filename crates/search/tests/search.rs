//! The search module against a fake backend: no network, no yt-dlp.

use std::ffi::OsString;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur_core::module::BoxFuture;
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{Database, Module};
use murmur_search::ytmusic::Filter;
use murmur_search::{Backend, Search, SearchConfig, SearchError, Source};
use serde_json::Value;
use tower::ServiceExt;

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[derive(Default)]
struct Calls {
    ytmusic: AtomicUsize,
    yt_dlp: Mutex<Vec<Vec<OsString>>>,
}

struct Fake {
    calls: Arc<Calls>,
    ytmusic_works: bool,
    has_yt_dlp: bool,
}

impl Backend for Fake {
    fn ytmusic(&self, _q: &str, filter: Filter) -> BoxFuture<'_, anyhow::Result<Value>> {
        self.calls.ytmusic.fetch_add(1, Ordering::SeqCst);
        let works = self.ytmusic_works;
        Box::pin(async move {
            if !works {
                anyhow::bail!("YouTube Music answered 400 Bad Request");
            }
            Ok(fixture(match filter {
                Filter::Songs => "ytmusic_songs.json",
                Filter::Videos => "ytmusic_videos.json",
                Filter::Artists => "ytm_search_artists.json",
                Filter::Albums => "ytm_search_albums.json",
                Filter::CommunityPlaylists | Filter::FeaturedPlaylists => {
                    "ytm_search_playlists.json"
                }
            }))
        })
    }

    fn yt_dlp(&self, args: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Value>> {
        let term = args.last().unwrap().to_string_lossy().to_string();
        self.calls.yt_dlp.lock().unwrap().push(args);
        Box::pin(async move {
            if term.starts_with("scsearch") {
                Ok(fixture("soundcloud.json"))
            } else {
                Ok(fixture("ytmusic_flat.json"))
            }
        })
    }

    fn yt_dlp_problem(&self) -> Option<String> {
        (!self.has_yt_dlp).then(|| "yt-dlp was not found".to_string())
    }
}

fn search(ytmusic_works: bool, has_yt_dlp: bool) -> (Search, Arc<Calls>, Arc<Database>) {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let calls = Arc::new(Calls::default());
    let s = Search::with_backend(
        db.clone(),
        &SearchConfig::default(),
        Box::new(Fake {
            calls: calls.clone(),
            ytmusic_works,
            has_yt_dlp,
        }),
    );
    (s, calls, db)
}

#[tokio::test]
async fn results_say_whether_the_song_is_in_the_library() {
    let (s, calls, db) = search(true, true);
    let r = s
        .search(Source::Songs, "radiohead weird fishes", 0)
        .await
        .unwrap();
    assert_eq!(r.results.len(), 3);
    assert!(r.results.iter().all(|x| x.library.is_none()));
    assert!(r.notice.is_none());

    // Add one as a streaming entry and download another: the cached results
    // still show the new library state.
    tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some("LUjGtyYEi90".into()),
            title: "Weird Fishes / Arpeggi".into(),
            ..Default::default()
        },
    )
    .unwrap();
    tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some("Bf01riuiJWA".into()),
            title: "Exit Music".into(),
            // A file that exists (a gone file counts as not downloaded).
            file_path: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml").into()),
            ..Default::default()
        },
    )
    .unwrap();
    let r = s
        .search(Source::Songs, "  Radiohead   WEIRD fishes ", 0)
        .await
        .unwrap();
    assert_eq!(
        calls.ytmusic.load(Ordering::SeqCst),
        1,
        "answered from the cache"
    );
    let lib: Vec<_> = r
        .results
        .iter()
        .map(|x| x.library.as_ref().map(|l| l.downloaded))
        .collect();
    assert_eq!(lib, vec![Some(false), None, Some(true)]);

    // Another source is its own search.
    s.search(Source::Videos, "radiohead weird fishes", 0)
        .await
        .unwrap();
    assert_eq!(calls.ytmusic.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn soundcloud_goes_through_yt_dlp_with_the_query_as_a_search_term() {
    let (s, calls, db) = search(true, true);
    tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "soundcloud".into(),
            source_url: Some("https://soundcloud.com/someone/plain-upload".into()),
            title: "plain upload".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let r = s
        .search(Source::Soundcloud, "-o C:/evil --exec x", 0)
        .await
        .unwrap();
    assert_eq!(r.results.len(), 2);
    // Matched by link when the entry has no SoundCloud ID.
    assert!(r.results[1].library.is_some());
    let args = calls.yt_dlp.lock().unwrap()[0].clone();
    let n = args.len();
    assert_eq!(args[n - 2], "--");
    assert_eq!(args[n - 1], "scsearch20:-o C:/evil --exec x");
    assert_eq!(calls.ytmusic.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn youtube_music_falls_back_to_yt_dlp_titles_and_says_so() {
    let (s, calls, _db) = search(false, true);
    let r = s.search(Source::Songs, "radiohead", 0).await.unwrap();
    assert_eq!(r.results.len(), 2);
    assert_eq!(r.results[0].artist, None);
    assert!(r.notice.as_deref().unwrap().contains("titles only"));
    let args = calls.yt_dlp.lock().unwrap()[0].clone();
    assert_eq!(
        args.last().unwrap(),
        "https://music.youtube.com/search?q=radiohead#songs"
    );
}

#[tokio::test]
async fn missing_yt_dlp_is_one_clear_message_and_youtube_music_still_works() {
    let (s, _calls, _db) = search(true, false);
    assert!(s.search(Source::Songs, "x", 0).await.is_ok());
    match s.search(Source::Soundcloud, "x", 0).await {
        Err(SearchError::ToolMissing(m)) => assert!(m.contains("yt-dlp")),
        other => panic!("expected a missing-tool error, got {other:?}"),
    }
    let h = s.health().await;
    assert!(!h.ok);
    let (s, _calls, _db) = search(false, false);
    assert!(matches!(
        s.search(Source::Songs, "x", 0).await,
        Err(SearchError::Failed(_))
    ));
}

#[tokio::test]
async fn http_route_validates_the_query() {
    let (s, _calls, _db) = search(true, true);
    let app = axum::Router::new().nest("/api/search", s.router());
    let get = |uri: &str| Request::get(uri).body(Body::empty()).unwrap();
    let res = app
        .clone()
        .oneshot(get("/api/search?q=radiohead%20weird&source=songs"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v: Value = serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(v["source"], "songs");
    assert_eq!(v["query"], "radiohead weird");
    assert_eq!(v["results"][0]["artist"], "Radiohead");

    let long = "x".repeat(201);
    for bad in [
        "/api/search?q=%20&source=songs".to_string(),
        "/api/search?q=x&source=spotify".to_string(),
        "/api/search?source=songs".to_string(),
        format!("/api/search?q={long}&source=soundcloud"),
    ] {
        let res = app.clone().oneshot(get(&bad)).await.unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{bad}");
    }
}
