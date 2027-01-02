//! The welcome is offered to a new install until it's been closed once.

mod common;

use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::http::Request;
use murmur::{build_router, welcome, App};
use murmur_core::{Config, CoreContext, Database};
use serde_json::{json, Value};
use tower::ServiceExt;

async fn call(r: &axum::Router, method: &str, uri: &str) -> Value {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "127.0.0.1:8643")
        .body(Body::empty())
        .unwrap();
    let res = r.clone().oneshot(req).await.unwrap();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn offered_once_and_only_to_a_new_install() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.migrate("core", murmur_core::settings::MIGRATIONS).ok();
    let router = common::as_app(build_router(App {
        ctx: CoreContext {
            parts: Default::default(),
            config: Arc::new(Config::parse(Path::new("t.toml"), "").unwrap()),
            db: db.clone(),
            tools: murmur_core::Tools::path_only(),
            listens: Default::default(),
            related: Default::default(),
            catalog: Default::default(),
            artist_order: Default::default(),
            shared_lists: Default::default(),
            sound: Default::default(),
        },
        modules: Arc::new(vec![]),
        bin: Arc::new(murmur_core::files::SystemBin),
        key: common::key(),
    }));
    let welcome_url = "/api/welcome";
    // An install that already had a database was never offered either.
    let none = json!({ "pending": false, "tour": false });
    assert_eq!(call(&router, "GET", welcome_url).await, none);
    welcome::offer(&db);
    assert_eq!(
        call(&router, "GET", welcome_url).await,
        json!({ "pending": true, "tour": true })
    );
    // Closing the welcome leaves the tour owed until it's finished or skipped.
    call(&router, "DELETE", welcome_url).await;
    assert_eq!(
        call(&router, "GET", welcome_url).await,
        json!({ "pending": false, "tour": true })
    );
    call(&router, "DELETE", "/api/welcome/tour").await;
    assert_eq!(call(&router, "GET", welcome_url).await, none);

    // What's new: nothing seen yet, then whatever was last closed.
    let news = "/api/whats-new";
    assert_eq!(
        call(&router, "GET", news).await,
        json!({ "seen": null, "fresh": false })
    );
    let put = |body: &str| {
        Request::builder()
            .method("PUT")
            .uri(news)
            .header("host", "127.0.0.1:8643")
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap()
    };
    let res = router.clone().oneshot(put(r#"{"version":"1.2.0"}"#)).await;
    assert!(res.unwrap().status().is_success());
    let res = router.clone().oneshot(put(r#"{"version":"<b>"}"#)).await;
    assert_eq!(res.unwrap().status(), 400);
    assert_eq!(
        call(&router, "GET", news).await,
        json!({ "seen": "1.2.0", "fresh": false })
    );
}
