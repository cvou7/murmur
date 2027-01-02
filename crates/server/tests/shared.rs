//! Sharing a playlist through the server, up to where friends connect
//! (crates/shared/tests has that part).

mod common;

use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use iroh::endpoint::presets;
use iroh::endpoint::Builder;
use murmur::{build_router, App};
use murmur_core::{Config, CoreContext, Database, Module};
use serde_json::{json, Value};
use tower::ServiceExt;

struct Pc {
    router: axum::Router,
}

/// Connects to nothing outside this PC.
fn pc() -> Pc {
    let ctx = CoreContext {
        parts: Default::default(),
        sound: Default::default(),
        config: Arc::new(Config::parse(Path::new("t.toml"), "").unwrap()),
        db: Arc::new(Database::open_in_memory().unwrap()),
        tools: murmur_core::Tools::path_only(),
        listens: Default::default(),
        related: Default::default(),
        catalog: Default::default(),
        artist_order: Default::default(),
        shared_lists: Default::default(),
    };
    let playlists = murmur_playlists::Playlists::start(&ctx).unwrap();
    let nowhere = Arc::new(|| Builder::new(presets::Minimal));
    let shared = murmur_shared::Shared::start_with(&ctx, nowhere).unwrap();
    let modules: Vec<Arc<dyn Module>> = vec![Arc::new(playlists), Arc::new(shared)];
    let router = common::as_app(build_router(App {
        ctx,
        modules: Arc::new(modules),
        bin: Arc::new(murmur_core::files::SystemBin),
        key: common::key(),
    }));
    Pc { router }
}

impl Pc {
    async fn call(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let b = Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "127.0.0.1:8643")
            .header("content-type", "application/json");
        let body = match body {
            Value::Null => Body::empty(),
            v => Body::from(v.to_string()),
        };
        let res = self
            .router
            .clone()
            .oneshot(b.body(body).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn playlist(&self, name: &str) -> i64 {
        let (_, p) = self
            .call("POST", "/api/playlists", json!({ "name": name }))
            .await;
        p["id"].as_i64().unwrap()
    }
}

#[tokio::test]
async fn a_playlist_is_shared_and_ended() {
    let ana = pc();
    let p = ana.playlist("Mix").await;
    let share = json!({ "playlist_id": p });

    // Until something is shared, nobody was asked for a name and nothing connects.
    let (_, v) = ana.call("GET", "/api/shared", Value::Null).await;
    assert_eq!(v, json!({ "name": null, "relay": null, "lists": [] }));
    let (s, v) = ana.call("POST", "/api/shared", share.clone()).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(v["error"], "Type the name your friends will see.");

    let (s, _) = ana
        .call("PUT", "/api/shared/name", json!({ "name": " Ana " }))
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, v) = ana.call("POST", "/api/shared", share).await;
    assert_eq!(s, StatusCode::CREATED);
    let at = format!("/api/shared/{}", v["id"].as_str().unwrap());

    let (_, v) = ana.call("GET", "/api/shared", Value::Null).await;
    let l = &v["lists"][0];
    assert_eq!(
        (
            &l["playlist_id"],
            &l["status"],
            &l["title"],
            &l["mine"],
            &l["codes"]
        ),
        (
            &json!(p),
            &json!("on"),
            &json!("Mix"),
            &json!(true),
            &json!(0)
        )
    );
    assert_eq!(l["people"][0]["name"], "Ana");
    assert_eq!(l["people"][0]["me"], true);

    let (s, code) = ana
        .call("POST", &format!("{at}/codes"), json!({ "role": "listen" }))
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let code = code["code"].as_str().unwrap().to_string();
    // The code is never shown again, nor kept.
    let (_, v) = ana.call("GET", "/api/shared", Value::Null).await;
    assert_eq!(v["lists"][0]["codes"], 1);
    let secret = &code["murmur-".len()..];
    assert!(!v.to_string().contains(secret));
    let (s, _) = ana
        .call("DELETE", &format!("{at}/codes"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    let (s, v) = ana
        .call("POST", "/api/shared/join", json!({ "code": code }))
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");

    let ben = pc();
    ben.call("PUT", "/api/shared/name", json!({ "name": "Ben" }))
        .await;
    // A request that's wrong some other way doesn't get the code back in the error.
    let (s, v) = ben
        .call("POST", "/api/shared/join", json!({ "code": [code] }))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(!v.to_string().contains(secret));
    let (s, _) = ben
        .call("POST", "/api/shared/join", json!({ "code": code }))
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let (_, v) = ben.call("GET", "/api/shared", Value::Null).await;
    let l = &v["lists"][0];
    assert_eq!(
        (&l["status"], &l["playlist_id"]),
        (&json!("waiting"), &Value::Null)
    );
    let (s, _) = ben
        .call(
            "DELETE",
            &format!("/api/shared/{}", l["id"].as_str().unwrap()),
            Value::Null,
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    // Stopping keeps the playlist.
    let (s, _) = ana.call("POST", &format!("{at}/leave"), Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, v) = ana.call("GET", "/api/shared", Value::Null).await;
    assert_eq!(v["lists"][0]["status"], "closed");
    let (s, _) = ana
        .call("GET", &format!("/api/playlists/{p}"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn addresses_that_name_nothing_answer_so() {
    let ana = pc();
    ana.call("PUT", "/api/shared/name", json!({ "name": "Ana" }))
        .await;
    let nobody = "0".repeat(64);
    for (method, uri, body) in [
        ("POST", "/api/shared/x/leave".to_string(), Value::Null),
        ("POST", format!("/api/shared/{nobody}/leave"), Value::Null),
        (
            "POST",
            format!("/api/shared/{nobody}/codes"),
            json!({ "role": "edit" }),
        ),
        (
            "PUT",
            format!("/api/shared/{nobody}/people/../../x"),
            json!({ "role": "edit" }),
        ),
        ("POST", "/api/shared".into(), json!({ "playlist_id": 99 })),
    ] {
        let (s, v) = ana.call(method, &uri, body).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{method} {uri} {v}");
    }
}
