//! The lyrics module against stand-ins for LRCLIB, YouTube Music and NetEase.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{Request, StatusCode};
use axum::response::{IntoResponse, Response};
use murmur_core::tracks::{insert_or_get, NewTrack};
use murmur_core::{Database, Module};
use serde_json::{json, Value};
use tower::ServiceExt;

const VID: &str = "aaaaaaaaaaa";
const VID_PLAIN: &str = "bbbbbbbbbbb";
const VID_FOUND: &str = "ccccccccccc";

#[derive(Clone, Default)]
struct Fake {
    calls: Arc<Mutex<Vec<String>>>,
    down: Arc<Mutex<bool>>,
    /// Someone has since added synced lyrics for "Plain Song".
    timed: Arc<Mutex<bool>>,
    uploads: Arc<Mutex<Vec<(String, Value)>>>,
}

async fn challenge() -> Response {
    let target = format!("00{}", "ff".repeat(31));
    axum::Json(json!({"prefix": "test", "target": target})).into_response()
}

async fn publish(
    State(f): State<Fake>,
    headers: axum::http::HeaderMap,
    axum::Json(body): axum::Json<Value>,
) -> StatusCode {
    let token = headers["x-publish-token"].to_str().unwrap().to_string();
    f.uploads.lock().unwrap().push((token, body));
    StatusCode::CREATED
}

