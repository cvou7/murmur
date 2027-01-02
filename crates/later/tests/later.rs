//! The listen-later module through its routes.

use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur_core::{Config, CoreContext, Database, Module};
use serde_json::{json, Value};
use tower::ServiceExt;

fn app() -> axum::Router {
    let config = Arc::new(Config::parse(Path::new("t.toml"), "").unwrap());
    let db = Arc::new(Database::open_in_memory().unwrap());
    let ctx = CoreContext {
        parts: Default::default(),
        sound: Default::default(),
        config,
        db,
        tools: murmur_core::Tools::path_only(),
        listens: Default::default(),
        related: Default::default(),
        catalog: Default::default(),
        artist_order: Default::default(),
        shared_lists: Default::default(),
    };
    let later = murmur_later::Later::start(&ctx).unwrap();
    axum::Router::new().nest("/api/later", later.router())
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
    let v = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, v)
}

const YT_ARTIST: &str = "UCxxxxxxxxxxxxxxxxxxxxxx";

fn song(url: &str, title: &str) -> Value {
    json!({ "kind": "song", "url": url, "title": title, "artist": "Otuka", "duration": 201.0,
            "artist_page": { "site": "youtube", "id": YT_ARTIST } })
}

async fn save(r: &axum::Router, v: Value) -> (StatusCode, Value) {
    call(r, "POST", "/api/later", Some(v)).await
}

async fn list(r: &axum::Router) -> Value {
    let (s, v) = call(r, "GET", "/api/later", None).await;
    assert_eq!(s, StatusCode::OK);
    v
}

fn titles(v: &Value) -> Vec<String> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn saves_each_kind_with_checked_links() {
    let r = app();
    let (s, v) = save(&r, song("https://youtu.be/dQw4w9WgXcQ?si=track", "Song")).await;
    assert_eq!(s, StatusCode::CREATED);
    let item = &v["item"];
    assert_eq!(item["kind"], "song");
    assert_eq!(item["url"], "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
    assert_eq!(item["source_id"], "dQw4w9WgXcQ");
    assert_eq!(item["artist_page"]["id"], YT_ARTIST);

    let (s, v) = save(&r, json!({ "kind": "artist", "site": "soundcloud", "id": "Lucybedroque", "title": "Lucy Bedroque" })).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v["item"]["key"], "lucybedroque");
    assert_eq!(v["item"]["url"], "https://soundcloud.com/lucybedroque");
    assert_eq!(v["item"]["artist_page"]["id"], "lucybedroque");

    let (s, v) = save(&r, json!({ "kind": "release", "site": "youtube", "id": "MPREb_abcdefghij", "title": "An EP",
        "artist": "Otuka", "release_kind": "ep", "year": 2025, "artist_page": { "site": "youtube", "id": YT_ARTIST } })).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(
        v["item"]["url"],
        "https://music.youtube.com/browse/MPREb_abcdefghij"
    );
    assert_eq!(v["item"]["release_kind"], "ep");
    assert_eq!(v["item"]["year"], 2025);
    assert_eq!(v["item"]["release_page"]["id"], "MPREb_abcdefghij");

    // Links and IDs follow the usual rules.
    for bad in [
        json!({ "kind": "song", "url": "https://example.com/x", "title": "x" }),
        json!({ "kind": "song", "url": "https://soundcloud.com/a/sets/b", "title": "x" }),
        json!({ "kind": "artist", "site": "youtube", "id": "nope", "title": "x" }),
        json!({ "kind": "release", "site": "soundcloud", "id": "a/b", "title": "x" }),
        json!({ "kind": "song", "url": "https://youtu.be/dQw4w9WgXcQ", "title": "  " }),
        json!({ "kind": "song", "url": "https://youtu.be/dQw4w9WgXcQ", "title": "x", "command": "rm" }),
    ] {
        let (s, _) = save(&r, bad.clone()).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad}");
    }
    // A bad page link or cover on a song is dropped, not stored.
    let (_, v) = save(&r, json!({ "url": "https://soundcloud.com/a/b", "title": "x",
        "cover_url": "http://insecure/x.jpg", "artist_page": { "site": "soundcloud", "id": "discover" } })).await;
    assert_eq!(v["item"]["cover_url"], Value::Null);
    assert_eq!(v["item"]["artist_page"], Value::Null);
}

