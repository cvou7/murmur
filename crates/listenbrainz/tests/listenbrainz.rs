//! The ListenBrainz module against a stand-in for its server.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur_core::listens::{ListenBus, ListenEvent, ListenSong};
use murmur_core::tracks::{insert_or_get, NewTrack};
use murmur_core::{Database, Module};
use serde_json::{json, Value};
use tower::ServiceExt;

const TOKEN: &str = "11111111-2222-3333-4444-555555555555";

const MB: &str = "aaaaaaaa-1111-1111-1111-111111111111";
const MB_OLD: &str = "aaaaaaaa-2222-2222-2222-222222222222";
const MB_NONE: &str = "aaaaaaaa-3333-3333-3333-333333333333";

/// (path, authorization header, JSON body or query)
type Call = (String, Option<String>, Value);

#[derive(Clone, Default)]
struct Fake {
    /// (path, authorization header, JSON body or query)
    calls: Arc<Mutex<Vec<Call>>>,
    /// Status that submit-listens answers with while set.
    fail_submit: Arc<Mutex<Option<u16>>>,
    /// Submits containing this artist fail with 400.
    poison: Arc<Mutex<Option<String>>>,
}

async fn fake_handler(
    axum::extract::State(f): axum::extract::State<Fake>,
    req: Request<Body>,
) -> (StatusCode, axum::Json<Value>) {
    let (parts, body) = req.into_parts();
    let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
    let path = parts.uri.path().to_string();
    let auth = parts
        .headers
        .get("authorization")
        .map(|v| v.to_str().unwrap().to_string());
    let data: Value = if parts.method == "POST" {
        serde_json::from_slice(&bytes).unwrap()
    } else {
        let q: std::collections::HashMap<String, String> =
            url::form_urlencoded::parse(parts.uri.query().unwrap_or("").as_bytes())
                .into_owned()
                .collect();
        json!(q)
    };
    f.calls
        .lock()
        .unwrap()
        .push((path.clone(), auth.clone(), data.clone()));
    let ok = |v: Value| (StatusCode::OK, axum::Json(v));
    if path == "/1/validate-token" {
        return if auth.as_deref() == Some(&format!("Token {TOKEN}")) {
            ok(json!({"valid": true, "user_name": "listener", "code": 200}))
        } else {
            (
                StatusCode::UNAUTHORIZED,
                axum::Json(json!({"code": 401, "error": "Invalid authorization token."})),
            )
        };
    }
    if path == "/1/submit-listens" {
        if let Some(code) = *f.fail_submit.lock().unwrap() {
            return (
                StatusCode::from_u16(code).unwrap(),
                axum::Json(json!({"error": "nope"})),
            );
        }
        let poison = f.poison.lock().unwrap().clone();
        let bad = poison.is_some_and(|p| {
            data["payload"]
                .as_array()
                .unwrap()
                .iter()
                .any(|l| l["track_metadata"]["artist_name"] == p.as_str())
        });
        if bad {
            return (
                StatusCode::BAD_REQUEST,
                axum::Json(json!({"error": "Invalid listen"})),
            );
        }
        return ok(json!({"status": "ok"}));
    }
    if path == "/1/stats/user/listener/artists" {
        assert_eq!(data["range"], "all_time");
        return ok(
            json!({"payload": {"last_updated": 1_700_000_000, "artists": [
                {"artist_mbid": MB, "artist_name": "Otuka", "listen_count": 40},
                {"artist_mbid": MB_OLD, "artist_name": "OTK", "listen_count": 2},
                {"artist_mbid": null, "artist_name": "Unmatched", "listen_count": 9}
            ]}}),
        );
    }
    if path == "/1/popularity/artist" {
        let id = data["artist_mbids"][0].clone();
        let n = if id == MB { json!(1234) } else { Value::Null };
        return ok(json!([{"artist_mbid": id, "total_listen_count": n, "total_user_count": n}]));
    }
    if path == "/1/user/listener/listens" {
        let listen = |t: i64, name: &str, artist: &str| json!({"listened_at": t, "track_metadata": {"artist_name": artist, "track_name": name, "release_name": ""}});
        let max: i64 = data["max_ts"].as_str().unwrap().parse().unwrap();
        // Two pages, newest first; the count says whether more may follow.
        let all = [
            listen(1_700_000_300, "Lights", "Otuka"),
            listen(1_700_000_200, "Mystery Song", "Nobody"),
            listen(1_700_000_100, "Twin", "Duo"),
            listen(1_700_000_000, "Lights", "Otuka"),
        ];
        let min: i64 = data
            .get("min_ts")
            .and_then(|v| v.as_str())
            .map(|v| v.parse().unwrap())
            .unwrap_or(0);
        let page: Vec<Value> = all
            .iter()
            .filter(|l| {
                l["listened_at"].as_i64().unwrap() < max && l["listened_at"].as_i64().unwrap() > min
            })
            .cloned()
            .collect();
        return ok(json!({"payload": {"count": page.len(), "listens": page}}));
    }
    (StatusCode::NOT_FOUND, axum::Json(json!({"error": "no"})))
}