impl Fake {
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

async fn lrclib(State(f): State<Fake>, Query(q): Query<HashMap<String, String>>) -> Response {
    f.calls.lock().unwrap().push(format!(
        "lrclib {} / {}",
        q.get("track_name").cloned().unwrap_or_default(),
        q.get("artist_name").cloned().unwrap_or_default()
    ));
    if *f.down.lock().unwrap() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let t = q.get("track_name").cloned().unwrap_or_default();
    let v = match t.as_str() {
        "Plain Song" if *f.timed.lock().unwrap() => json!([
            {"id": 9, "trackName": "Plain Song", "artistName": "Small Artist", "duration": 120.0,
             "instrumental": false, "plainLyrics": "words only", "syncedLyrics": "[00:05.00]words\n[00:07.00]only"}
        ]),
        "Plain Song" => json!([
            {"id": 1, "trackName": "Plain Song", "artistName": "Small Artist", "duration": 120.0,
             "instrumental": false, "plainLyrics": "words only", "syncedLyrics": null}
        ]),
        "Wrong Song" => json!([
            // Same title, different artist and length: never used.
            {"id": 2, "trackName": "Wrong Song", "artistName": "Somebody Else", "duration": 300.0,
             "instrumental": false, "plainLyrics": "wrong", "syncedLyrics": "[00:01.00]wrong\n[00:02.00]wrong"}
        ]),
        // As LRCLIB does: the first of two artists finds nothing.
        "Duo Song" if q.get("artist_name").is_some_and(|a| a == "One, Two") => json!([
            {"id": 11, "trackName": "Duo Song", "artistName": "One, Two", "duration": 90.0,
             "instrumental": false, "plainLyrics": "both of us", "syncedLyrics": null}
        ]),
        "Karaoke Song" => json!([
            {"id": 4, "trackName": "Karaoke Song", "artistName": "Small Artist", "duration": 180.0,
             "instrumental": false, "plainLyrics": "line timed\nonly",
             "syncedLyrics": "[00:10.00]line timed\n[00:12.00]only"}
        ]),
        "Messy Song" => json!([
            {"id": 20, "trackName": "Messy Song", "artistName": "Small Artist", "duration": 112.0,
             "instrumental": false, "plainLyrics": "a\nb", "syncedLyrics": "[00:01.00]found clean\n[00:02.00]b"},
            {"id": 21, "trackName": "Messy Song (Slowed)", "artistName": "Small Artist", "duration": 140.0,
             "instrumental": false, "plainLyrics": "a\nb", "syncedLyrics": "[00:01.00]slowed\n[00:02.00]b"},
            {"id": 22, "trackName": "Messy Song", "artistName": "Somebody Else", "duration": 140.0,
             "instrumental": false, "plainLyrics": "a\nb", "syncedLyrics": "[00:01.00]wrong\n[00:02.00]b"}
        ]),
        "Real Name Of It" => json!([
            {"id": 23, "trackName": "Real Name Of It", "artistName": "Small Artist", "duration": 99.0,
             "instrumental": false, "plainLyrics": "a\nb", "syncedLyrics": "[00:01.00]as released\n[00:02.00]b"}
        ]),
        "Synced Song" => json!([
            {"id": 3, "trackName": "Synced Song", "artistName": "Small Artist", "duration": 200.5,
             "instrumental": false, "plainLyrics": "I don't know\nwhere we go",
             "syncedLyrics": "[00:10.00]I don't know\n[00:15.50]where we go"}
        ]),
        _ => json!([]),
    };
    axum::Json(v).into_response()
}

/// Deezer's search.
async fn deezer(State(f): State<Fake>, Query(q): Query<HashMap<String, String>>) -> Response {
    let words = q.get("q").cloned().unwrap_or_default();
    f.calls.lock().unwrap().push(format!("deezer {words}"));
    let data = match words.as_str() {
        "Small Artist real name" => json!([
            {"title": "Real Name Of It", "duration": 100, "artist": {"name": "Small Artist"}, "album": {"title": "Tape"}}
        ]),
        _ => json!([]),
    };
    axum::Json(json!({ "data": data })).into_response()
}

async fn ytm(
    State(f): State<Fake>,
    axum::extract::Path(endpoint): axum::extract::Path<String>,
    axum::Json(body): axum::Json<Value>,
) -> Response {
    let client = body["context"]["client"]["clientName"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let what = body["videoId"]
        .as_str()
        .or(body["query"].as_str())
        .or(body["browseId"].as_str())
        .unwrap_or("")
        .to_string();
    f.calls
        .lock()
        .unwrap()
        .push(format!("ytm {endpoint} {client} {what}"));
    if *f.down.lock().unwrap() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let v = match (endpoint.as_str(), what.as_str()) {
        ("search", "Small Artist album cut") => {
            let run = |t: &str| json!({"text": t});
            let column = |runs: Vec<Value>| json!({"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": runs}}});
            json!({"musicResponsiveListItemRenderer": {"playlistItemData": {"videoId": VID_FOUND}, "flexColumns": [
                column(vec![run("Album Cut")]),
                column(vec![run("Small Artist"), run(" • "), run("3:00")])
            ]}})
        }
        // Didn't answer: the UI may search instead.
        ("search", w) if w.contains("Lost Song") => return StatusCode::FORBIDDEN.into_response(),
        ("search", _) => json!({}),
        ("next", VID) | ("next", VID_PLAIN) | ("next", VID_FOUND) => json!({"tabs": [
            {"tabRenderer": {"title": "Lyrics", "endpoint": {"browseEndpoint": {"browseId": format!("MPLYt_{what}")}}}}
        ]}),
        ("next", _) => {
            json!({"tabs": [{"tabRenderer": {"title": "Lyrics", "unselectable": true}}]})
        }
        ("browse", id) if client == "ANDROID_MUSIC" && id == format!("MPLYt_{VID}") => {
            json!({"timedLyricsModel": {"lyricsData": {
                "timedLyricsData": [
                    {"lyricLine": "timed one", "cueRange": {"startTimeMilliseconds": "1000"}},
                    {"lyricLine": "timed two", "cueRange": {"startTimeMilliseconds": "2500"}}
                ],
                "sourceMessage": "Source: LyricFind"
            }}})
        }
        ("browse", id) if client == "ANDROID_MUSIC" && id == format!("MPLYt_{VID_FOUND}") => {
            json!({"timedLyricsModel": {"lyricsData": {
                "timedLyricsData": [
                    {"lyricLine": "found by search", "cueRange": {"startTimeMilliseconds": "500"}},
                    {"lyricLine": "second", "cueRange": {"startTimeMilliseconds": "900"}}
                ]
            }}})
        }
        ("browse", _) if client == "ANDROID_MUSIC" => json!({}),
        ("browse", _) => json!({"musicDescriptionShelfRenderer": {
            "description": {"runs": [{"text": "plain from youtube"}]},
            "footer": {"runs": [{"text": "Source: Musixmatch"}]}
        }}),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    axum::Json(v).into_response()
}

async fn netease_search(
    State(f): State<Fake>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let words = q.get("s").cloned().unwrap_or_default();
    f.calls
        .lock()
        .unwrap()
        .push(format!("netease search {words}"));
    if *f.down.lock().unwrap() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let song = |id: i64, name: &str, artist: &str, ms: i64| json!({"id": id, "name": name, "artists": [{"name": artist}], "album": {"name": "Tape"}, "duration": ms});
    let songs = match words.as_str() {
        "Small Artist Underground Song" => vec![
            // Same song, but no words there: the next one is tried.
            song(10, "Underground Song", "Small Artist", 150_000),
            song(11, "Underground Song", "Small Artist", 151_000),
            song(12, "Underground Song", "Somebody Else", 150_000),
        ],
        "Small Artist Karaoke Song" => vec![song(30, "Karaoke Song", "Small Artist", 180_500)],
        "Small Artist Close Song" => vec![
            // Same artist and length, a word more in the title: only offered.
            song(20, "Close Song (Demo)", "Small Artist", 150_500),
            song(21, "Close Song", "Somebody Else", 150_000),
        ],
        _ => vec![],
    };
    // NetEase answers JSON as text/plain.
    json!({"result": {"songs": songs}, "code": 200})
        .to_string()
        .into_response()
}

async fn lrclib_get(axum::extract::Path(id): axum::extract::Path<i64>) -> Response {
    match id {
        1 => axum::Json(json!({"id": 1, "trackName": "Plain Song", "artistName": "Small Artist",
            "duration": 120.0, "instrumental": false, "plainLyrics": "words only", "syncedLyrics": null}))
        .into_response(),
        3 => axum::Json(json!({"id": 3, "trackName": "Synced Song", "artistName": "Small Artist",
            "duration": 200.5, "instrumental": false, "plainLyrics": "I don't know\nwhere we go",
            "syncedLyrics": "[00:10.00]I don't know\n[00:15.50]where we go"}))
        .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn netease_lyric(
    State(f): State<Fake>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let id = q.get("id").cloned().unwrap_or_default();
    f.calls.lock().unwrap().push(format!("netease lyric {id}"));
    let v = match id.as_str() {
        "11" => {
            json!({"lrc": {"lyric": "[00:00.000] 作词 : Small Artist\n[00:00.500] 作曲 : Producer Guy\n[00:05.00]under the ground\n[00:09.00]still here\n"}})
        }
        "30" => json!({
            "lrc": {"lyric": "[00:10.00]word timed\n[00:12.00]here too\n"},
            "yrc": {"lyric": "[10000,2000](10000,600,0)word (10600,1400,0)timed\n[12000,2000](12000,800,0)here (12800,1200,0)too\n"}
        }),
        "20" => json!({"lrc": {"lyric": "[00:03.00]close one\n[00:06.00]close two\n"}}),
        _ => json!({"nolyric": true, "code": 200}),
    };
    axum::Json(v).into_response()
}

struct Setup {
    router: axum::Router,
    module: murmur_lyrics::Lyrics,
    db: Arc<Database>,
    fake: Fake,
    dir: tempfile::TempDir,
}

async fn setup() -> Setup {
    let fake = Fake::default();
    let app = axum::Router::new()
        .route("/api/search", axum::routing::get(lrclib))
        .route("/api/get/{id}", axum::routing::get(lrclib_get))
        .route("/api/request-challenge", axum::routing::post(challenge))
        .route("/api/publish", axum::routing::post(publish))
        .route("/yt/{endpoint}", axum::routing::post(ytm))
        .route("/dz/search", axum::routing::get(deezer))
        .route("/ne/api/search/get", axum::routing::get(netease_search))
        .route("/ne/api/song/lyric", axum::routing::get(netease_lyric))
        .with_state(fake.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let db = Arc::new(Database::open_in_memory().unwrap());
    let module = murmur_lyrics::Lyrics::start_with(
        db.clone(),
        &format!("http://{addr}"),
        &format!("http://{addr}/yt"),
        &format!("http://{addr}/ne"),
        Duration::ZERO,
    )
    .unwrap()
    .with_deezer(&format!("http://{addr}/dz"));
    let router = axum::Router::new().nest("/api/lyrics", module.router());
    Setup {
        router,
        module,
        db,
        fake,
        dir: tempfile::tempdir().unwrap(),
    }
}

fn add(s: &Setup, t: NewTrack) -> i64 {
    insert_or_get(&s.db.conn(), &t).unwrap().0.id
}

fn song(title: &str, artist: &str, duration: f64) -> NewTrack {
    NewTrack {
        source: "file".into(),
        source_id: Some(format!("{title}-{artist}")),
        title: title.into(),
        artist: Some(artist.into()),
        duration: Some(duration),
        ..Default::default()
    }
}

async fn call(
    r: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let b = Request::builder().method(method).uri(uri);
    let req = match body {
        Some(v) => b
            .header("content-type", "application/json")
            .body(Body::from(v.to_string())),
        None => b.body(Body::empty()),
    }
    .unwrap();
    let res = r.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn youtube_songs_get_synced_lyrics_from_their_own_video() {
    let s = setup().await;
    let url = format!("https://www.youtube.com/watch?v={VID}");
    let (st, v) = call(
        &s.router,
        "GET",
        &format!(
            "/api/lyrics/song?url={}&title=Anything&artist=Someone&duration=100",
            urlencode(&url)
        ),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["state"], "found");
    assert_eq!(v["lyrics"]["source"], "youtube_music");
    assert_eq!(v["lyrics"]["synced"][1]["time"], 2.5);
    assert_eq!(v["lyrics"]["note"], "Source: LyricFind");
    // The other sites are still asked, for a word-timed version; they have
    // none, so YouTube Music's synced lyrics stay.
    assert!(s
        .fake
        .calls()
        .iter()
        .any(|c| c.starts_with("netease search")));
    // Cached: asking again sends nothing.
    let before = s.fake.calls().len();
    let (_, v2) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?url={}&title=Anything", urlencode(&url)),
        None,
    )
    .await;
    assert_eq!(v2, v);
    assert_eq!(s.fake.calls().len(), before);
}

#[tokio::test]
async fn lrclib_synced_beats_youtube_plain() {
    let s = setup().await;
    let id = add(
        &s,
        NewTrack {
            source: "youtube".into(),
            source_id: Some(VID_PLAIN.into()),
            source_url: Some(format!("https://www.youtube.com/watch?v={VID_PLAIN}")),
            ..song("Synced Song", "Small Artist", 201.0)
        },
    );
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["state"], "found");
    assert_eq!(v["lyrics"]["source"], "lrclib");
    assert_eq!(v["lyrics"]["synced"][0]["text"], "I don't know");
    assert_eq!(v["want_search"], false);
}

#[tokio::test]
async fn a_different_song_is_never_shown() {
    let s = setup().await;
    let id = add(&s, song("Wrong Song", "Small Artist", 120.0));
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["state"], "none");
    assert!(v["lyrics"].is_null());
    // YouTube Music was searched already: the UI needn't.
    assert_eq!(v["want_search"], false);
}

#[tokio::test]
async fn plain_lyrics_when_nothing_is_synced() {
    let s = setup().await;
    let id = add(&s, song("Plain Song", "Small Artist", 121.0));
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["lyrics"]["plain"], "words only");
    assert!(v["lyrics"]["synced"].is_null());
}

#[tokio::test]
async fn search_results_are_used_only_when_they_are_the_same_song() {
    let s = setup().await;
    let id = add(&s, song("Lost Song", "Small Artist", 150.0));
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["want_search"], true);
    let results = json!([
        {"url": format!("https://music.youtube.com/watch?v={VID}"), "title": "Lost Song", "artist": "Other Artist", "duration": 150},
        {"url": format!("https://music.youtube.com/watch?v={VID_FOUND}"), "title": "Lost Song (feat. X)", "artist": "Small Artist, X", "duration": 151}
    ]);
    let (st, v) = call(
        &s.router,
        "POST",
        "/api/lyrics/song/candidates",
        Some(json!({"track_id": id, "results": results})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["state"], "found");
    assert_eq!(v["lyrics"]["synced"][0]["text"], "found by search");
    // The other artist's video was never asked.
    assert!(!s
        .fake
        .calls()
        .iter()
        .any(|c| c.contains(&format!("next WEB_REMIX {VID}"))));
}

#[tokio::test]
async fn failed_search_is_remembered() {
    let s = setup().await;
    let id = add(&s, song("Lost Song", "Small Artist", 150.0));
    call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    let (_, v) = call(
        &s.router,
        "POST",
        "/api/lyrics/song/candidates",
        Some(json!({"track_id": id, "results": [
            {"url": format!("https://music.youtube.com/watch?v={VID}"), "title": "Lost Song", "artist": "Small Artist", "duration": 190}
        ]})),
    )
    .await;
    assert_eq!(v["state"], "none");
    assert_eq!(v["want_search"], false);
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["want_search"], false);
}