#[tokio::test]
async fn the_same_thing_saved_twice_is_one_entry() {
    let r = app();
    let (_, a) = save(
        &r,
        song("https://www.youtube.com/watch?v=dQw4w9WgXcQ", "Song"),
    )
    .await;
    // YouTube Music and YouTube links to one video are one song.
    let (s, c) = save(
        &r,
        song(
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&feature=x",
            "Song again",
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(c["added"], false);
    assert_eq!(c["item"]["id"], a["item"]["id"]);
    assert_eq!(c["item"]["title"], "Song again");
    let (s, _) = save(
        &r,
        json!({ "url": "https://soundcloud.com/otuka/song", "title": "Other" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(list(&r).await["items"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn the_pick_is_the_oldest_and_not_now_sends_it_back() {
    let r = app();
    let mut ids = vec![];
    for (i, id) in ["aaaaaaaaaaa", "bbbbbbbbbbb", "ccccccccccc"]
        .iter()
        .enumerate()
    {
        let (_, v) = save(
            &r,
            song(&format!("https://youtu.be/{id}"), &format!("Song {i}")),
        )
        .await;
        ids.push(v["item"]["id"].as_i64().unwrap());
    }
    let v = list(&r).await;
    assert_eq!(titles(&v), ["Song 2", "Song 1", "Song 0"], "newest first");
    assert_eq!(v["pick"]["id"], ids[0]);

    let (s, _) = call(&r, "POST", &format!("/api/later/{}/not-now", ids[0]), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(list(&r).await["pick"]["id"], ids[1]);
    call(&r, "POST", &format!("/api/later/{}/not-now", ids[1]), None).await;
    call(&r, "POST", &format!("/api/later/{}/not-now", ids[2]), None).await;
    // Round the line again.
    assert_eq!(list(&r).await["pick"]["id"], ids[0]);
    // The list order doesn't change.
    assert_eq!(titles(&list(&r).await), ["Song 2", "Song 1", "Song 0"]);
}

#[tokio::test]
async fn done_hides_it_and_saving_again_brings_it_back() {
    let r = app();
    let (_, a) = save(&r, song("https://youtu.be/aaaaaaaaaaa", "A")).await;
    let (_, b) = save(&r, song("https://youtu.be/bbbbbbbbbbb", "B")).await;
    let a = a["item"]["id"].as_i64().unwrap();
    let (s, _) = call(&r, "POST", &format!("/api/later/{a}/done"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let v = list(&r).await;
    assert_eq!(titles(&v), ["B"]);
    assert_eq!(v["pick"]["id"], b["item"]["id"]);
    // Done twice: it isn't waiting any more.
    let (s, _) = call(&r, "POST", &format!("/api/later/{a}/done"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, v) = save(&r, song("https://youtu.be/aaaaaaaaaaa", "A")).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v["added"], true);
    assert_eq!(v["item"]["id"], a);
    let v = list(&r).await;
    assert_eq!(titles(&v).len(), 2);
    // Back as new: at the end of the line.
    assert_eq!(v["pick"]["id"], b["item"]["id"]);
}

#[tokio::test]
async fn remove_forgets_it() {
    let r = app();
    let (_, a) = save(
        &r,
        json!({ "kind": "artist", "site": "youtube", "id": YT_ARTIST, "title": "X" }),
    )
    .await;
    let id = a["item"]["id"].as_i64().unwrap();
    let (s, _) = call(&r, "DELETE", &format!("/api/later/{id}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let v = list(&r).await;
    assert!(v["items"].as_array().unwrap().is_empty());
    assert_eq!(v["pick"], Value::Null);
    let (s, _) = call(&r, "DELETE", &format!("/api/later/{id}"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}
