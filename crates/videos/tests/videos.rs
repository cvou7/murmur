//! The module's routes, with YouTube Music, yt-dlp and the video server
//! all answering from here.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::response::IntoResponse;
use murmur_core::module::BoxFuture;
use murmur_core::ytmusic::Site;
use murmur_core::{Database, Module, Tools};
use murmur_videos::about::About;
use murmur_videos::resolve::{Resolver, Stream, Streams};
use murmur_videos::{Videos, Wanted};
use serde_json::{json, Value};
use tower::ServiceExt;

const SIZE: usize = 10 * 1024 * 1024;

#[derive(Default)]
struct Fake {
    searches: AtomicUsize,
    /// The search says "No results", as when asked too much.
    tired: bool,
    /// YouTube Music lists no video; YouTube's own search has this upload on
    /// the artist's channel, which the player calls `kind`.
    on_their_channel: Option<&'static str>,
}

fn found() -> Value {
    let column = |runs: Value| json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": runs } } });
    json!({ "contents": [{ "musicResponsiveListItemRenderer": {
        "playlistItemData": { "videoId": "vvvvvvvvvvv" },
        "overlay": { "watchEndpointMusicConfig": { "musicVideoType": "MUSIC_VIDEO_TYPE_OMV" } },
        "flexColumns": [
            column(json!([{ "text": "Moon" }])),
            column(json!([{ "text": "Otuka" }, { "text": " • " }, { "text": "3:20" }])),
        ],
    }}]})
}

impl Site for Fake {
    fn player(&self, id: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        let kind = self.on_their_channel.unwrap_or("MUSIC_VIDEO_TYPE_OMV");
        Box::pin(async move {
            Ok(json!({ "contents": [{ "playlistPanelVideoRenderer": {
                "videoId": id,
                "navigationEndpoint": { "musicVideoType": kind },
            }}]}))
        })
    }
    fn search(&self, _: String, _: Option<&'static str>) -> BoxFuture<'_, anyhow::Result<Value>> {
        self.searches.fetch_add(1, Ordering::SeqCst);
        let tired = self.tired;
        let none = self.on_their_channel.is_some();
        Box::pin(async move {
            Ok(if tired {
                json!({})
            } else if none {
                json!({ "musicResponsiveListItemRenderer": {} })
            } else {
                found()
            })
        })
    }
    fn web_search(&self, _: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        let there = self.on_their_channel.is_some();
        Box::pin(async move {
            Ok(if there {
                json!({ "videoRenderer": {
                    "videoId": "wwwwwwwwwww",
                    "title": { "runs": [{ "text": "Otuka - Moon" }] },
                    "ownerText": { "runs": [{ "text": "Otuka" }] },
                    "ownerBadges": [{ "metadataBadgeRenderer": { "style": "BADGE_STYLE_TYPE_VERIFIED_ARTIST" } }],
                }})
            } else {
                Value::Null
            })
        })
    }
}

impl About for Fake {
    fn about(&self, _: String) -> BoxFuture<'_, anyhow::Result<Option<(String, String)>>> {
        Box::pin(async {
            Ok(Some((
                "Otuka - Moon (Official Video)".into(),
                "Otuka".into(),
            )))
        })
    }
}

/// yt-dlp's answer: both parts on a server here.
struct Here(String);
impl Resolver for Here {
    fn streams(&self, _: String) -> BoxFuture<'_, anyhow::Result<Streams>> {
        let video = Stream {
            url: self.0.clone(),
            headers: vec![("x-from".into(), "yt-dlp".into())],
        };
        Box::pin(async move { Ok(Streams { video, audio: None }) })
    }
}

fn byte(i: usize) -> u8 {
    (i % 251) as u8
}

/// A video server that answers ranges, only to yt-dlp's headers.
async fn server() -> String {
    serve((0..SIZE).map(byte).collect()).await
}

