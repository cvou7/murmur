//! The Last.fm module against a stand-in for Last.fm's server.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur_core::listens::{ListenBus, ListenEvent, ListenSong};
use murmur_core::tracks::{insert_or_get, NewTrack};
use murmur_core::{Database, Module};
use murmur_lastfm::api::sign;
use serde_json::{json, Value};
use tower::ServiceExt;

const KEY: &str = "0123456789abcdef0123456789abcdef";
const SECRET: &str = "fedcba9876543210fedcba9876543210";

type Calls = Arc<Mutex<Vec<HashMap<String, String>>>>;

#[derive(Clone)]
struct Fake {
    calls: Calls,
    /// Fails scrobbles with this Last.fm error code while set.
    fail_scrobble: Arc<Mutex<Option<i64>>>,
    approved: Arc<Mutex<bool>>,
}

async fn fake_handler(
    axum::extract::State(f): axum::extract::State<Fake>,
    req: Request<Body>,
) -> axum::Json<Value> {
    let (parts, body) = req.into_parts();
    let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
    let raw = if parts.method == "POST" {
        String::from_utf8(bytes.to_vec()).unwrap()
    } else {
        parts.uri.query().unwrap_or("").to_string()
    };
    let p: HashMap<String, String> = url::form_urlencoded::parse(raw.as_bytes())
        .into_owned()
        .collect();
    f.calls.lock().unwrap().push(p.clone());
    let method = p.get("method").cloned().unwrap_or_default();
    let ok = |v: Value| axum::Json(v);
    match method.as_str() {
        "auth.getToken" => ok(json!({"token": "tok123"})),
        "auth.getSession" => {
            if *f.approved.lock().unwrap() {
                ok(json!({"session": {"name": "listener", "key": "sess-key"}}))
            } else {
                ok(json!({"error": 14, "message": "Unauthorized Token"}))
            }
        }
        "track.updateNowPlaying" => ok(json!({"nowplaying": {}})),
        "track.scrobble" => {
            if let Some(code) = *f.fail_scrobble.lock().unwrap() {
                return ok(json!({"error": code, "message": "try later"}));
            }
            let n = p.keys().filter(|k| k.starts_with("artist[")).count();
            let items: Vec<Value> = (0..n)
                .map(|i| {
                    if p.get(&format!("artist[{i}]")).map(String::as_str) == Some("Ignored Artist")
                    {
                        json!({"ignoredMessage": {"code": "1", "#text": "Artist was ignored"}})
                    } else {
                        json!({"ignoredMessage": {"code": "0", "#text": ""}})
                    }
                })
                .collect();
            ok(json!({"scrobbles": {"scrobble": items, "@attr": {"accepted": n, "ignored": 0}}}))
        }
        "user.getRecentTracks" => {
            let page: u32 = p["page"].parse().unwrap();
            let t = |name: &str, artist: &str, uts: u64| json!({"name": name, "artist": {"#text": artist}, "album": {"#text": ""}, "mbid": "", "date": {"uts": uts.to_string()}});
            let tracks = if page == 1 {
                vec![
                    json!({"name": "Playing now", "artist": {"#text": "Otuka"}, "@attr": {"nowplaying": "true"}}),
                    t("Lights", "Otuka", 1_700_000_300),
                    t("Mystery Song", "Nobody", 1_700_000_200),
                ]
            } else {
                vec![
                    t("Twin", "Duo", 1_700_000_100),
                    t("Lights", "Otuka", 1_700_000_000),
                ]
            };
            ok(json!({"recenttracks": {"track": tracks, "@attr": {"totalPages": "2"}}}))
        }
        _ => ok(json!({"error": 3, "message": "Invalid Method"})),
    }
}

