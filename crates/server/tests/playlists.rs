//! The playlists module through the server, next to the core track routes
//! the UI uses with it.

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

fn app() -> (axum::Router, Arc<Database>) {
    let config = Arc::new(Config::parse(Path::new("t.toml"), "").unwrap());
    let db = Arc::new(Database::open_in_memory().unwrap());
    let ctx = CoreContext {
        parts: Default::default(),
        sound: Default::default(),
        config,
        db: db.clone(),
        tools: murmur_core::Tools::path_only(),
        listens: Default::default(),
        related: Default::default(),
        catalog: Default::default(),
        artist_order: Default::default(),
        shared_lists: Default::default(),
    };
    let playlists: Arc<dyn Module> = Arc::new(murmur_playlists::Playlists::start(&ctx).unwrap());
    let router = common::as_app(build_router(App {
        ctx,
        modules: Arc::new(vec![playlists]),
        bin: Arc::new(murmur_core::files::SystemBin),
        key: common::key(),
    }));
    (router, db)
}

async fn call(
    r: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let b = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "127.0.0.1:8643");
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
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into()))
    };
    (status, v)
}

fn song(db: &Database, id: &str, file: Option<&str>) -> i64 {
    tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some(id.into()),
            source_url: Some(format!("https://www.youtube.com/watch?v={id}")),
            title: format!("Song {id}"),
            artist: Some("Artist".into()),
            file_path: file.map(str::to_string),
            duration: Some(60.0),
            ..Default::default()
        },
    )
    .unwrap()
    .0
    .id
}