async fn serve(bytes: Vec<u8>) -> String {
    let file: Arc<Vec<u8>> = Arc::new(bytes);
    let app = axum::Router::new().route(
        "/v",
        axum::routing::get(move |h: HeaderMap| async move {
            assert_eq!(h["x-from"], "yt-dlp");
            let r = h[header::RANGE]
                .to_str()
                .unwrap()
                .strip_prefix("bytes=")
                .unwrap();
            let (a, b) = r.split_once('-').unwrap();
            let a: usize = a.parse().unwrap();
            let size = file.len();
            let b = b.parse::<usize>().unwrap().min(size - 1);
            (
                StatusCode::PARTIAL_CONTENT,
                [(header::CONTENT_RANGE, format!("bytes {a}-{b}/{size}"))],
                file[a..=b].to_vec(),
            )
                .into_response()
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{at}/v")
}

fn module(site: Arc<Fake>, video: String) -> Videos {
    let db = Arc::new(Database::open_in_memory().unwrap());
    Videos::with(
        db,
        Tools::path_only(),
        site.clone(),
        site,
        Arc::new(Here(video)),
    )
    .unwrap()
}

async fn post(v: &Videos, path: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::post(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = v.router().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn song() -> Value {
    json!({ "url": "https://soundcloud.com/otuka/moon", "title": "Moon", "artist": "Otuka", "duration": 200 })
}

#[tokio::test]
async fn a_video_is_found_once_opened_and_served_in_ranges() {
    let site = Arc::new(Fake::default());
    let v = module(site.clone(), server().await);
    // Only a video found for a song can be opened.
    let (s, _) = post(&v, "/open", json!({ "video_id": "vvvvvvvvvvv" })).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    for _ in 0..2 {
        let (s, b) = post(&v, "/find", song()).await;
        assert_eq!(
            (s, b["video_id"].as_str()),
            (StatusCode::OK, Some("vvvvvvvvvvv"))
        );
    }
    assert_eq!(site.searches.load(Ordering::SeqCst), 1, "asked once");

    let (s, b) = post(&v, "/open", json!({ "video_id": "vvvvvvvvvvv" })).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["audio"], Value::Null);
    let path = b["video"]
        .as_str()
        .unwrap()
        .strip_prefix("/api/videos")
        .unwrap()
        .to_string();

    let get = |range: Option<&'static str>| {
        let mut req = Request::get(&path);
        if let Some(r) = range {
            req = req.header(header::RANGE, r);
        }
        v.router().oneshot(req.body(Body::empty()).unwrap())
    };
    // The whole file, fetched in pieces.
    let res = get(None).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()[header::CONTENT_LENGTH],
        SIZE.to_string().as_str()
    );
    let all = to_bytes(res.into_body(), SIZE + 1).await.unwrap();
    assert!(all.len() == SIZE && all.iter().enumerate().all(|(i, b)| *b == byte(i)));
    // A seek.
    let res = get(Some("bytes=9000000-")).await.unwrap();
    assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        res.headers()[header::CONTENT_RANGE],
        format!("bytes 9000000-{}/{SIZE}", SIZE - 1).as_str()
    );
    let tail = to_bytes(res.into_body(), SIZE).await.unwrap();
    assert_eq!((tail.len(), tail[0]), (SIZE - 9_000_000, byte(9_000_000)));
    let res = get(Some("bytes=-5")).await.unwrap();
    assert_eq!(res.status(), StatusCode::RANGE_NOT_SATISFIABLE);
}

#[tokio::test]
async fn a_saved_official_video_is_its_own_video() {
    let site = Arc::new(Fake::default());
    let v = module(site.clone(), String::new());
    let (_, b) = post(
        &v,
        "/find",
        json!({ "url": "https://www.youtube.com/watch?v=ooooooooooo", "title": "Moon", "artist": "Otuka" }),
    )
    .await;
    assert_eq!(b["video_id"], "ooooooooooo");
    assert_eq!(site.searches.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn no_results_is_no_answer_and_the_site_is_left_alone() {
    let site = Arc::new(Fake {
        tired: true,
        ..Default::default()
    });
    let v = module(site.clone(), String::new());
    for _ in 0..2 {
        let (s, b) = post(&v, "/find", song()).await;
        assert_eq!((s, &b["video_id"]), (StatusCode::OK, &Value::Null));
    }
    // Both searches of the first ask, then nothing more.
    assert_eq!(site.searches.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn only_supported_links_are_looked_up() {
    let v = module(Arc::new(Fake::default()), String::new());
    let (s, _) = post(
        &v,
        "/find",
        json!({ "url": "https://evil.example/x", "title": "a" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

/// Sixteen-bit mono WAV of a made-up tune, a chord every half second.
fn wav(seed: u64, secs: usize) -> Vec<u8> {
    let rate = 11_025usize;
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut chord = [0.0f64; 3];
    let mut data = Vec::new();
    for i in 0..secs * rate {
        if i % (rate / 2) == 0 {
            for c in &mut chord {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                *c = 220.0 * 2f64.powf((s % 24) as f64 / 12.0);
            }
        }
        let t = i as f64 / rate as f64;
        let v: f64 = chord
            .iter()
            .map(|f| (t * f * std::f64::consts::TAU).sin())
            .sum();
        data.extend(((v * 6000.0) as i16).to_le_bytes());
    }
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    for n in [
        16u32,
        0x0001_0001,
        rate as u32,
        rate as u32 * 2,
        0x0010_0002,
    ] {
        out.extend(n.to_le_bytes());
    }
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

#[tokio::test]
async fn a_video_is_lined_up_with_the_songs_file_by_sound() {
    if Tools::path_only()
        .find(murmur_core::tools::Tool::Ffmpeg, None)
        .is_err()
    {
        eprintln!("skipped: no ffmpeg");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let song = wav(1, 40);
    let file = dir.path().join("moon.wav");
    std::fs::write(&file, &song).unwrap();
    // The video: five seconds of something else, then the song.
    let mut video = wav(2, 5);
    video.extend(&song[44..]);
    let len = video.len() as u32 - 44;
    video[40..44].copy_from_slice(&len.to_le_bytes());
    video[4..8].copy_from_slice(&(len + 36).to_le_bytes());

    let v = module(Arc::new(Fake::default()), serve(video).await);
    let wanted = || Wanted {
        title: "Moon".into(),
        artist: Some("Otuka".into()),
        duration: Some(40.0),
        url: None,
        file: Some(file.clone()),
    };
    assert!(v.timing("closed", wanted()).await.unwrap().is_none());
    let (token, _) = v.open("vvvvvvvvvvv").await.unwrap();
    let found = v.timing(&token, wanted()).await.unwrap().unwrap();
    let mid = found
        .iter()
        .find(|s| s.from <= 20.0 && s.to > 20.0)
        .unwrap();
    assert!((mid.shift - 5.0).abs() < 0.2, "{found:?}");
    // The video's own waveform, its length and not the song's.
    let shape = v.waveform(&token).await.unwrap().unwrap().peaks;
    assert_eq!(shape.len(), 2000);
    assert_eq!(shape.iter().max(), Some(&255));
    assert!(v.waveform("closed").await.unwrap().is_none());
}

/// Notes the videos it's asked for.
struct Noting(Arc<std::sync::Mutex<Vec<String>>>);

impl Resolver for Noting {
    fn streams(&self, id: String) -> BoxFuture<'_, anyhow::Result<Streams>> {
        self.0.lock().unwrap().push(id);
        Box::pin(async { anyhow::bail!("not here") })
    }
}

#[tokio::test]
async fn the_artists_channel_is_asked_when_no_video_is_listed() {
    for (kind, want) in [
        ("MUSIC_VIDEO_TYPE_OMV", json!("wwwwwwwwwww")),
        // How some artists' own videos are filed.
        (
            "MUSIC_VIDEO_TYPE_OFFICIAL_SOURCE_MUSIC",
            json!("wwwwwwwwwww"),
        ),
        // The still song, on the same channel.
        ("MUSIC_VIDEO_TYPE_ATV", Value::Null),
    ] {
        let site = Arc::new(Fake {
            on_their_channel: Some(kind),
            ..Default::default()
        });
        let v = module(site, String::new());
        let (s, b) = post(&v, "/find", song()).await;
        assert_eq!((s, &b["video_id"]), (StatusCode::OK, &want), "{kind}");
    }
}

#[tokio::test]
async fn a_streams_own_address_is_read_as_the_video_opens() {
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let site = Arc::new(Fake::default());
    let db = Arc::new(Database::open_in_memory().unwrap());
    let v = Videos::with(
        db,
        Tools::path_only(),
        site.clone(),
        site,
        Arc::new(Noting(asked.clone())),
    )
    .unwrap();
    let wanted = Wanted {
        title: "Moon".into(),
        artist: None,
        duration: None,
        url: Some("https://www.youtube.com/watch?v=sssssssssss".into()),
        file: None,
    };
    v.read_ahead("vvvvvvvvvvv", &wanted);
    v.read_ahead("vvvvvvvvvvv", &wanted);
    tokio::task::yield_now().await;
    assert_eq!(*asked.lock().unwrap(), ["sssssssssss"]);
}

#[tokio::test]
async fn a_picked_video_wins_until_looked_for_again() {
    let site = Arc::new(Fake::default());
    let v = module(site.clone(), String::new());
    for link in ["https://soundcloud.com/a/b", "https://evil.example/x", "hi"] {
        let (s, _) = post(&v, "/pick", json!({ "song": song(), "link": link })).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{link}");
    }
    let link = "https://youtu.be/ppppppppppp";
    let (s, b) = post(&v, "/pick", json!({ "song": song(), "link": link })).await;
    assert_eq!((s, &b["video_id"]), (StatusCode::OK, &json!("ppppppppppp")));
    let (_, b) = post(&v, "/find", song()).await;
    assert_eq!(
        (&b["video_id"], &b["picked"]),
        (&json!("ppppppppppp"), &json!(true))
    );
    assert_eq!(site.searches.load(Ordering::SeqCst), 0);
    let (_, b) = post(&v, "/again", song()).await;
    assert_eq!(
        (&b["video_id"], &b["picked"]),
        (&json!("vvvvvvvvvvv"), &json!(false))
    );
}

/// Addresses the server refuses until it's told to read them another way.
struct Refused {
    good: String,
    told: AtomicUsize,
}
impl Resolver for Refused {
    fn streams(&self, _: String) -> BoxFuture<'_, anyhow::Result<Streams>> {
        let url = match self.told.load(Ordering::SeqCst) {
            0 => self.good.replace("/v", "/gone"),
            _ => self.good.clone(),
        };
        let video = Stream {
            url,
            headers: vec![("x-from".into(), "yt-dlp".into())],
        };
        Box::pin(async move { Ok(Streams { video, audio: None }) })
    }
    fn refused(&self, _: &str) {
        self.told.fetch_add(1, Ordering::SeqCst);
    }
}

/// A server that answers `/gone` with 403.
async fn refusing() -> String {
    let file: Arc<Vec<u8>> = Arc::new(wav(1, 20));
    let app = axum::Router::new()
        .route(
            "/gone",
            axum::routing::get(|| async { StatusCode::FORBIDDEN }),
        )
        .route(
            "/v",
            axum::routing::get(move || async move {
                let size = file.len();
                (
                    StatusCode::PARTIAL_CONTENT,
                    [(
                        header::CONTENT_RANGE,
                        format!("bytes 0-{}/{size}", size - 1),
                    )],
                    file.to_vec(),
                )
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{at}/v")
}

fn refused_module(resolver: Arc<Refused>) -> Videos {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let site = Arc::new(Fake::default());
    Videos::with(db, Tools::path_only(), site.clone(), site, resolver).unwrap()
}

#[tokio::test]
async fn a_refused_address_is_read_again_when_opened_again() {
    let resolver = Arc::new(Refused {
        good: refusing().await,
        told: AtomicUsize::new(0),
    });
    let v = refused_module(resolver.clone());
    post(&v, "/find", song()).await;
    for want in [StatusCode::BAD_GATEWAY, StatusCode::OK] {
        let (_, b) = post(&v, "/open", json!({ "video_id": "vvvvvvvvvvv" })).await;
        let path = b["video"].as_str().unwrap();
        let path = path.strip_prefix("/api/videos").unwrap();
        let req = Request::get(path).body(Body::empty()).unwrap();
        assert_eq!(v.router().oneshot(req).await.unwrap().status(), want);
    }
}

#[tokio::test]
async fn listening_gets_a_new_address_when_refused() {
    if Tools::path_only()
        .find(murmur_core::tools::Tool::Ffmpeg, None)
        .is_err()
    {
        eprintln!("skipped: no ffmpeg");
        return;
    }
    let resolver = Arc::new(Refused {
        good: refusing().await,
        told: AtomicUsize::new(0),
    });
    let v = refused_module(resolver.clone());
    let (token, _) = v.open("vvvvvvvvvvv").await.unwrap();
    assert!(v.waveform(&token).await.unwrap().is_some());
    assert_eq!(resolver.told.load(Ordering::SeqCst), 1);
}