#[tokio::test]
async fn sites_down_is_an_error_not_no_lyrics() {
    let s = setup().await;
    *s.fake.down.lock().unwrap() = true;
    let id = add(&s, song("Plain Song", "Small Artist", 121.0));
    let (st, _) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_GATEWAY);
    *s.fake.down.lock().unwrap() = false;
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["state"], "found");
}

#[tokio::test]
async fn files_come_first_and_are_searchable() {
    let s = setup().await;
    let path = s.dir.path().join("Synced Song.mp3");
    std::fs::write(&path, b"not audio").unwrap();
    std::fs::write(
        s.dir.path().join("Synced Song.lrc"),
        "[00:01.00]my own words\n[00:03.00]don't stop now\n",
    )
    .unwrap();
    let id = add(
        &s,
        NewTrack {
            file_path: Some(path.to_string_lossy().into_owned()),
            ..song("Synced Song", "Small Artist", 200.0)
        },
    );
    s.module.read_files().await;
    let (_, v) = call(
        &s.router,
        "GET",
        "/api/lyrics/search?q=dont%20stopp%20now",
        None,
    )
    .await;
    let r = &v["results"][0];
    assert_eq!(r["track_id"], id);
    assert_eq!(r["line"], "don't stop now");
    assert_eq!(r["time"], 3.0);
    // Found in the file: nothing online is asked.
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["lyrics"]["source"], "lrc_file");
    assert!(s.fake.calls().is_empty(), "{:?}", s.fake.calls());
}

#[tokio::test]
async fn background_lookup_follows_the_setting() {
    let s = setup().await;
    add(&s, song("Plain Song", "Small Artist", 120.0));
    add(&s, song("Nothing Here", "Small Artist", 120.0));
    let (_, v) = call(&s.router, "GET", "/api/lyrics/settings", None).await;
    assert_eq!(v["settings"]["background"], true);
    assert_eq!(v["library"]["waiting"], 2);
    s.module.look_up_library().await;
    let (_, v) = call(&s.router, "GET", "/api/lyrics/settings", None).await;
    assert_eq!(v["library"]["with_lyrics"], 1);
    assert_eq!(v["library"]["waiting"], 0);
    let (_, v) = call(
        &s.router,
        "PUT",
        "/api/lyrics/settings",
        Some(json!({"background": false})),
    )
    .await;
    assert_eq!(v["settings"]["background"], false);
    add(&s, song("Synced Song", "Small Artist", 200.0));
    let n = s.fake.calls().len();
    s.module.look_up_library().await;
    assert_eq!(s.fake.calls().len(), n);
}

#[tokio::test]
async fn look_again_asks_the_sites_again() {
    let s = setup().await;
    let id = add(&s, song("Nothing Here", "Small Artist", 120.0));
    call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    let n = s.fake.calls().len();
    call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(s.fake.calls().len(), n);
    call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}&refresh=1"),
        None,
    )
    .await;
    assert!(s.fake.calls().len() > n);
}