struct Setup {
    router: axum::Router,
    bus: ListenBus,
    db: Arc<Database>,
    fake: Fake,
}

async fn setup() -> Setup {
    let fake = Fake::default();
    let app = axum::Router::new()
        .fallback(axum::routing::any(fake_handler))
        .with_state(fake.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let db = Arc::new(Database::open_in_memory().unwrap());
    let bus = ListenBus::default();
    let m = murmur_listenbrainz::Listenbrainz::start_with(db.clone(), bus.clone(), &base).unwrap();
    Setup {
        router: axum::Router::new().nest("/api/listenbrainz", m.router()),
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
    let (st, v) = call(
        &s.router,
        "PUT",
        "/api/listenbrainz/token",
        Some(json!({"token": TOKEN})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(
        (v["connected"].clone(), v["user"].clone()),
        (json!(true), json!("listener"))
    );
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

fn submits(f: &Fake, kind: &str) -> Vec<Value> {
    f.calls
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.0 == "/1/submit-listens" && c.2["listen_type"] == kind)
        .map(|c| c.2.clone())
        .collect()
}

fn pending(s: &Setup) -> i64 {
    s.db.conn()
        .query_row(
            "SELECT COUNT(*) FROM listenbrainz_queue WHERE state = 'pending'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

#[tokio::test]
async fn nothing_is_sent_until_a_valid_token_is_saved() {
    let s = setup().await;
    s.bus.publish(ListenEvent::Played(song("A", "B", now())));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.fake.calls.lock().unwrap().is_empty());
    let (st, _) = call(
        &s.router,
        "PUT",
        "/api/listenbrainz/token",
        Some(json!({"token": "not a token!"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, v) = call(
        &s.router,
        "PUT",
        "/api/listenbrainz/token",
        Some(json!({"token": "99999999-2222-3333-4444-555555555555"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    let (_, v) = call(&s.router, "GET", "/api/listenbrainz", None).await;
    assert_eq!(v["connected"], false);
}

#[tokio::test]
async fn the_token_is_sent_in_a_header_and_never_shown() {
    let s = setup().await;
    connect(&s).await;
    let (_, v) = call(&s.router, "GET", "/api/listenbrainz", None).await;
    assert!(!v.to_string().contains(TOKEN));
    let calls = s.fake.calls.lock().unwrap();
    assert_eq!(calls[0].1.as_deref(), Some(&*format!("Token {TOKEN}")));
}

#[tokio::test]
async fn plays_and_now_playing_are_sent_with_names_and_length() {
    let s = setup().await;
    connect(&s).await;
    s.bus
        .publish(ListenEvent::NowPlaying(song("Lights", "Otuka", 1000)));
    until(|| submits(&s.fake, "playing_now").len() == 1).await;
    assert!(submits(&s.fake, "playing_now")[0]["payload"][0]
        .get("listened_at")
        .is_none());
    let t = now() - 60;
    s.bus
        .publish(ListenEvent::Played(song("Lights", "Otuka", t)));
    s.bus.publish(ListenEvent::Played(ListenSong {
        title: Some("X".into()),
        started: now(),
        ..Default::default()
    }));
    until(|| submits(&s.fake, "single").len() == 1).await;
    let l = &submits(&s.fake, "single")[0]["payload"][0];
    assert_eq!(l["listened_at"], t);
    assert_eq!(l["track_metadata"]["artist_name"], "Otuka");
    assert_eq!(
        l["track_metadata"]["additional_info"]["duration_ms"],
        200_000
    );
    until(|| pending(&s) == 0).await;
}

#[tokio::test]
async fn the_switches_turn_it_off() {
    let s = setup().await;
    connect(&s).await;
    call(
        &s.router,
        "PUT",
        "/api/listenbrainz/settings",
        Some(json!({"scrobble": false, "now_playing": false})),
    )
    .await;
    s.bus.publish(ListenEvent::NowPlaying(song("A", "B", 1)));
    s.bus.publish(ListenEvent::Played(song("A", "B", now())));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(submits(&s.fake, "playing_now").is_empty() && submits(&s.fake, "single").is_empty());
}

#[tokio::test]
async fn plays_wait_while_it_is_down_then_go_in_one_batch_oldest_first() {
    let s = setup().await;
    connect(&s).await;
    *s.fake.fail_submit.lock().unwrap() = Some(503);
    let t = now();
    s.bus
        .publish(ListenEvent::Played(song("First", "A", t - 300)));
    s.bus
        .publish(ListenEvent::Played(song("Second", "A", t - 200)));
    until(|| {
        s.fake
            .calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.0 == "/1/submit-listens")
    })
    .await;
    let (_, v) = call(&s.router, "GET", "/api/listenbrainz", None).await;
    assert_eq!(v["queue"]["pending"], 2);
    assert!(v["error"].as_str().unwrap().contains("queue"));
    *s.fake.fail_submit.lock().unwrap() = None;
    let (_, v) = call(&s.router, "POST", "/api/listenbrainz/flush", None).await;
    assert_eq!(v["queue"]["pending"], 0);
    assert!(v["error"].is_null());
    let batch = submits(&s.fake, "import");
    let names: Vec<&str> = batch.last().unwrap()["payload"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["track_metadata"]["track_name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["First", "Second"]);
}

#[tokio::test]
async fn one_bad_listen_doesnt_sink_the_good_ones() {
    let s = setup().await;
    connect(&s).await;
    *s.fake.fail_submit.lock().unwrap() = Some(503);
    let t = now();
    s.bus
        .publish(ListenEvent::Played(song("Good", "Fine", t - 100)));
    s.bus
        .publish(ListenEvent::Played(song("Bad", "Poison", t - 90)));
    until(|| {
        pending(&s) == 2
            && s.fake
                .calls
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.0 == "/1/submit-listens")
    })
    .await;
    *s.fake.poison.lock().unwrap() = Some("Poison".into());
    *s.fake.fail_submit.lock().unwrap() = None;
    call(&s.router, "POST", "/api/listenbrainz/flush", None).await;
    let (_, v) = call(&s.router, "GET", "/api/listenbrainz", None).await;
    assert_eq!(v["queue"]["pending"], 0);
    assert_eq!(v["not_sent"].as_array().unwrap().len(), 1);
    assert_eq!(v["not_sent"][0]["title"], "Bad");
    assert_eq!(
        submits(&s.fake, "single")
            .iter()
            .filter(|b| b["payload"][0]["track_metadata"]["track_name"] == "Good")
            .count(),
        1
    );
}

#[tokio::test]
async fn a_rejected_token_asks_for_it_again() {
    let s = setup().await;
    connect(&s).await;
    *s.fake.fail_submit.lock().unwrap() = Some(401);
    s.bus
        .publish(ListenEvent::Played(song("A", "B", now() - 10)));
    for _ in 0..40 {
        let (_, v) = call(&s.router, "GET", "/api/listenbrainz", None).await;
        if v["connected"] == false {
            assert!(v["error"].as_str().unwrap().contains("Paste it again"));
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
async fn history_is_fetched_matched_exactly_and_fetched_again_only_for_new_plays() {
    let s = setup().await;
    connect(&s).await;
    let lights = lib_track(&s, "a1", "Lights (Official Video)", "Otuka");
    lib_track(&s, "b1", "Twin", "Duo");
    lib_track(&s, "b2", "Twin", "Duo");
    let (st, _) = call(&s.router, "POST", "/api/listenbrainz/import/fetch", None).await;
    assert_eq!(st, StatusCode::OK);
    until(|| {
        s.db.conn()
            .query_row("SELECT COUNT(*) FROM listenbrainz_history", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
            == 4
    })
    .await;
    let (_, h) = call(
        &s.router,
        "GET",
        "/api/listenbrainz/import/history?limit=10",
        None,
    )
    .await;
    let items = h["items"].as_array().unwrap();
    assert_eq!(items[0]["uts"], 1_700_000_000);
    assert_eq!(
        (items[0]["match"].as_str(), items[0]["track_id"].as_i64()),
        (Some("matched"), Some(lights))
    );
    let by = |t: &str| items.iter().find(|i| i["title"] == t).unwrap();
    assert_eq!(by("Twin")["match"], "ambiguous");
    assert_eq!(by("Mystery Song")["match"], "unmatched");
    let (_, sum) = call(&s.router, "GET", "/api/listenbrainz/import/summary", None).await;
    assert_eq!(
        (
            sum["matched"].clone(),
            sum["ambiguous"].clone(),
            sum["unmatched"].clone()
        ),
        (json!(2), json!(1), json!(1))
    );
    // Again: only what's newer than the newest saved.
    for _ in 0..40 {
        let (_, v) = call(&s.router, "GET", "/api/listenbrainz", None).await;
        if v["fetch"]["state"] == "done" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    call(&s.router, "POST", "/api/listenbrainz/import/fetch", None).await;
    until(|| {
        s.fake
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.0 == "/1/user/listener/listens")
            .count()
            >= 2
    })
    .await;
    let min = s
        .fake
        .calls
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|c| c.0 == "/1/user/listener/listens")
        .unwrap()
        .2["min_ts"]
        .clone();
    assert_eq!(min, "1700000300");
}

#[tokio::test]
async fn an_import_is_recorded_and_undone_once_and_disconnect_clears_the_queue() {
    let s = setup().await;
    let (st, _) = call(&s.router, "POST", "/api/listenbrainz/import/undo", None).await;
    assert_eq!(st, StatusCode::CONFLICT);
    call(
        &s.router,
        "POST",
        "/api/listenbrainz/import/record",
        Some(json!({"added": 3, "unmatched": 1, "in_own_log": 0})),
    )
    .await;
    let (st, v) = call(&s.router, "POST", "/api/listenbrainz/import/undo", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(v["last_import"]["undone_at"].is_string());
    connect(&s).await;
    *s.fake.fail_submit.lock().unwrap() = Some(503);
    s.bus
        .publish(ListenEvent::Played(song("A", "B", now() - 10)));
    until(|| {
        pending(&s) == 1
            && s.fake
                .calls
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.0 == "/1/submit-listens")
    })
    .await;
    let (_, v) = call(&s.router, "POST", "/api/listenbrainz/disconnect", None).await;
    assert_eq!(
        (v["connected"].clone(), v["queue"]["pending"].clone()),
        (json!(false), json!(0))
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
    until(|| submits(&s.fake, "single").len() == 1).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(submits(&s.fake, "playing_now").is_empty());
    assert_eq!(
        submits(&s.fake, "single")[0]["payload"][0]["track_metadata"]["track_name"],
        "Public"
    );
}

#[tokio::test]
async fn pausing_scrobbling_also_pauses_now_playing() {
    let s = setup().await;
    connect(&s).await;
    call(
        &s.router,
        "PUT",
        "/api/listenbrainz/settings",
        Some(json!({"scrobble": false})),
    )
    .await;
    s.bus.publish(ListenEvent::NowPlaying(song("A", "B", 1)));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(submits(&s.fake, "playing_now").is_empty());
    call(
        &s.router,
        "PUT",
        "/api/listenbrainz/settings",
        Some(json!({"scrobble": true})),
    )
    .await;
    s.bus.publish(ListenEvent::NowPlaying(song("A", "B", 1)));
    until(|| submits(&s.fake, "playing_now").len() == 1).await;
}

#[tokio::test]
async fn an_artists_plays_and_listeners() {
    let s = setup().await;
    let uri = format!("/api/listenbrainz/artist?mbid={MB}&old={MB_OLD}");
    // Nothing is asked before an account is connected.
    let (st, v) = call(&s.router, "GET", &uri, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        v,
        json!({"connected": false, "plays": null, "plays_as_of": null, "listeners": null})
    );
    assert!(s.fake.calls.lock().unwrap().is_empty());

    connect(&s).await;
    let numbers = |s: &Setup| {
        s.fake
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.0.contains("/stats/") || c.0.contains("/popularity/"))
            .count()
    };
    let (_, v) = call(&s.router, "GET", &uri, None).await;
    assert_eq!(
        v,
        json!({"connected": true, "plays": 42, "plays_as_of": 1_700_000_000, "listeners": 1234})
    );
    assert_eq!(numbers(&s), 2);
    call(&s.router, "GET", &uri, None).await;
    assert_eq!(numbers(&s), 2, "remembered");
    call(&s.router, "GET", &format!("{uri}&refresh=1"), None).await;
    assert_eq!(numbers(&s), 4);

    // An artist ListenBrainz has nothing for: nothing, not 0.
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/listenbrainz/artist?mbid={MB_NONE}"),
        None,
    )
    .await;
    assert_eq!(
        v,
        json!({"connected": true, "plays": null, "plays_as_of": null, "listeners": null})
    );
    let (st, _) = call(
        &s.router,
        "GET",
        "/api/listenbrainz/artist?mbid=Otuka",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}