async fn serve_fake() -> (String, Fake) {
    let f = Fake {
        calls: Default::default(),
        fail_scrobble: Default::default(),
        approved: Arc::new(Mutex::new(true)),
    };
    let app = axum::Router::new()
        .route("/", axum::routing::any(fake_handler))
        .with_state(f.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (format!("http://{addr}/"), f)
}

struct Setup {
    router: axum::Router,
    bus: ListenBus,
    db: Arc<Database>,
    fake: Fake,
}

async fn setup() -> Setup {
    let (base, fake) = serve_fake().await;
    let db = Arc::new(Database::open_in_memory().unwrap());
    let bus = ListenBus::default();
    let m = murmur_lastfm::Lastfm::start_with(db.clone(), bus.clone(), &base).unwrap();
    let router = axum::Router::new().nest("/api/lastfm", m.router());
    Setup {
        router,
        bus,
        db,
        fake,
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
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => b.body(Body::empty()).unwrap(),
    };
    let res = r.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        },
    )
}

async fn connect(s: &Setup) {
    let (st, _) = call(
        &s.router,
        "PUT",
        "/api/lastfm/credentials",
        Some(json!({"api_key": KEY, "api_secret": SECRET})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, v) = call(&s.router, "POST", "/api/lastfm/connect/start", None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(
        v["url"],
        format!("https://www.last.fm/api/auth/?api_key={KEY}&token=tok123")
    );
    let (st, v) = call(&s.router, "POST", "/api/lastfm/connect/finish", None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["connected"], true);
    assert_eq!(v["user"], "listener");
}

fn song(title: &str, artist: &str, started: i64) -> ListenSong {
    ListenSong {
        source: "local".into(),
        title: Some(title.into()),
        artist: Some(artist.into()),
        duration: Some(200.4),
        started,
        ..Default::default()
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

async fn until<F: Fn() -> bool>(f: F) {
    for _ in 0..100 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out");
}

fn count(calls: &Calls, method: &str) -> usize {
    calls
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.get("method").map(String::as_str) == Some(method))
        .count()
}

#[tokio::test]
async fn nothing_is_sent_or_queued_until_connected() {
    let s = setup().await;
    s.bus
        .publish(ListenEvent::NowPlaying(song("A", "B", now())));
    s.bus.publish(ListenEvent::Played(song("A", "B", now())));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.fake.calls.lock().unwrap().is_empty());
    let (_, v) = call(&s.router, "GET", "/api/lastfm", None).await;
    assert_eq!(
        (
            v["configured"].clone(),
            v["connected"].clone(),
            v["queue"]["pending"].clone()
        ),
        (json!(false), json!(false), json!(0))
    );
}

#[tokio::test]
async fn credentials_are_checked_and_never_shown() {
    let s = setup().await;
    let (st, _) = call(
        &s.router,
        "PUT",
        "/api/lastfm/credentials",
        Some(json!({"api_key": "nope", "api_secret": SECRET})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    connect(&s).await;
    let (_, v) = call(&s.router, "GET", "/api/lastfm", None).await;
    let text = v.to_string();
    assert!(!text.contains(SECRET) && !text.contains("sess-key"));
    // Signed calls carry a signature computed with the secret.
    let calls = s.fake.calls.lock().unwrap();
    let session = calls
        .iter()
        .find(|c| c["method"] == "auth.getSession")
        .unwrap();
    let mut params: Vec<(String, String)> = session
        .iter()
        .filter(|(k, _)| *k != "api_sig")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    params.sort();
    assert_eq!(session["api_sig"], sign(&params, SECRET));
}

#[tokio::test]
async fn an_unapproved_token_asks_the_owner_to_approve_first() {
    let s = setup().await;
    *s.fake.approved.lock().unwrap() = false;
    call(
        &s.router,
        "PUT",
        "/api/lastfm/credentials",
        Some(json!({"api_key": KEY, "api_secret": SECRET})),
    )
    .await;
    call(&s.router, "POST", "/api/lastfm/connect/start", None).await;
    let (st, v) = call(&s.router, "POST", "/api/lastfm/connect/finish", None).await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert!(v["error"].as_str().unwrap().contains("approve"));
    *s.fake.approved.lock().unwrap() = true;
    let (st, _) = call(&s.router, "POST", "/api/lastfm/connect/finish", None).await;
    assert_eq!(st, StatusCode::OK);
}

#[tokio::test]
async fn plays_are_scrobbled_and_now_playing_is_sent() {
    let s = setup().await;
    connect(&s).await;
    s.bus
        .publish(ListenEvent::NowPlaying(song("Lights", "Otuka", 1000)));
    until(|| count(&s.fake.calls, "track.updateNowPlaying") == 1).await;
    s.bus
        .publish(ListenEvent::Played(song("Lights", "Otuka", now() - 60)));
    // A song with no artist can't be scrobbled.
    s.bus.publish(ListenEvent::Played(ListenSong {
        title: Some("X".into()),
        started: now(),
        ..Default::default()
    }));
    until(|| count(&s.fake.calls, "track.scrobble") == 1).await;
    {
        let calls = s.fake.calls.lock().unwrap();
        let sc = calls
            .iter()
            .find(|c| c["method"] == "track.scrobble")
            .unwrap();
        assert_eq!(sc["artist[0]"], "Otuka");
        assert_eq!(sc["track[0]"], "Lights");
        assert_eq!(sc["duration[0]"], "200");
        assert_eq!(sc["sk"], "sess-key");
        assert!(!sc.contains_key("artist[1]"));
    }
    until(|| {
        s.db.conn()
            .query_row("SELECT COUNT(*) FROM lastfm_queue", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
            == 0
    })
    .await;
}

#[tokio::test]
async fn the_switches_turn_scrobbling_and_now_playing_off() {
    let s = setup().await;
    connect(&s).await;
    call(
        &s.router,
        "PUT",
        "/api/lastfm/settings",
        Some(json!({"scrobble": false, "now_playing": false})),
    )
    .await;
    s.bus.publish(ListenEvent::NowPlaying(song("A", "B", 1)));
    s.bus.publish(ListenEvent::Played(song("A", "B", now())));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        count(&s.fake.calls, "track.updateNowPlaying") + count(&s.fake.calls, "track.scrobble"),
        0
    );
}

#[tokio::test]
async fn plays_wait_in_the_queue_while_last_fm_is_down_then_go_in_order() {
    let s = setup().await;
    connect(&s).await;
    *s.fake.fail_scrobble.lock().unwrap() = Some(11);
    let t = now();
    s.bus
        .publish(ListenEvent::Played(song("First", "A", t - 300)));
    s.bus
        .publish(ListenEvent::Played(song("Second", "A", t - 200)));
    until(|| count(&s.fake.calls, "track.scrobble") >= 1).await;
    let (_, v) = call(&s.router, "GET", "/api/lastfm", None).await;
    assert_eq!(v["queue"]["pending"], 2, "nothing is lost");
    assert!(v["error"].as_str().unwrap().contains("queue"));
    *s.fake.fail_scrobble.lock().unwrap() = None;
    let (_, v) = call(&s.router, "POST", "/api/lastfm/flush", None).await;
    assert_eq!(v["queue"]["pending"], 0);
    assert!(v["error"].is_null());
    let calls = s.fake.calls.lock().unwrap();
    let last = calls
        .iter()
        .rev()
        .find(|c| c["method"] == "track.scrobble")
        .unwrap();
    assert_eq!(
        (last["track[0]"].as_str(), last["track[1]"].as_str()),
        ("First", "Second"),
        "oldest first"
    );
}

#[tokio::test]
async fn ignored_and_too_old_plays_are_kept_with_the_reason() {
    let s = setup().await;
    connect(&s).await;
    s.bus
        .publish(ListenEvent::Played(song("Ok", "Fine", now() - 100)));
    s.bus.publish(ListenEvent::Played(song(
        "Bad",
        "Ignored Artist",
        now() - 90,
    )));
    s.bus.publish(ListenEvent::Played(song(
        "Ancient",
        "Fine",
        now() - 15 * 24 * 3600,
    )));
    until(|| count(&s.fake.calls, "track.scrobble") >= 1).await;
    until(|| {
        s.db.conn()
            .query_row(
                "SELECT COUNT(*) FROM lastfm_queue WHERE state = 'pending'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
            == 0
    })
    .await;
    let (_, v) = call(&s.router, "GET", "/api/lastfm", None).await;
    let notes: Vec<String> = v["not_sent"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| format!("{}|{}", n["title"], n["note"]))
        .collect();
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes
        .iter()
        .any(|n| n.contains("Bad") && n.contains("Artist was ignored")));
    assert!(notes
        .iter()
        .any(|n| n.contains("Ancient") && n.contains("14 days")));
}

#[tokio::test]
async fn a_dead_session_asks_to_connect_again() {
    let s = setup().await;
    connect(&s).await;
    *s.fake.fail_scrobble.lock().unwrap() = Some(9);
    s.bus
        .publish(ListenEvent::Played(song("A", "B", now() - 10)));
    until(|| count(&s.fake.calls, "track.scrobble") >= 1).await;
    for _ in 0..40 {
        let (_, v) = call(&s.router, "GET", "/api/lastfm", None).await;
        if v["connected"] == false {
            assert!(v["error"].as_str().unwrap().contains("Connect again"));
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("still connected");
}

fn lib_track(s: &Setup, id: &str, title: &str, artist: &str) -> i64 {
    insert_or_get(
        &s.db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some(id.into()),
            title: title.into(),
            artist: Some(artist.into()),
            ..Default::default()
        },
    )
    .unwrap()
    .0
    .id
}

#[tokio::test]
async fn history_is_fetched_matched_exactly_and_never_guessed() {
    let s = setup().await;
    connect(&s).await;
    let lights = lib_track(&s, "a1", "Lights (Official Video)", "Otuka");
    // Two library songs fit "Twin" by Duo: ambiguous, so neither is picked.
    lib_track(&s, "b1", "Twin", "Duo");
    lib_track(&s, "b2", "Twin", "Duo");
    let (st, _) = call(&s.router, "POST", "/api/lastfm/import/fetch", None).await;
    assert_eq!(st, StatusCode::OK);
    until(|| {
        s.db.conn()
            .query_row("SELECT COUNT(*) FROM lastfm_history", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
            == 4
    })
    .await;
    let (_, v) = call(&s.router, "GET", "/api/lastfm", None).await;
    assert_eq!(
        v["history"]["count"], 4,
        "the song playing now isn't history"
    );

    let (_, h) = call(
        &s.router,
        "GET",
        "/api/lastfm/import/history?limit=10",
        None,
    )
    .await;
    let items = h["items"].as_array().unwrap();
    assert_eq!(items[0]["uts"], 1_700_000_000, "oldest first");
    assert_eq!(items[0]["played_at"], "2023-11-14T22:13:20Z");
    assert_eq!(
        (items[0]["match"].as_str(), items[0]["track_id"].as_i64()),
        (Some("matched"), Some(lights))
    );
    let by_title = |t: &str| items.iter().find(|i| i["title"] == t).unwrap();
    assert_eq!(by_title("Twin")["match"], "ambiguous");
    assert!(by_title("Twin")["track_id"].is_null());
    assert_eq!(by_title("Mystery Song")["match"], "unmatched");

    let (_, sum) = call(&s.router, "GET", "/api/lastfm/import/summary", None).await;
    assert_eq!(
        (
            sum["matched"].clone(),
            sum["ambiguous"].clone(),
            sum["unmatched"].clone()
        ),
        (json!(2), json!(1), json!(1))
    );
    assert_eq!(sum["unmatched_top"][0]["title"], "Mystery Song");

    // Fetching again only asks for what's newer than what it has.
    let before = count(&s.fake.calls, "user.getRecentTracks");
    for _ in 0..40 {
        let (_, v) = call(&s.router, "GET", "/api/lastfm", None).await;
        if v["fetch"]["state"] == "done" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    call(&s.router, "POST", "/api/lastfm/import/fetch", None).await;
    until(|| count(&s.fake.calls, "user.getRecentTracks") > before).await;
    let calls = s.fake.calls.lock().unwrap();
    let again = calls
        .iter()
        .rev()
        .find(|c| c["method"] == "user.getRecentTracks")
        .unwrap();
    assert_eq!(again["from"], "1700000301");
}

#[tokio::test]
async fn an_import_is_recorded_and_can_be_undone_once() {
    let s = setup().await;
    let (st, _) = call(&s.router, "POST", "/api/lastfm/import/undo", None).await;
    assert_eq!(st, StatusCode::CONFLICT);
    let (_, v) = call(
        &s.router,
        "POST",
        "/api/lastfm/import/record",
        Some(json!({"added": 10, "unmatched": 2, "in_own_log": 1})),
    )
    .await;
    assert_eq!(v["last_import"]["added"], 10);
    let (st, v) = call(&s.router, "POST", "/api/lastfm/import/undo", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(v["last_import"]["undone_at"].is_string());
    let (st, _) = call(&s.router, "POST", "/api/lastfm/import/undo", None).await;
    assert_eq!(st, StatusCode::CONFLICT);
}

#[tokio::test]
async fn disconnecting_forgets_the_sign_in_and_drops_the_waiting_queue() {
    let s = setup().await;
    connect(&s).await;
    *s.fake.fail_scrobble.lock().unwrap() = Some(11);
    s.bus
        .publish(ListenEvent::Played(song("A", "B", now() - 10)));
    until(|| count(&s.fake.calls, "track.scrobble") >= 1).await;
    let (_, v) = call(&s.router, "POST", "/api/lastfm/disconnect", None).await;
    assert_eq!(
        (
            v["connected"].clone(),
            v["configured"].clone(),
            v["queue"]["pending"].clone()
        ),
        (json!(false), json!(true), json!(0))
    );
}

#[tokio::test]
async fn excluded_songs_are_never_sent_but_others_still_are() {
    let s = setup().await;
    connect(&s).await;
    let secret = lib_track(&s, "p1", "Secret", "Me");
    murmur_core::privacy::set(
        &mut s.db.conn(),
        murmur_core::privacy::Kind::Song,
        &[secret.to_string()],
        true,
    )
    .unwrap();
    let mut private = song("Secret", "Me", now() - 50);
    private.track_id = Some(secret);
    s.bus.publish(ListenEvent::NowPlaying(private.clone()));
    s.bus.publish(ListenEvent::Played(private));
    s.bus
        .publish(ListenEvent::Played(song("Public", "You", now() - 40)));
    until(|| count(&s.fake.calls, "track.scrobble") == 1).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(count(&s.fake.calls, "track.updateNowPlaying"), 0);
    let calls = s.fake.calls.lock().unwrap();
    let sent: Vec<&String> = calls.iter().filter_map(|c| c.get("track[0]")).collect();
    assert_eq!(sent, ["Public"]);
}

#[tokio::test]
async fn pausing_scrobbling_also_pauses_now_playing() {
    let s = setup().await;
    connect(&s).await;
    call(
        &s.router,
        "PUT",
        "/api/lastfm/settings",
        Some(json!({"scrobble": false})),
    )
    .await;
    s.bus.publish(ListenEvent::NowPlaying(song("A", "B", 1)));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(count(&s.fake.calls, "track.updateNowPlaying"), 0);
    call(
        &s.router,
        "PUT",
        "/api/lastfm/settings",
        Some(json!({"scrobble": true})),
    )
    .await;
    s.bus.publish(ListenEvent::NowPlaying(song("A", "B", 1)));
    until(|| count(&s.fake.calls, "track.updateNowPlaying") == 1).await;
}