#[tokio::test]
async fn links_from_other_sites_are_refused() {
    let s = setup().await;
    let (st, _) = call(
        &s.router,
        "GET",
        "/api/lyrics/song?url=https%3A%2F%2Fexample.com%2Fsong&title=x",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

fn days_pass(s: &Setup, days: u32) {
    s.db.conn()
        .execute(
            "UPDATE lyrics SET checked_at = datetime('now', ?1)",
            [format!("-{days} days")],
        )
        .unwrap();
}

async fn get(s: &Setup, id: i64, more: &str) -> (StatusCode, Value) {
    let uri = format!("/api/lyrics/song?track_id={id}{more}");
    call(&s.router, "GET", &uri, None).await
}

#[tokio::test]
async fn plain_lyrics_are_checked_again_for_synced_ones() {
    let s = setup().await;
    let id = add(&s, song("Plain Song", "Small Artist", 120.0));
    let (_, v) = get(&s, id, "").await;
    assert_eq!(v["lyrics"]["plain"], "words only");
    assert_eq!(v["recheck"], false);
    *s.fake.timed.lock().unwrap() = true;
    // Checked a moment ago: not asked again.
    let before = s.fake.calls().len();
    let (_, v) = get(&s, id, "&again=1").await;
    assert!(v["lyrics"]["synced"].is_null());
    assert_eq!(s.fake.calls().len(), before);
    // A week on, what's kept shows at once and says it's due.
    days_pass(&s, 8);
    let (_, v) = get(&s, id, "").await;
    assert!(v["lyrics"]["synced"].is_null());
    assert_eq!(v["recheck"], true);
    assert_eq!(s.fake.calls().len(), before);
    let (_, v) = get(&s, id, "&again=1").await;
    assert_eq!(v["lyrics"]["synced"][0]["time"], 5.0);
    assert_eq!(v["recheck"], false);
    // One entry for the site, not its old words beside its new ones.
    assert_eq!(v["sources"], json!([]));
}

#[tokio::test]
async fn the_background_lookup_checks_old_plain_lyrics() {
    let s = setup().await;
    let id = add(&s, song("Plain Song", "Small Artist", 120.0));
    get(&s, id, "").await;
    *s.fake.timed.lock().unwrap() = true;
    days_pass(&s, 8);
    s.module.look_up_library().await;
    let (_, v) = get(&s, id, "").await;
    assert!(
        v["lyrics"]["synced"].is_null(),
        "too soon for the background"
    );
    days_pass(&s, 31);
    s.module.look_up_library().await;
    let (_, v) = get(&s, id, "").await;
    assert_eq!(v["lyrics"]["synced"][0]["time"], 5.0);
}

#[tokio::test]
async fn looking_again_keeps_the_lyrics_when_the_sites_are_down() {
    let s = setup().await;
    let id = add(&s, song("Plain Song", "Small Artist", 120.0));
    get(&s, id, "").await;
    *s.fake.down.lock().unwrap() = true;
    let (st, _) = get(&s, id, "&refresh=1").await;
    assert_eq!(st, StatusCode::BAD_GATEWAY);
    let (_, v) = get(&s, id, "").await;
    assert_eq!(v["lyrics"]["plain"], "words only");
    *s.fake.down.lock().unwrap() = false;
    *s.fake.timed.lock().unwrap() = true;
    let (_, v) = get(&s, id, "&refresh=1").await;
    assert_eq!(v["lyrics"]["synced"][0]["time"], 5.0);
}

async fn share(s: &Setup, id: i64, names: Value) -> (StatusCode, Value) {
    let body = json!({"track_id": id, "as": names});
    call(&s.router, "POST", "/api/lyrics/song/share", Some(body)).await
}

async fn can_share(s: &Setup, id: i64) -> Value {
    let uri = format!("/api/lyrics/song/share?track_id={id}");
    call(&s.router, "GET", &uri, None).await.1
}

#[tokio::test]
async fn timed_lyrics_are_shared_only_when_asked() {
    let s = setup().await;
    let id = add(&s, song("My Song", "Me", 125.4));
    let lines = json!([{"text": "one", "time": 1.5}, {"text": "", "time": null}, {"text": "two", "time": 62.0}]);
    put_own(&s, json!({"track_id": id}), lines).await;
    let p = can_share(&s, id).await;
    assert_eq!(p["blocked"], Value::Null, "{p}");
    assert_eq!(p["album"], "My Song");
    assert_eq!(p["synced"], true);
    assert_eq!(p["replaces"], false);
    assert!(s.fake.uploads.lock().unwrap().is_empty());

    let (st, _) = share(
        &s,
        id,
        json!({"title": "My Song", "artist": " ", "album": "x"}),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, v) = share(
        &s,
        id,
        json!({"title": "My Song", "artist": "Me", "album": "My Album"}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let (token, body) = s.fake.uploads.lock().unwrap()[0].clone();
    assert!(token.starts_with("test:"));
    assert_eq!(
        body,
        json!({"trackName": "My Song", "artistName": "Me", "albumName": "My Album", "duration": 125.0,
               "plainLyrics": "one\ntwo", "syncedLyrics": "[00:01.50] one\n[01:02.00] two"})
    );
}

#[tokio::test]
async fn what_a_site_already_has_is_not_shared() {
    let s = setup().await;
    // The site's words, saved as the user's own without timing them.
    let id = add(&s, song("Plain Song", "Small Artist", 120.0));
    get(&s, id, "").await;
    put_own(
        &s,
        json!({"track_id": id}),
        json!([{"text": "words only", "time": null}]),
    )
    .await;
    assert!(can_share(&s, id).await["blocked"]
        .as_str()
        .unwrap()
        .contains("another site"));
    // Timed by them, the timings are theirs to share.
    put_own(
        &s,
        json!({"track_id": id}),
        json!([{"text": "words only", "time": 4.0}]),
    )
    .await;
    let p = can_share(&s, id).await;
    assert_eq!(p["blocked"], Value::Null, "{p}");
    assert_eq!(p["replaces"], true);

    // A site's synced lyrics, saved unchanged.
    let id = add(&s, song("Synced Song", "Small Artist", 200.0));
    get(&s, id, "").await;
    let theirs =
        json!([{"text": "I don't know", "time": 10.0}, {"text": "where we go", "time": 15.5}]);
    put_own(&s, json!({"track_id": id}), theirs).await;
    assert!(can_share(&s, id).await["blocked"]
        .as_str()
        .unwrap()
        .contains("already has these"));
    let (st, _) = share(
        &s,
        id,
        json!({"title": "Synced Song", "artist": "Small Artist", "album": "x"}),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(s.fake.uploads.lock().unwrap().is_empty());
}

#[tokio::test]
async fn plain_words_never_replace_synced_ones() {
    let s = setup().await;
    let id = add(&s, song("Synced Song", "Small Artist", 200.0));
    put_own(
        &s,
        json!({"track_id": id}),
        json!([{"text": "my own words", "time": null}]),
    )
    .await;
    let p = can_share(&s, id).await;
    assert!(
        p["blocked"]
            .as_str()
            .unwrap()
            .contains("already has synced"),
        "{p}"
    );
}

/// A song whose file sits beside an `.lrc` file with these words.
fn with_words(s: &Setup, title: &str, lrc: &str) -> i64 {
    let file = s.dir.path().join(format!("{title}.mp3"));
    std::fs::write(&file, b"not really audio").unwrap();
    std::fs::write(file.with_extension("lrc"), lrc).unwrap();
    add(
        s,
        NewTrack {
            file_path: Some(file.to_string_lossy().into_owned()),
            ..song(title, "Small Artist", 120.0)
        },
    )
}

async fn find(s: &Setup, ids: Value) -> Value {
    let body = json!({"track_ids": ids});
    let (st, v) = call(&s.router, "POST", "/api/lyrics/find", Some(body)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    s.module.find_waiting().await;
    call(&s.router, "GET", "/api/lyrics/find", None).await.1
}

#[tokio::test]
async fn new_lyrics_are_found_for_many_songs_and_can_be_undone() {
    let s = setup().await;
    *s.fake.timed.lock().unwrap() = true;
    // Unsynced words in the file: until now these never got synced ones.
    let plain = with_words(&s, "Plain Song", "words from the file");
    s.module.read_files().await;
    let (_, v) = get(&s, plain, "").await;
    assert_eq!(v["lyrics"]["source"], "lrc_file");
    assert!(s.fake.calls().is_empty());
    let synced = with_words(&s, "Synced Song", "[00:01.00]mine\n[00:02.00]file");
    let owned = add(&s, song("Karaoke Song", "Small Artist", 180.0));
    put_own(
        &s,
        json!({"track_id": owned}),
        json!([{"text": "typed", "time": null}]),
    )
    .await;
    let missing = add(&s, song("Nowhere Song", "Small Artist", 90.0));

    let st = find(&s, Value::Null).await;
    assert_eq!(
        (
            st["total"].clone(),
            st["synced"].clone(),
            st["kept"].clone(),
            st["same"].clone()
        ),
        (json!(4), json!(1), json!(2), json!(1)),
        "{st}"
    );
    let (_, v) = get(&s, plain, "").await;
    assert_eq!(v["lyrics"]["source"], "lrclib");
    assert_eq!(v["lyrics"]["synced"][0]["time"], 5.0);
    let (_, v) = get(&s, synced, "").await;
    assert_eq!(v["lyrics"]["synced"][0]["text"], "mine");
    let (_, v) = get(&s, owned, "").await;
    assert_eq!(v["lyrics"]["plain"], "typed");
    assert_eq!(get(&s, missing, "").await.1["state"], "none");

    let (_, st) = call(&s.router, "POST", "/api/lyrics/find/undo", None).await;
    assert_eq!(st["total"], 0);
    let (_, v) = get(&s, plain, "").await;
    assert_eq!(v["lyrics"]["source"], "lrc_file");
    assert_eq!(v["lyrics"]["plain"], "words from the file");
}

#[tokio::test]
async fn file_lyrics_can_be_dropped_for_online_ones_and_brought_back() {
    let s = setup().await;
    let found = with_words(&s, "Plain Song", "[00:01.00]mine\n[00:02.00]file");
    let nowhere = with_words(&s, "Nowhere Song", "words from the file");
    let owned = with_words(&s, "Karaoke Song", "words from the file");
    put_own(
        &s,
        json!({"track_id": owned}),
        json!([{"text": "typed", "time": null}]),
    )
    .await;
    // Never had any, so it doesn't count as having lost them.
    add(&s, song("Bare Song", "Small Artist", 90.0));
    *s.fake.timed.lock().unwrap() = true;
    s.module.read_files().await;
    let file = s.dir.path().join("Plain Song.lrc");

    let body = json!({"track_ids": null, "drop_files": true});
    let (st, v) = call(&s.router, "POST", "/api/lyrics/find", Some(body)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["files_off"], 4);
    s.module.find_waiting().await;
    let (_, st) = call(&s.router, "GET", "/api/lyrics/find", None).await;
    assert_eq!(st["none"], 1, "{st}");

    // Reading the files again doesn't bring them back.
    s.module.read_files().await;
    let (_, v) = get(&s, found, "&refresh=1").await;
    assert_eq!(v["lyrics"]["source"], "lrclib");
    assert_eq!(v["sources"], json!([]));
    assert_eq!(get(&s, nowhere, "").await.1["state"], "none");
    assert_eq!(get(&s, owned, "").await.1["lyrics"]["plain"], "typed");
    assert!(std::fs::read_to_string(&file).unwrap().contains("mine"));

    let (_, st) = call(&s.router, "POST", "/api/lyrics/find/undo", None).await;
    assert_eq!(st["files_off"], 0, "{st}");
    assert_eq!(get(&s, found, "").await.1["lyrics"]["source"], "lrc_file");
    assert_eq!(
        get(&s, nowhere, "").await.1["lyrics"]["plain"],
        "words from the file"
    );

    // Also without Undo, once that run is long gone.
    let body = json!({"track_ids": [nowhere], "drop_files": true});
    call(&s.router, "POST", "/api/lyrics/find", Some(body)).await;
    s.module.find_waiting().await;
    find(&s, json!([found])).await;
    assert_eq!(get(&s, nowhere, "").await.1["state"], "none");
    call(&s.router, "POST", "/api/lyrics/find/use-files", None).await;
    assert_eq!(
        get(&s, nowhere, "").await.1["lyrics"]["plain"],
        "words from the file"
    );
}

#[tokio::test]
async fn lyrics_of_a_file_not_read_yet_count_as_lost() {
    let s = setup().await;
    with_words(&s, "Nowhere Song", "words from the file");
    let body = json!({"track_ids": null, "drop_files": true});
    call(&s.router, "POST", "/api/lyrics/find", Some(body)).await;
    s.module.find_waiting().await;
    let (_, st) = call(&s.router, "GET", "/api/lyrics/find", None).await;
    assert_eq!(st["none"], 1, "{st}");
}

#[tokio::test]
async fn a_song_by_two_artists_is_asked_for_with_both() {
    let s = setup().await;
    let id = add(&s, song("Duo Song", "One, Two", 90.0));
    let (_, v) = get(&s, id, "").await;
    assert_eq!(v["lyrics"]["plain"], "both of us");
}

#[tokio::test]
async fn songs_nobody_answers_for_are_not_counted_as_checked() {
    let s = setup().await;
    let id = with_words(&s, "Plain Song", "words from the file");
    *s.fake.down.lock().unwrap() = true;
    let st = find(&s, json!([id])).await;
    assert_eq!(st["failed"], 1, "{st}");
    assert_eq!(st["same"], 0);
    let (_, v) = get(&s, id, "").await;
    assert_eq!(v["lyrics"]["plain"], "words from the file");
}

#[tokio::test]
async fn look_again_asks_the_sites_past_the_files_synced_lyrics() {
    let s = setup().await;
    let id = with_words(&s, "Synced Song", "[00:01.00]mine\n[00:02.00]file");
    get(&s, id, "").await;
    assert!(s.fake.calls().is_empty());
    let (_, v) = get(&s, id, "&refresh=1").await;
    assert_eq!(v["lyrics"]["source"], "lrc_file");
    assert!(!s.fake.calls().is_empty());
}

fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

#[tokio::test]
async fn online_lyric_search_lists_only_songs_whose_words_hold_the_line() {
    let s = setup().await;
    let songs = json!([
        // Its own video has timed lyrics "timed one / timed two".
        {"url": format!("https://music.youtube.com/watch?v={VID}"), "title": "Has It", "artist": "A", "duration": 100,
         "cover_url": "https://lh3.googleusercontent.com/x"},
        // Plain lyrics from YouTube Music that don't hold the words.
        {"url": format!("https://music.youtube.com/watch?v={VID_PLAIN}"), "title": "Lacks It", "artist": "B", "duration": 100}
    ]);
    let (st, v) = call(
        &s.router,
        "POST",
        "/api/lyrics/search/online",
        Some(json!({"q": "timd one timed", "songs": songs})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let r = v["results"].as_array().unwrap();
    assert_eq!(r.len(), 1, "{v}");
    assert_eq!(r[0]["title"], "Has It");
    assert_eq!(r[0]["cover_url"], "https://lh3.googleusercontent.com/x");
    assert_eq!(r[0]["time"], 1.0);
    // What was fetched is kept: the next search finds it locally.
    let (_, v) = call(&s.router, "GET", "/api/lyrics/search?q=timed%20two", None).await;
    assert_eq!(v["results"][0]["title"], "Has It");
    // Empty words and too many songs are refused.
    let (st, _) = call(
        &s.router,
        "POST",
        "/api/lyrics/search/online",
        Some(json!({"q": " ", "songs": []})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn netease_fills_in_when_the_others_have_nothing() {
    let s = setup().await;
    let id = add(&s, song("Underground Song", "Small Artist", 150.4));
    let (st, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["state"], "found");
    assert_eq!(v["lyrics"]["source"], "netease");
    // The credit lines at the top are gone.
    assert_eq!(v["lyrics"]["synced"][0]["text"], "under the ground");
    assert_eq!(v["lyrics"]["synced"].as_array().unwrap().len(), 2);
    let calls = s.fake.calls();
    // The empty entry was tried first, the other artist's never.
    assert!(calls.contains(&"netease lyric 10".to_string()), "{calls:?}");
    assert!(
        !calls.contains(&"netease lyric 12".to_string()),
        "{calls:?}"
    );
}

#[tokio::test]
async fn close_netease_results_are_only_offered_until_picked() {
    let s = setup().await;
    let id = add(&s, song("Close Song", "Small Artist", 150.0));
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["state"], "none");
    let offered = v["possible"].as_array().unwrap();
    assert_eq!(offered.len(), 1, "{v}");
    assert_eq!(offered[0]["id"], 20);
    assert_eq!(offered[0]["source"], "netease");
    assert!(!s.fake.calls().contains(&"netease lyric 20".to_string()));
    // Still offered from the cache.
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["possible"][0]["id"], 20);
    // Only an offered song can be picked.
    let (st, _) = call(
        &s.router,
        "POST",
        "/api/lyrics/song/possible",
        Some(json!({"track_id": id, "id": 21})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, v) = call(
        &s.router,
        "POST",
        "/api/lyrics/song/possible",
        Some(json!({"track_id": id, "id": 20})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["state"], "found");
    assert_eq!(v["lyrics"]["source"], "netease");
    assert_eq!(v["lyrics"]["note"], "Picked by you");
    assert_eq!(v["possible"], json!([]));
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["lyrics"]["synced"][0]["text"], "close one");
}

#[tokio::test]
async fn saying_none_of_them_stops_the_offer() {
    let s = setup().await;
    let id = add(&s, song("Close Song", "Small Artist", 150.0));
    call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    let (st, v) = call(
        &s.router,
        "POST",
        "/api/lyrics/song/possible",
        Some(json!({"track_id": id, "id": null})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["state"], "none");
    assert_eq!(v["possible"], json!([]));
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["possible"], json!([]));
}

/// Word by word is off by default.
async fn karaoke_on(s: &Setup) {
    let (st, _) = call(
        &s.router,
        "PUT",
        "/api/lyrics/settings",
        Some(json!({"background": false, "karaoke": true})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
}

#[tokio::test]
async fn word_timed_lyrics_win_over_line_timed() {
    let s = setup().await;
    karaoke_on(&s).await;
    let id = add(&s, song("Karaoke Song", "Small Artist", 180.0));
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["lyrics"]["source"], "netease", "{v}");
    assert_eq!(v["lyrics"]["synced"][0]["text"], "word timed");
    assert_eq!(v["lyrics"]["synced"][0]["words"][1]["text"], "timed");
    assert_eq!(v["lyrics"]["synced"][0]["words"][1]["time"], 10.6);
}

#[tokio::test]
async fn lyrics_kept_from_before_are_checked_once_for_word_timing() {
    let s = setup().await;
    karaoke_on(&s).await;
    let karaoke = add(&s, song("Karaoke Song", "Small Artist", 180.0));
    let plain_only = add(&s, song("Nothing Here", "Small Artist", 120.0));
    // As an earlier version left them: line-timed, word timing never looked for.
    for (id, text) in [(karaoke, "old line"), (plain_only, "kept line")] {
        let lines = vec![
            murmur_lyrics::lrc::Line::new(1.0, text),
            murmur_lyrics::lrc::Line::new(2.0, "second"),
        ];
        let e = murmur_lyrics::store::Entry {
            key: format!("t:{id}"),
            track_id: Some(id),
            url: None,
            title: "x".into(),
            artist: None,
            duration: None,
            found: Some(murmur_lyrics::store::Found {
                lyrics: murmur_lyrics::lrc::Lyrics::from_lines(lines),
                source: "youtube_music".into(),
                note: None,
            }),
            tried: vec!["online".into(), "ytm_search".into()],
            possible: None,
            others: None,
            age_days: 0.0,
        };
        murmur_lyrics::store::put(&s.db.conn(), &e).unwrap();
    }
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={karaoke}"),
        None,
    )
    .await;
    assert_eq!(v["lyrics"]["source"], "netease", "{v}");
    // Nothing word-timed anywhere: the old lyrics stay, and aren't asked about again.
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={plain_only}"),
        None,
    )
    .await;
    assert_eq!(v["lyrics"]["synced"][0]["text"], "kept line", "{v}");
    let n = s.fake.calls().len();
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={plain_only}"),
        None,
    )
    .await;
    assert_eq!(v["lyrics"]["synced"][0]["text"], "kept line");
    assert_eq!(s.fake.calls().len(), n);
}

#[tokio::test]
async fn nothing_found_before_netease_is_asked_again_once() {
    let s = setup().await;
    let id = add(&s, song("Underground Song", "Small Artist", 150.4));
    let e = murmur_lyrics::store::Entry {
        key: format!("t:{id}"),
        track_id: Some(id),
        url: None,
        title: "Underground Song".into(),
        artist: Some("Small Artist".into()),
        duration: Some(150.4),
        found: None,
        tried: vec!["online".into()],
        possible: None,
        others: None,
        age_days: 0.0,
    };
    murmur_lyrics::store::put(&s.db.conn(), &e).unwrap();
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["lyrics"]["source"], "netease", "{v}");
}

#[tokio::test]
async fn every_site_version_can_be_switched_to() {
    let s = setup().await;
    karaoke_on(&s).await;
    let id = add(&s, song("Karaoke Song", "Small Artist", 180.0));
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["lyrics"]["source"], "netease", "{v}");
    let sources = v["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 2, "{v}");
    assert_eq!(sources[0]["source"], "netease");
    assert_eq!(sources[0]["kind"], "word");
    assert_eq!(sources[0]["current"], true);
    assert_eq!(sources[1]["source"], "lrclib");
    assert_eq!(sources[1]["kind"], "line");
    let (st, v) = call(
        &s.router,
        "POST",
        "/api/lyrics/song/source",
        Some(json!({"track_id": id, "source": "lrclib"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["lyrics"]["source"], "lrclib");
    assert_eq!(v["sources"][0]["source"], "lrclib");
    assert_eq!(v["sources"][1]["source"], "netease");
    // The pick is kept: asking again doesn't switch back.
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["lyrics"]["source"], "lrclib");
    let (st, _) = call(
        &s.router,
        "POST",
        "/api/lyrics/song/source",
        Some(json!({"track_id": id, "source": "genius"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn karaoke_off_keeps_the_sites_order() {
    let s = setup().await;
    let id = add(&s, song("Karaoke Song", "Small Artist", 180.0));
    let (st, _) = call(
        &s.router,
        "PUT",
        "/api/lyrics/settings",
        Some(json!({"background": false, "karaoke": false})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    // LRCLIB comes before NetEase; the word-timed NetEase version is the other choice.
    assert_eq!(v["lyrics"]["source"], "lrclib", "{v}");
    assert_eq!(v["sources"][0]["source"], "lrclib");
    assert_eq!(v["sources"][0]["current"], true);
    assert_eq!(v["sources"][1]["source"], "netease");
    call(
        &s.router,
        "PUT",
        "/api/lyrics/settings",
        Some(json!({"background": false, "karaoke": true})),
    )
    .await;
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["lyrics"]["source"], "netease");
}

async fn put_own(s: &Setup, song: Value, lines: Value) -> (StatusCode, Value) {
    let mut body = song;
    body["lines"] = lines;
    call(&s.router, "PUT", "/api/lyrics/song/own", Some(body)).await
}

#[tokio::test]
async fn own_lyrics_win_and_no_site_is_asked() {
    let s = setup().await;
    let id = add(&s, song("Synced Song", "Small Artist", 200.0));
    let uri = format!("/api/lyrics/song?track_id={id}");
    call(&s.router, "GET", &uri, None).await;
    let asked = s.fake.calls().len();

    let (st, v) = put_own(
        &s,
        json!({ "track_id": id }),
        json!([{ "text": "my words", "time": 3.0 }, { "text": "still mine", "time": 5.5 }]),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["before"], Value::Null);
    let (_, v) = call(&s.router, "GET", &uri, None).await;
    assert_eq!(v["lyrics"]["source"], "yours");
    assert_eq!(v["lyrics"]["synced"][1]["time"], 5.5);
    assert_eq!(v["sources"][0]["current"], true);
    assert_eq!(v["sources"][1]["source"], "lrclib");
    assert_eq!(v["sources"][1]["current"], false);
    assert_eq!(s.fake.calls().len(), asked, "nothing was asked again");

    // Lyric search finds these, not the site's.
    let (_, r) = call(&s.router, "GET", "/api/lyrics/search?q=still%20mine", None).await;
    assert_eq!(r["results"][0]["track_id"], id);
    let (_, r) = call(
        &s.router,
        "GET",
        "/api/lyrics/search?q=where%20we%20go",
        None,
    )
    .await;
    assert_eq!(r["results"], json!([]));

    // Another version can show instead, and theirs again.
    let pick = |x: &str| json!({ "track_id": id, "source": x });
    let (_, v) = call(
        &s.router,
        "POST",
        "/api/lyrics/song/source",
        Some(pick("lrclib")),
    )
    .await;
    assert_eq!(v["lyrics"]["source"], "lrclib");
    assert_eq!(v["sources"][0]["source"], "yours");
    let (_, v) = call(&s.router, "GET", &uri, None).await;
    assert_eq!(v["lyrics"]["source"], "lrclib");
    let (_, v) = call(
        &s.router,
        "POST",
        "/api/lyrics/song/source",
        Some(pick("yours")),
    )
    .await;
    assert_eq!(v["lyrics"]["source"], "yours");

    // Looking again asks the sites, and keeps theirs.
    let (_, v) = call(&s.router, "GET", &format!("{uri}&refresh=1"), None).await;
    assert!(s.fake.calls().len() > asked);
    assert_eq!(v["lyrics"]["source"], "yours");

    // Removed: the site's lyrics show, and the lines come back for Undo.
    let (_, v) = call(
        &s.router,
        "DELETE",
        &format!("/api/lyrics/song/own?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["answer"]["lyrics"]["source"], "lrclib");
    assert_eq!(v["before"][0]["text"], "my words");
}

#[tokio::test]
async fn own_lyrics_half_timed_show_as_plain_and_keep_their_times() {
    let s = setup().await;
    let id = add(&s, song("Nobody Has It", "Small Artist", 200.0));
    let lines = json!([{ "text": "one", "time": 1.0 }, { "text": "", "time": null }, { "text": "two", "time": null }]);
    let (_, v) = put_own(&s, json!({ "track_id": id }), lines.clone()).await;
    assert_eq!(v["answer"]["lyrics"]["synced"], Value::Null);
    assert_eq!(v["answer"]["lyrics"]["plain"], "one\n\ntwo");
    assert_eq!(v["answer"]["sources"], json!([]));
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song/own?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["own"]["lines"], lines);
    // No words, or times out of order: refused, and what's there stays.
    for bad in [
        json!([{ "text": " ", "time": null }]),
        json!([{ "text": "a", "time": 4 }, { "text": "b", "time": 2 }]),
    ] {
        let (st, _) = put_own(&s, json!({ "track_id": id }), bad).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
    }
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/lyrics/song/own?track_id={id}"),
        None,
    )
    .await;
    assert_eq!(v["own"]["lines"], lines);
}

#[tokio::test]
async fn own_lyrics_follow_a_streaming_song_in_and_out_of_the_library() {
    let s = setup().await;
    let url = format!("https://www.youtube.com/watch?v={VID_PLAIN}");
    let stream = json!({ "url": url, "title": "Stream", "artist": "Small Artist" });
    let (st, v) = put_own(&s, stream, json!([{ "text": "mine", "time": null }])).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let mut t = song("Stream", "Small Artist", 100.0);
    t.source = "youtube".into();
    t.source_id = Some(VID_PLAIN.into());
    t.source_url = Some(url.clone());
    let id = add(&s, t);
    let by_id = format!("/api/lyrics/song?track_id={id}");
    let (_, v) = call(&s.router, "GET", &by_id, None).await;
    assert_eq!(v["lyrics"]["plain"], "mine");
    // Changed as a library song, then the song is removed.
    put_own(
        &s,
        json!({ "track_id": id }),
        json!([{ "text": "mine now", "time": null }]),
    )
    .await;
    s.db.conn()
        .execute("DELETE FROM tracks WHERE id = ?1", [id])
        .unwrap();
    let by_url = format!("/api/lyrics/song?url={}&title=Stream", urlencode(&url));
    let (_, v) = call(&s.router, "GET", &by_url, None).await;
    assert_eq!(v["lyrics"]["plain"], "mine now");
    let n: i64 =
        s.db.conn()
            .query_row("SELECT COUNT(*) FROM own_lyrics", [], |r| r.get(0))
            .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn own_lyrics_say_whether_they_were_written_or_edited() {
    let s = setup().await;
    let id = add(&s, song("Synced Song", "Small Artist", 200.0));
    let uri = format!("/api/lyrics/song?track_id={id}");
    let (_, v) = call(&s.router, "GET", &uri, None).await;
    let line = v["lyrics"]["synced"][0]["text"].clone();
    let me = || json!({ "track_id": id });

    // Some of the site's lines kept, or only timed: edited.
    let theirs = json!([{ "text": line, "time": 1.0 }, { "text": "my words", "time": 3.0 }]);
    let (_, v) = put_own(&s, me(), theirs.clone()).await;
    assert_eq!(v["answer"]["lyrics"]["note"], "edited");
    // Saved before this was kept: worked out from what the site has.
    s.db.conn()
        .execute("UPDATE own_lyrics SET edited = NULL", [])
        .unwrap();
    let (_, v) = call(&s.router, "GET", &uri, None).await;
    assert_eq!(v["lyrics"]["note"], "edited");

    // Nothing of the site's left: written by them, and it stays so.
    let mine = json!([{ "text": "my words", "time": 3.0 }]);
    let (_, v) = put_own(&s, me(), mine).await;
    assert_eq!(v["answer"]["lyrics"]["note"], Value::Null);
    let (_, v) = put_own(&s, me(), theirs).await;
    assert_eq!(v["answer"]["lyrics"]["note"], Value::Null);
}

#[tokio::test]
async fn search_reads_new_files_and_lists_a_saved_stream_once() {
    let s = setup().await;
    let file = s.dir.path().join("new.mp3");
    std::fs::write(&file, b"not really audio").unwrap();
    std::fs::write(
        file.with_extension("lrc"),
        "[00:07.00]only in the file\n[00:09.00]and no other\n",
    )
    .unwrap();
    let mut t = song("Fresh", "A", 100.0);
    t.file_path = Some(file.display().to_string());
    let id = add(&s, t);
    // Added a moment ago: nothing has read it yet, and no site is asked.
    let (status, body) = call(&s.router, "GET", "/api/lyrics/search?q=only+in+the", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["results"][0]["track_id"], id);
    assert_eq!(body["results"][0]["time"], 7.0);

    // Lyrics found while streaming, then the song saved to the library.
    let url = "https://www.youtube.com/watch?v=abcdefghijk";
    s.db.conn()
        .execute(
            "INSERT INTO lyrics (key, url, title, found, plain, source)
             VALUES ('u:' || ?1, ?1, 'Saved later', 1, 'words from the stream', 'lrclib')",
            [url],
        )
        .unwrap();
    let mut t = song("Saved later", "B", 100.0);
    t.source_url = Some(url.into());
    let saved = add(&s, t);
    let (_, body) = call(
        &s.router,
        "GET",
        "/api/lyrics/search?q=words+from+the",
        None,
    )
    .await;
    assert_eq!(body["results"].as_array().unwrap().len(), 1);
    assert_eq!(body["results"][0]["track_id"], saved);
}

async fn look_up(s: &Setup, id: i64, names: Option<(&str, &str)>) -> (StatusCode, Value) {
    let mut body = json!({"track_id": id});
    if let Some((title, artist)) = names {
        body["as"] = json!({"title": title, "artist": artist});
    }
    call(&s.router, "POST", "/api/lyrics/song/lookup", Some(body)).await
}

async fn pick(s: &Setup, id: i64, source: &str, entry: &str) -> (StatusCode, Value) {
    let body = json!({"track_id": id, "pick": {"source": source, "id": entry}});
    call(&s.router, "POST", "/api/lyrics/song/pick", Some(body)).await
}

#[tokio::test]
async fn lyrics_looked_up_by_hand_are_picked_and_can_be_undone() {
    let s = setup().await;
    let id = with_words(&s, "Messy Name", "words from the file");
    let (_, v) = get(&s, id, "").await;
    assert_eq!(v["lyrics"]["source"], "lrc_file");

    // Under its own name nothing is there; under the typed one, something.
    let (st, v) = look_up(&s, id, None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["results"], json!([]));
    let (_, v) = look_up(&s, id, Some(("Synced Song", "Someone Else"))).await;
    let hit = &v["results"][0];
    assert_eq!(
        (&hit["source"], &hit["id"], &hit["kind"], &hit["artist"]),
        (
            &json!("lrclib"),
            &json!("3"),
            &json!("line"),
            &json!("Small Artist")
        ),
        "{v}"
    );
    // Looking changes nothing.
    assert_eq!(get(&s, id, "").await.1["lyrics"]["source"], "lrc_file");

    let (st, v) = pick(&s, id, "lrclib", "3").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["answer"]["lyrics"]["source"], "lrclib");
    assert_eq!(v["answer"]["lyrics"]["note"], "Picked by you");
    // The file's stay one to switch to.
    assert_eq!(v["answer"]["sources"][1]["source"], "lrc_file");

    let body = json!({"track_id": id, "undo": v["undo"]});
    let (st, v) = call(&s.router, "POST", "/api/lyrics/song/pick/undo", Some(body)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["lyrics"]["source"], "lrc_file");
}

#[tokio::test]
async fn netease_entries_with_words_are_offered_and_own_lyrics_are_kept() {
    let s = setup().await;
    let id = add(&s, song("Underground Song", "Small Artist", 150.0));
    put_own(
        &s,
        json!({"track_id": id}),
        json!([{"text": "typed", "time": null}]),
    )
    .await;
    let (_, v) = look_up(&s, id, None).await;
    let hits = v["results"].as_array().unwrap();
    assert_eq!(hits.len(), 1, "{v}");
    assert_eq!(
        (&hits[0]["source"], &hits[0]["id"]),
        (&json!("netease"), &json!("11"))
    );

    let (_, v) = pick(&s, id, "netease", "11").await;
    assert_eq!(v["answer"]["lyrics"]["source"], "netease");
    assert_eq!(v["answer"]["sources"][0]["source"], "yours", "{v}");
    let body = json!({"track_id": id, "undo": v["undo"]});
    let (_, v) = call(&s.router, "POST", "/api/lyrics/song/pick/undo", Some(body)).await;
    assert_eq!(v["lyrics"]["plain"], "typed", "{v}");

    // An entry that's gone, or a site there isn't, changes nothing.
    assert_eq!(pick(&s, id, "lrclib", "999").await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        pick(&s, id, "elsewhere", "1").await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn looking_up_with_no_site_answering_says_so() {
    let s = setup().await;
    let id = add(&s, song("Plain Song", "Small Artist", 120.0));
    *s.fake.down.lock().unwrap() = true;
    assert_eq!(look_up(&s, id, None).await.0, StatusCode::BAD_GATEWAY);
}

async fn first_line(s: &Setup, id: i64) -> (Value, Value) {
    let (st, v) = get(s, id, "").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let first = v["lyrics"]["synced"][0]["text"].clone();
    (first, v)
}

#[tokio::test]
async fn a_messy_title_finds_the_songs_timed_lyrics_whatever_their_length() {
    let s = setup().await;
    let id = add(
        &s,
        song("Messy Song (prod. x) *FREE DL*", "smallartist", 140.0),
    );
    let (first, _) = first_line(&s, id).await;
    assert_eq!(first, "found clean");
    // The library's title stays.
    let title: String =
        s.db.conn()
            .query_row("SELECT title FROM tracks WHERE id = ?1", [id], |r| r.get(0))
            .unwrap();
    assert_eq!(title, "Messy Song (prod. x) *FREE DL*");
    let repost = add(
        &s,
        song("Small Artist - Messy Song prod x", "Reposter", 120.0),
    );
    assert_eq!(first_line(&s, repost).await.0, "found clean");
    // Another version, and another artist's song, get nothing.
    for (t, a) in [
        ("Messy Song prod x sped up", "Small Artist"),
        ("Messy Song prod x", "Nobody Known"),
    ] {
        let other = add(&s, song(t, a, 140.0));
        assert_eq!(first_line(&s, other).await.1["state"], "none", "{t} {a}");
    }
}

#[tokio::test]
async fn a_song_is_found_as_it_was_released() {
    let s = setup().await;
    // Its release on YouTube Music has the words.
    let cut = add(&s, song("album cut prod x", "Small Artist", 200.0));
    let (first, v) = first_line(&s, cut).await;
    assert_eq!(first, "found by search");
    assert_eq!(v["lyrics"]["source"], "youtube_music");
    assert_eq!(v["want_search"], false);
    // Deezer knows its real name, LRCLIB has the words by it.
    let named = add(&s, song("real name", "Small Artist", 101.0));
    assert_eq!(first_line(&s, named).await.0, "as released");
    // Not when the length is another: the name is only close.
    let long = add(&s, song("real name prod x", "Small Artist", 130.0));
    assert_eq!(first_line(&s, long).await.1["state"], "none");
}

#[tokio::test]
async fn songs_with_nothing_kept_are_asked_for_by_their_other_names_once() {
    let s = setup().await;
    let id = add(&s, song("Messy Song prod x", "Small Artist", 140.0));
    let nothing = add(&s, song("No Such Song", "Small Artist", 140.0));
    for i in [id, nothing] {
        s.db.conn()
            .execute(
                "INSERT INTO lyrics (key, track_id, title, found, tried) VALUES ('t:' || ?1, ?1, 'x', 0, 'online,all_sites,ytm_search')",
                [i],
            )
            .unwrap();
    }
    s.module.look_up_library().await;
    assert_eq!(first_line(&s, id).await.0, "found clean");
    let asked = s.fake.calls().len();
    s.module.look_up_library().await;
    assert_eq!(get(&s, nothing, "").await.1["state"], "none");
    assert_eq!(s.fake.calls().len(), asked, "asked again too soon");
}

#[tokio::test]
async fn a_picked_version_never_gives_way_to_another_name() {
    let s = setup().await;
    let id = add(&s, song("Messy Song prod x", "Small Artist", 140.0));
    let (st, v) = pick(&s, id, "lrclib", "1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let (_, v) = get(&s, id, "&refresh=1").await;
    assert_eq!(v["lyrics"]["plain"], "words only");
    find(&s, json!([id])).await;
    s.module.find_waiting().await;
    assert_eq!(get(&s, id, "").await.1["lyrics"]["plain"], "words only");
}

#[tokio::test]
async fn finding_new_lyrics_and_looking_them_up_use_the_other_names() {
    let s = setup().await;
    let id = add(&s, song("Messy Song prod x", "Small Artist", 140.0));
    find(&s, json!([id])).await;
    s.module.find_waiting().await;
    assert_eq!(first_line(&s, id).await.0, "found clean");

    let (st, v) = look_up(&s, id, None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["results"][0]["id"], "20", "{v}");
    // The release's own words can be picked too.
    let cut = add(&s, song("album cut prod x", "Small Artist", 200.0));
    let (_, v) = look_up(&s, cut, None).await;
    assert_eq!(v["results"][0]["source"], "youtube_music", "{v}");
    let (st, v) = pick(&s, cut, "youtube_music", VID_FOUND).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(
        pick(&s, cut, "youtube_music", "../x").await.0,
        StatusCode::BAD_REQUEST
    );
    let named = add(&s, song("real name", "Small Artist", 101.0));
    let (_, v) = look_up(&s, named, None).await;
    assert_eq!(v["results"][0]["title"], "Real Name Of It", "{v}");
}
