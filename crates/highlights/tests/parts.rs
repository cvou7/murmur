//! The module through its routes and the slot playback asks.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur_core::parts::PartsSlot;
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{Database, Module};
use murmur_highlights::Parts;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn call(p: &Parts, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(body.map_or(Body::empty(), |b| Body::from(b.to_string())))
        .unwrap();
    let res = p.router().oneshot(req).await.unwrap();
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
async fn marks_are_saved_answered_and_switched() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let url = "https://www.youtube.com/watch?v=abcdefghijk";
    let (t, _) = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some("abcdefghijk".into()),
            source_url: Some(url.into()),
            title: "A".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let slot = PartsSlot::default();
    let changes = slot.subscribe();
    let p = Parts::start_with(db.clone(), slot.clone()).unwrap();
    assert_eq!(slot.plan(Some(t.id), None, false), None);

    let (st, v) = call(
        &p,
        "PUT",
        "/song",
        Some(json!({"track_id": t.id, "parts": [[60, 80], [10, 30], [20, 40]]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["parts"], json!([[10.0, 40.0], [60.0, 80.0]]));
    assert!(changes.has_changed().unwrap());
    // A stream is found by its link.
    let plan = slot.plan(None, Some(url), false).unwrap();
    assert_eq!(plan.parts, [(10.0, 40.0), (60.0, 80.0)]);
    assert!(!plan.keep_playing);

    call(&p, "PUT", "/settings", Some(json!({"keep_playing": true}))).await;
    assert!(slot.plan(Some(t.id), None, false).unwrap().keep_playing);
    call(&p, "PUT", "/settings", Some(json!({"skip": false}))).await;
    assert_eq!(slot.plan(Some(t.id), None, false), None);
    // "Only highlights" asks for them whatever the switches say.
    assert!(!slot.plan(Some(t.id), None, true).unwrap().keep_playing);
    // Switched off, the marks are still there to see.
    let (_, v) = call(&p, "GET", &format!("/song?track_id={}", t.id), None).await;
    assert_eq!(v["parts"].as_array().unwrap().len(), 2);

    let (st, _) = call(
        &p,
        "PUT",
        "/song",
        Some(json!({"track_id": 999, "parts": []})),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    call(
        &p,
        "PUT",
        "/song",
        Some(json!({"track_id": t.id, "parts": []})),
    )
    .await;
    let (_, v) = call(&p, "GET", &format!("/song?track_id={}", t.id), None).await;
    assert_eq!(v["parts"], json!([]));
}
