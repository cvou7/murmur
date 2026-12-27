use axum::body::Body;
use axum::http::Request;
use murmur_core::{Database, Module};
use serde_json::{json, Value};
use tower::ServiceExt;

use super::*;

async fn call(
    a: &AutoPlaylists,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(b) => {
            req = req.header("content-type", "application/json");
            Body::from(b.to_string())
        }
        None => Body::empty(),
    };
    let res = a.router().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn setup() -> AutoPlaylists {
    let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
    for t in ["Alpha", "Beta", "Gamma"] {
        db.conn()
            .execute(
                "INSERT INTO tracks (source, source_id, title, artist, duration) VALUES ('local', ?1, ?1, 'Otuka', 200)",
                [t],
            )
            .unwrap();
    }
    AutoPlaylists::start_with(db).unwrap()
}

fn spec(extra: Value) -> Value {
    let mut v = json!({
        "name": "Mine",
        "match_all": true,
        "rules": [{"field": "title", "op": "contains", "value": "a"}],
        "sort": "title",
        "descending": true,
    });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

#[tokio::test]
async fn make_open_edit_and_delete() {
    let a = setup();
    let (s, made) = call(&a, "POST", "/", Some(spec(json!({})))).await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    let id = made["id"].as_i64().unwrap();

    let (_, list) = call(&a, "GET", "/", None).await;
    assert_eq!(list["auto_playlists"][0]["name"], "Mine");
    assert_eq!(list["auto_playlists"][0]["track_count"], 3);

    let (_, one) = call(&a, "GET", &format!("/{id}"), None).await;
    let titles: Vec<&str> = one["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Gamma", "Beta", "Alpha"]);
    assert_eq!(one["duration"], 600.0);
    assert_eq!(one["rules"][0]["field"], "title");

    let (s, _) = call(
        &a,
        "PUT",
        &format!("/{id}"),
        Some(spec(json!({"name": "  Better  list ", "limit": 1}))),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (_, one) = call(&a, "GET", &format!("/{id}"), None).await;
    assert_eq!(one["name"], "Better list");
    assert_eq!(one["tracks"].as_array().unwrap().len(), 1);

    let (s, _) = call(&a, "DELETE", &format!("/{id}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = call(&a, "GET", &format!("/{id}"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = call(&a, "DELETE", &format!("/{id}"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = call(&a, "PUT", &format!("/{id}"), Some(spec(json!({})))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn bad_input_is_refused() {
    let a = setup();
    let (s, _) = call(&a, "POST", "/", Some(spec(json!({"name": "  "})))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(
        &a,
        "POST",
        "/",
        Some(spec(
            json!({"rules": [{"field": "title", "op": "gt", "value": "x"}]}),
        )),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(&a, "POST", "/", Some(spec(json!({"surprise": 1})))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (_, list) = call(&a, "GET", "/", None).await;
    assert!(list["auto_playlists"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn preview_counts_and_lists_without_saving() {
    let a = setup();
    let mut v = spec(json!({}));
    v.as_object_mut().unwrap().remove("name");
    v["rules"] = json!([{"field": "title", "op": "starts_with", "value": "b"}]);
    let (s, r) = call(&a, "POST", "/preview", Some(v)).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["count"], 1);
    assert_eq!(r["tracks"][0]["title"], "Beta");
    let (_, list) = call(&a, "GET", "/", None).await;
    assert!(list["auto_playlists"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn a_rule_needing_a_module_that_is_off_says_so() {
    let a = setup();
    let rules = json!([{"field": "rating", "op": "ge", "value": 5}]);
    let mut v = spec(json!({"rules": rules}));
    // Saved (the rule is valid) but can't be worked out here.
    let (s, made) = call(&a, "POST", "/", Some(v.clone())).await;
    assert_eq!(s, StatusCode::CREATED);
    let id = made["id"].as_i64().unwrap();
    let (_, one) = call(&a, "GET", &format!("/{id}"), None).await;
    assert_eq!(one["problem"], "ratings are off");
    assert_eq!(one["tracks"], json!([]));
    let (_, list) = call(&a, "GET", "/", None).await;
    assert_eq!(list["auto_playlists"][0]["problem"], "ratings are off");
    assert_eq!(list["auto_playlists"][0]["track_count"], Value::Null);
    v.as_object_mut().unwrap().remove("name");
    let (s, _) = call(&a, "POST", "/preview", Some(v)).await;
    assert_eq!(s, StatusCode::CONFLICT);
}

#[tokio::test]
async fn covers_come_from_the_songs_until_a_picture_is_chosen() {
    let a = setup();
    let (_, made) = call(&a, "POST", "/", Some(spec(json!({})))).await;
    let id = made["id"].as_i64().unwrap();
    let (_, list) = call(&a, "GET", "/", None).await;
    assert_eq!(
        list["auto_playlists"][0]["covers"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(list["auto_playlists"][0]["picture"], Value::Null);

    let put = |bytes: &'static [u8]| {
        let req = Request::builder()
            .method("PUT")
            .uri(format!("/{id}/picture"))
            .body(Body::from(bytes))
            .unwrap();
        a.router().oneshot(req)
    };
    assert_eq!(
        put(b"not a picture").await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(put(b"GIF89a..").await.unwrap().status(), StatusCode::OK);
    let (_, one) = call(&a, "GET", &format!("/{id}"), None).await;
    let first = one["picture"].as_i64().unwrap();
    let (s, _) = call(&a, "GET", &format!("/{id}/picture"), None).await;
    assert_eq!(s, StatusCode::OK);

    let (_, cleared) = call(&a, "DELETE", &format!("/{id}/picture"), None).await;
    assert_eq!(cleared["picture"], Value::Null);
    let (s, _) = call(&a, "GET", &format!("/{id}/picture"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // A new picture never reuses an old address.
    std::thread::sleep(std::time::Duration::from_millis(2));
    put(b"GIF89a..").await.unwrap();
    let (_, one) = call(&a, "GET", &format!("/{id}"), None).await;
    assert!(one["picture"].as_i64().unwrap() > first);
}
