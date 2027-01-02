//! What a browser extension, a website and the app can each reach.

mod common;

use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur::{build_router, App};
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{Config, CoreContext, Database, Module};
use serde_json::{json, Value};
use tower::ServiceExt;

const EXT: &str = "chrome-extension://abcdefghijklmnopabcdefghijklmnop";
const OTHER_EXT: &str = "chrome-extension://ponmlkjihgfedcbaponmlkjihgfedcba";
const SITE: &str = "https://www.youtube.com";
const APP: &str = "http://tauri.localhost";

fn app() -> (axum::Router, Arc<Database>) {
    let db = Arc::new(Database::open_in_memory().unwrap());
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
    let modules: Vec<Arc<dyn Module>> = vec![
        Arc::new(murmur_extension::Extension::start(&ctx).unwrap()),
        Arc::new(murmur_later::Later::start(&ctx).unwrap()),
        Arc::new(murmur_playlists::Playlists::start(&ctx).unwrap()),
    ];
    let router = build_router(App {
        ctx,
        modules: Arc::new(modules),
        bin: Arc::new(murmur_core::files::SystemBin),
        key: common::key(),
    });
    (router, db)
}

/// Sends a request the way that caller's browser would: Chrome puts no
/// `Origin` on an extension's GET. Only the app shows the app's key.
async fn send(
    r: &axum::Router,
    method: &str,
    path: &str,
    origin: &str,
    key: Option<&str>,
    body: Value,
) -> (StatusCode, Value) {
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header("host", "127.0.0.1:8643")
        .header("content-type", "application/json");
    if !origin.starts_with("chrome-extension:") || method != "GET" {
        b = b.header("origin", origin);
    }
    if let Some(k) = key {
        b = b.header("x-murmur-extension", k);
    }
    let mut r = r.clone();
    if origin == APP {
        r = common::as_app(r);
    }
    let res = r
        .oneshot(b.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

async fn code(r: &axum::Router) -> String {
    let (s, v) = send(r, "POST", "/api/extension/code", APP, None, json!({})).await;
    assert_eq!(s, StatusCode::OK);
    v["code"].as_str().unwrap().to_string()
}

async fn try_code(r: &axum::Router, origin: &str, code: &str) -> (StatusCode, Value) {
    let body = json!({ "code": code, "browser": "Chrome" });
    send(r, "POST", "/api/extension/connect", origin, None, body).await
}

async fn connect(r: &axum::Router) -> String {
    let (s, v) = try_code(r, EXT, &code(r).await).await;
    assert_eq!(s, StatusCode::OK);
    v["key"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn a_website_reaches_nothing_even_with_a_key() {
    let (r, _) = app();
    let key = connect(&r).await;
    let c = code(&r).await;
    for (m, p) in [
        ("GET", "/api/extension/hello"),
        ("GET", "/api/extension"),
        ("POST", "/api/extension/code"),
        ("POST", "/api/later"),
        ("GET", "/api/tracks"),
        ("OPTIONS", "/api/later"),
    ] {
        let (s, _) = send(&r, m, p, SITE, Some(&key), json!({})).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{m} {p}");
    }
    assert_eq!(try_code(&r, SITE, &c).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_extension_without_a_key_reaches_nothing() {
    let (r, _) = app();
    connect(&r).await;
    for (m, p) in [
        ("GET", "/api/tracks"),
        ("GET", "/api/extension"),
        ("GET", "/api/extension/hello"),
        ("GET", "/api/playlists"),
        ("GET", "/health"),
        ("POST", "/api/extension/code"),
        ("POST", "/api/later"),
    ] {
        let (s, _) = send(&r, m, p, OTHER_EXT, Some("nope"), json!({})).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{m} {p}");
        // A GET with no key at all could be anything on this computer.
        let (s, _) = send(&r, m, p, OTHER_EXT, None, json!({})).await;
        let refused = if m == "GET" {
            StatusCode::UNAUTHORIZED
        } else {
            StatusCode::FORBIDDEN
        };
        assert_eq!(s, refused, "{m} {p}");
    }
}

/// An extension that may rewrite requests can say it's the app, or take its
/// origin off. Without the app's key neither gets it anywhere, connected or not.
#[tokio::test]
async fn passing_for_the_app_takes_the_apps_key() {
    let (r, _) = app();
    let key = connect(&r).await;
    for (m, p) in [
        ("GET", "/api/tracks"),
        ("GET", "/api/extension/hello"),
        ("POST", "/api/extension/code"),
        ("DELETE", "/api/tracks/1"),
    ] {
        for origin in [None, Some(APP)] {
            for key in [None, Some(&key)] {
                let mut b = Request::builder()
                    .method(m)
                    .uri(p)
                    .header("host", "127.0.0.1:8643");
                if let Some(o) = origin {
                    b = b.header("origin", o);
                }
                if let Some(k) = key {
                    b = b.header("x-murmur-extension", k);
                }
                let res = r.clone().oneshot(b.body(Body::empty()).unwrap()).await;
                let s = res.unwrap().status();
                let own = m == "GET" && p == "/api/extension/hello";
                if own && origin.is_none() && key.is_some() {
                    assert_eq!(s, StatusCode::OK);
                } else if origin.is_none() && key.is_some() {
                    assert_eq!(s, StatusCode::FORBIDDEN, "{m} {p}");
                } else {
                    assert_eq!(s, StatusCode::UNAUTHORIZED, "{m} {p}");
                }
            }
        }
    }
}

#[tokio::test]
async fn a_connected_extension_adds_but_cant_read_the_library_or_change_things() {
    let (r, db) = app();
    let key = connect(&r).await;
    let k = Some(key.as_str());
    let (s, v) = send(&r, "GET", "/api/extension/hello", EXT, k, json!({})).await;
    assert_eq!(s, StatusCode::OK);
    assert!(v["modules"].as_array().unwrap().contains(&json!("later")));

    let song = json!({ "url": "https://youtu.be/abcdefghijk?si=x", "title": "Song" });
    let (s, _) = send(&r, "POST", "/api/later", EXT, k, song.clone()).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _) = send(&r, "POST", "/api/tracks", EXT, k, song).await;
    assert_eq!(s, StatusCode::CREATED);
    // The app sees that something was added.
    let (_, v) = send(&r, "GET", "/api/extension", APP, None, json!({})).await;
    assert_eq!(v["changes"], 2);
    assert_eq!(v["browsers"][0]["name"], "Chrome");
    assert!(!v.to_string().contains(&key));

    tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "soundcloud".into(),
            source_url: Some("https://soundcloud.com/a/b".into()),
            title: "B".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let urls = json!({ "urls": [
        "https://music.youtube.com/watch?v=abcdefghijk",
        "https://soundcloud.com/a/b?si=1",
        "https://soundcloud.com/a/c",
        "https://example.com/",
    ] });
    let (_, v) = send(&r, "POST", "/api/extension/songs", EXT, k, urls).await;
    assert_eq!(v["songs"], json!(["streaming", "streaming", null, null]));

    for (m, p) in [
        ("GET", "/api/tracks"),
        ("GET", "/api/tracks/1"),
        ("DELETE", "/api/tracks/1"),
        ("GET", "/api/later"),
        ("DELETE", "/api/later/1"),
        ("PUT", "/api/privacy"),
        ("GET", "/api/extension"),
        ("POST", "/api/extension/code"),
        ("DELETE", "/api/extension/browsers/1"),
    ] {
        let (s, _) = send(&r, m, p, EXT, k, json!({})).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{m} {p}");
    }
}

#[tokio::test]
async fn a_key_is_for_one_extension_and_stops_when_disconnected() {
    let (r, _) = app();
    let key = connect(&r).await;
    let later = json!({ "url": "https://soundcloud.com/a/b", "title": "B" });
    let post = |origin, body| send(&r, "POST", "/api/later", origin, Some(&key), body);
    assert_eq!(
        post(OTHER_EXT, later.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(post(EXT, later.clone()).await.0, StatusCode::CREATED);
    let (s, _) = send(
        &r,
        "DELETE",
        "/api/extension/browsers/1",
        APP,
        None,
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(post(EXT, later).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_code_works_once_and_ends_after_five_wrong_tries() {
    let (r, _) = app();
    assert_eq!(try_code(&r, EXT, "").await.0, StatusCode::FORBIDDEN);
    let c = code(&r).await;
    assert_eq!(try_code(&r, EXT, &c).await.0, StatusCode::OK);
    assert_eq!(try_code(&r, EXT, &c).await.0, StatusCode::FORBIDDEN);

    let c = code(&r).await;
    for _ in 0..5 {
        assert_eq!(try_code(&r, EXT, "wrong").await.0, StatusCode::FORBIDDEN);
    }
    assert_eq!(try_code(&r, EXT, &c).await.0, StatusCode::FORBIDDEN);
}