#[tokio::test]
async fn build_a_playlist_and_export_it() {
    let (r, db) = app();
    let local = song(&db, "aaaaaaaaaaa", Some("C:/Music/a.opus"));
    let stream = song(&db, "bbbbbbbbbbb", None);

    let (s, p) = call(
        &r,
        "POST",
        "/api/playlists",
        Some(json!({ "name": " Gym " })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(p["name"], "Gym");
    let id = p["id"].as_i64().unwrap();

    let (s, added) = call(
        &r,
        "POST",
        &format!("/api/playlists/{id}/tracks"),
        Some(json!({ "track_ids": [stream, local, stream] })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(added["added"], 2);
    assert_eq!(added["already"], 1);
    assert_eq!(added["playlist"]["downloaded_count"], 1);

    let (_, m) = call(
        &r,
        "GET",
        &format!("/api/playlists/membership?tracks={local},999"),
        None,
    )
    .await;
    assert_eq!(
        m["tracks"][local.to_string()],
        json!([{ "id": id, "name": "Gym" }])
    );
    assert!(m["tracks"].get("999").is_none());

    // Reorder: the downloaded song first.
    let (_, full) = call(&r, "GET", &format!("/api/playlists/{id}"), None).await;
    let second = full["entries"][1]["entry_id"].as_i64().unwrap();
    let (s, _) = call(
        &r,
        "POST",
        &format!("/api/playlists/{id}/entries/{second}/move"),
        Some(json!({ "to": 0 })),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    let (_, text) = call(&r, "GET", &format!("/api/playlists/{id}/m3u"), None).await;
    assert_eq!(
        text,
        "#EXTM3U\r\n#PLAYLIST:Gym\r\n#EXTINF:60,Artist - Song aaaaaaaaaaa\r\nC:/Music/a.opus\r\n"
    );

    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("Gym.m3u8");
    let (s, e) = call(
        &r,
        "POST",
        &format!("/api/playlists/{id}/export"),
        Some(json!({ "path": target.to_str().unwrap() })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{e}");
    assert_eq!(e["written"], 1);
    assert_eq!(e["left_out"], 1);
    assert!(std::fs::read_to_string(&target)
        .unwrap()
        .starts_with("#EXTM3U"));

    let (s, _) = call(
        &r,
        "POST",
        &format!("/api/playlists/{id}/export"),
        Some(json!({ "path": dir.path().join("evil.bat").to_str().unwrap() })),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // A streaming song removed from the library leaves the playlist too.
    let (s, _) = call(&r, "DELETE", &format!("/api/tracks/{stream}"), None).await;
    assert_eq!(s, StatusCode::OK);
    let (_, full) = call(&r, "GET", &format!("/api/playlists/{id}"), None).await;
    assert_eq!(full["track_count"], 1);

    // Deleting the playlist keeps the song and its file entry.
    let (s, _) = call(&r, "DELETE", &format!("/api/playlists/{id}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, lists) = call(&r, "GET", "/api/playlists", None).await;
    assert_eq!(lists["playlists"], json!([]));
    assert_eq!(tracks::count(&db.conn()).unwrap(), 1);
}

#[tokio::test]
async fn bad_requests_are_refused() {
    let (r, db) = app();
    let (s, _) = call(&r, "POST", "/api/playlists", Some(json!({ "name": "  " }))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(&r, "GET", "/api/playlists/42", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, p) = call(&r, "POST", "/api/playlists", Some(json!({ "name": "x" }))).await;
    let id = p["id"].as_i64().unwrap();
    let (s, _) = call(
        &r,
        "POST",
        &format!("/api/playlists/{id}/tracks"),
        Some(json!({ "track_ids": [12345] })),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(&r, "GET", "/api/playlists/membership?tracks=1,x", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let a = song(&db, "ccccccccccc", None);
    let (s, renamed) = call(
        &r,
        "PATCH",
        &format!("/api/playlists/{id}"),
        Some(json!({ "name": "Chill" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(renamed["name"], "Chill");
    let (s, _) = call(
        &r,
        "DELETE",
        &format!("/api/playlists/{id}/entries/{a}"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn folders_and_descriptions() {
    let (r, db) = app();
    let a = song(&db, "aaaaaaaaaaa", None);
    let b = song(&db, "bbbbbbbbbbb", None);
    let (_, p) = call(&r, "POST", "/api/playlists", Some(json!({ "name": "Gym" }))).await;
    let gym = p["id"].as_i64().unwrap();
    let (_, p) = call(&r, "POST", "/api/playlists", Some(json!({ "name": "Run" }))).await;
    let run = p["id"].as_i64().unwrap();
    call(
        &r,
        "POST",
        &format!("/api/playlists/{gym}/tracks"),
        Some(json!({ "track_ids": [a, b] })),
    )
    .await;
    call(
        &r,
        "POST",
        &format!("/api/playlists/{run}/tracks"),
        Some(json!({ "track_ids": [b] })),
    )
    .await;

    let (s, d) = call(
        &r,
        "PATCH",
        &format!("/api/playlists/{gym}"),
        Some(json!({ "description": " For lifting " })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(d["description"], "For lifting");
    assert_eq!(d["name"], "Gym", "the name stays");

    let (s, f) = call(
        &r,
        "POST",
        "/api/playlists/folders",
        Some(json!({ "name": "Workout" })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let fid = f["id"].as_i64().unwrap();
    for id in [gym, run] {
        let (s, moved) = call(
            &r,
            "POST",
            &format!("/api/playlists/{id}/folder"),
            Some(json!({ "folder_id": fid })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(moved["folder_id"], fid);
    }
    let (_, all) = call(&r, "GET", "/api/playlists", None).await;
    assert_eq!(all["folders"][0]["name"], "Workout");
    let (s, v) = call(&r, "GET", &format!("/api/playlists/folders/{fid}"), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["name"], "Workout");
    assert_eq!(v["playlists"].as_array().unwrap().len(), 2);
    assert_eq!(v["track_count"], 2);
    let (_, t) = call(
        &r,
        "GET",
        &format!("/api/playlists/folders/{fid}/tracks"),
        None,
    )
    .await;
    let ids: Vec<i64> = t["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![a, b]);

    let (s, _) = call(&r, "DELETE", &format!("/api/playlists/folders/{fid}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, p) = call(&r, "GET", &format!("/api/playlists/{gym}"), None).await;
    assert_eq!(p["folder_id"], Value::Null);
    assert_eq!(p["entries"].as_array().unwrap().len(), 2);
    let (s, _) = call(&r, "GET", &format!("/api/playlists/folders/{fid}"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = call(
        &r,
        "POST",
        &format!("/api/playlists/{gym}/folder"),
        Some(json!({ "folder_id": fid })),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn nested_folders_and_pictures_through_the_routes() {
    let (r, db) = app();
    let a = song(&db, "aaaaaaaaaaa", None);
    let (_, p) = call(&r, "POST", "/api/playlists", Some(json!({ "name": "Gym" }))).await;
    let gym = p["id"].as_i64().unwrap();
    call(
        &r,
        "POST",
        &format!("/api/playlists/{gym}/tracks"),
        Some(json!({ "track_ids": [a] })),
    )
    .await;
    let (s, outer) = call(
        &r,
        "POST",
        "/api/playlists/folders",
        Some(json!({ "name": "Outer" })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let outer = outer["id"].as_i64().unwrap();
    let (s, inner) = call(
        &r,
        "POST",
        "/api/playlists/folders",
        Some(json!({ "name": "Inner", "parent_id": outer })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(inner["parent_id"], outer);
    let inner = inner["id"].as_i64().unwrap();
    call(
        &r,
        "POST",
        &format!("/api/playlists/{gym}/folder"),
        Some(json!({ "folder_id": inner })),
    )
    .await;
    let (_, v) = call(&r, "GET", &format!("/api/playlists/folders/{outer}"), None).await;
    assert_eq!(v["folders"][0]["name"], "Inner");
    assert_eq!(v["track_count"], 1);
    // A folder can't go inside its own folder.
    let (s, _) = call(
        &r,
        "POST",
        &format!("/api/playlists/folders/{outer}/parent"),
        Some(json!({ "parent_id": inner })),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, f) = call(
        &r,
        "POST",
        &format!("/api/playlists/folders/{inner}/parent"),
        Some(json!({ "parent_id": null })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(f["parent_id"], Value::Null);

    // A picture goes in as the request body, comes out as it went in.
    let png: Vec<u8> = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 9, 9];
    let put = |bytes: Vec<u8>| {
        Request::builder()
            .method("PUT")
            .uri(format!("/api/playlists/{gym}/picture"))
            .header("host", "127.0.0.1:8643")
            .body(Body::from(bytes))
            .unwrap()
    };
    let res = r.clone().oneshot(put(png.clone())).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let (_, p) = call(&r, "GET", &format!("/api/playlists/{gym}"), None).await;
    assert_eq!(p["picture"], 1);
    let res = r
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/playlists/{gym}/picture"))
                .header("host", "127.0.0.1:8643")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["content-type"], "image/png");
    let got = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(got.as_ref(), png.as_slice());
    let res = r
        .clone()
        .oneshot(put(b"not a picture".to_vec()))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let (s, p) = call(&r, "DELETE", &format!("/api/playlists/{gym}/picture"), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p["picture"], Value::Null);
    let (s, _) = call(&r, "GET", &format!("/api/playlists/{gym}/picture"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn saved_site_playlists_through_the_routes() {
    let (r, _db) = app();
    let (s, f) = call(
        &r,
        "POST",
        "/api/playlists/folders",
        Some(json!({"name": "Rap"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let folder = f["id"].as_i64().unwrap();
    let (s, saved) = call(
        &r,
        "POST",
        "/api/playlists/site",
        Some(json!({
            "site": "youtube",
            "site_id": "PL6W8_Tj9ix7zLi-zY19nprluehUAZVtV9",
            "title": "Internet rap",
            "owner": "Someone",
            "cover_url": "https://i.ytimg.com/x.jpg",
            "track_count": 40,
            "folder_id": folder,
        })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{saved}");
    let id = saved["id"].as_i64().unwrap();
    assert_eq!(
        saved["link"],
        "https://music.youtube.com/playlist?list=PL6W8_Tj9ix7zLi-zY19nprluehUAZVtV9"
    );
    assert_eq!(saved["folder_id"], folder);

    let (_, all) = call(&r, "GET", "/api/playlists", None).await;
    assert_eq!(all["site_playlists"].as_array().unwrap().len(), 1);
    assert_eq!(
        all["playlists"].as_array().unwrap().len(),
        0,
        "no playlist of songs is made"
    );

    let (s, v) = call(
        &r,
        "PATCH",
        &format!("/api/playlists/site/{id}"),
        Some(json!({"title": "Renamed", "track_count": 41})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["title"], "Renamed");
    assert_eq!(v["track_count"], 41);

    let (s, v) = call(
        &r,
        "POST",
        &format!("/api/playlists/site/{id}/folder"),
        Some(json!({"folder_id": null})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["folder_id"], Value::Null);

    // Bad sites, IDs and fields are refused.
    for bad in [
        json!({"site": "spotify", "site_id": "x", "title": "x"}),
        json!({"site": "youtube", "site_id": "OLAK5uy_abcdefghijklmnop", "title": "x"}),
        json!({"site": "youtube", "site_id": "PL6W8_Tj9ix7zLi-zY19nprluehUAZVtV9", "title": "x", "cmd": "y"}),
    ] {
        let (s, _) = call(&r, "POST", "/api/playlists/site", Some(bad.clone())).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad}");
    }

    let (s, _) = call(&r, "DELETE", &format!("/api/playlists/site/{id}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = call(&r, "DELETE", &format!("/api/playlists/site/{id}"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}
