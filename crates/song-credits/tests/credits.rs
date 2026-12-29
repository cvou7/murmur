//! The module end to end, with the outside world answered from values.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur_core::module::BoxFuture;
use murmur_core::{Database, Module};
use murmur_song_credits::outside::Outside;
use murmur_song_credits::{SongCredits, SongRef};
use serde_json::{json, Value};
use tower::ServiceExt;

const REC: &str = "3de7bbe5-98ab-4905-ba8d-8866d9b37459";

#[derive(Default)]
struct Fake {
    asked: AtomicUsize,
    mb_down: bool,
}

impl Outside for Fake {
    fn page(&self, _url: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(json!({"title": "I Am Impossible", "description": "prod. m8i"})) })
    }

    fn musicbrainz(
        &self,
        path: String,
        _query: Vec<(&'static str, String)>,
    ) -> BoxFuture<'_, anyhow::Result<Option<Value>>> {
        let down = self.mb_down;
        Box::pin(async move {
            if down {
                anyhow::bail!("MusicBrainz answered 503");
            }
            Ok(Some(if path == "release" {
                json!({"releases": [{"title": "Unmusique", "date": "2025", "relations": []}]})
            } else if path == "recording" {
                json!({"recordings": [{"id": REC, "title": "I Am Impossible", "length": 118000,
                    "artist-credit": [{"artist": {"name": "Lucy Bedroque"}}]}]})
            } else {
                json!({"relations": [{"type": "producer",
                    "artist": {"id": "f4c20185-25c6-4546-ad8b-650d611ace13", "name": "M8I"}}]})
            }))
        })
    }
}

fn module(fake: Arc<Fake>) -> (tempfile::TempDir, SongCredits) {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("murmur.db")).unwrap());
    let c = SongCredits::with_outside(db, fake).unwrap();
    (dir, c)
}

fn song() -> SongRef {
    SongRef {
        url: Some("https://www.youtube.com/watch?v=v_V6IFHaTXQ".into()),
        title: Some("I Am Impossible".into()),
        artist: Some("Lucy Bedroque".into()),
        duration: Some(118.0),
        ..Default::default()
    }
}

#[tokio::test]
async fn sources_are_put_together_and_kept() {
    let fake = Arc::new(Fake::default());
    let (_dir, c) = module(fake.clone());
    let a = c.credits(&song(), false).await.unwrap();
    assert_eq!(a.roles.len(), 1);
    assert_eq!(a.roles[0].role, "Producer");
    let p = &a.roles[0].people;
    assert_eq!(p.len(), 1, "{p:?}");
    assert_eq!(p[0].sources, ["YouTube's description", "MusicBrainz"]);
    assert!(p[0].mbid.is_some());
    assert!(a.unreachable.is_empty());

    assert_eq!(c.credits(&song(), false).await.unwrap(), a);
    assert_eq!(fake.asked.load(Ordering::SeqCst), 1);
    c.credits(&song(), true).await.unwrap();
    assert_eq!(fake.asked.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn an_unreachable_source_is_named() {
    let (_dir, c) = module(Arc::new(Fake {
        mb_down: true,
        ..Default::default()
    }));
    let a = c.credits(&song(), false).await.unwrap();
    assert_eq!(a.unreachable, ["MusicBrainz"]);
    assert_eq!(a.roles[0].people[0].name, "m8i");
}

#[tokio::test]
async fn switched_off_asks_nothing() {
    let fake = Arc::new(Fake::default());
    let (_dir, c) = module(fake.clone());
    let send = |method: &str, path: &str, body: &str| {
        c.router().oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
    };
    let r = send("PUT", "/settings", r#"{"enabled":false}"#)
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let r = send("GET", "/song?url=https://youtu.be/v_V6IFHaTXQ&title=x", "")
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CONFLICT);
    assert_eq!(fake.asked.load(Ordering::SeqCst), 0);
}

/// A library song; `raw` is what its download kept of its page.
fn in_library(db: &Database, id: i64, title: &str, artist: &str, raw: Option<Value>) {
    db.conn()
        .execute(
            "INSERT INTO tracks (id, source, source_id, source_url, title, artist, duration, raw_metadata)
             VALUES (?1, 'youtube', ?2, ?3, ?4, ?5, 118.0, ?6)",
            rusqlite::params![
                id,
                format!("v_V6IFHaT{id:02}"),
                url_of(id),
                title,
                artist,
                raw.map(|r| r.to_string())
            ],
        )
        .unwrap();
}

fn url_of(id: i64) -> String {
    format!("https://www.youtube.com/watch?v=v_V6IFHaT{id:02}")
}

async fn ask(c: &SongCredits, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let r = c
        .router()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = r.status();
    let bytes = axum::body::to_bytes(r.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// Every producer, once the library's own details are read.
async fn all(c: &SongCredits) -> Vec<Value> {
    for _ in 0..200 {
        let (status, v) = ask(c, "GET", "/producers", Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        if v["reading"] == false {
            return v["producers"].as_array().unwrap().clone();
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("still reading");
}

fn titles(v: &Value) -> Vec<&str> {
    let list = v.as_array().unwrap();
    list.iter().map(|t| t["title"].as_str().unwrap()).collect()
}

fn library(fake: Arc<Fake>) -> (tempfile::TempDir, Arc<Database>, SongCredits) {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("murmur.db")).unwrap());
    let c = SongCredits::with_outside(db.clone(), fake).unwrap();
    in_library(&db, 1, "I Am Impossible", "Lucy Bedroque", None);
    in_library(&db, 2, "a song (prod. m8i & Jane)", "x", None);
    let raw = json!({"webpage_url": url_of(3), "title": "b", "description": "out now\nprod. M8I"});
    in_library(&db, 3, "b", "x", Some(raw));
    // Details of another page than the song's link say nothing about it.
    let raw = json!({"webpage_url": url_of(9), "title": "c", "description": "prod. nobody"});
    in_library(&db, 4, "c", "x", Some(raw));
    (dir, db, c)
}

#[tokio::test]
async fn producers_come_from_the_library_without_asking_anyone() {
    let fake = Arc::new(Fake::default());
    let (_dir, _db, c) = library(fake.clone());
    let p = all(&c).await;
    assert_eq!(fake.asked.load(Ordering::SeqCst), 0);
    let got: Vec<(&str, &Value)> = p
        .iter()
        .map(|p| (p["name"].as_str().unwrap(), &p["tracks"]))
        .collect();
    assert_eq!(got, [("Jane", &json!([2])), ("M8I", &json!([2, 3]))]);

    // A look at the first song says who m8i is on MusicBrainz.
    let song = SongRef {
        track_id: Some(1),
        ..Default::default()
    };
    c.credits(&song, false).await.unwrap();
    let p = all(&c).await;
    assert_eq!(p[1]["tracks"], json!([1, 2, 3]));
    assert_eq!(p[1]["mbid"], "f4c20185-25c6-4546-ad8b-650d611ace13");
    // A joint credit is shown as two.
    let two = SongRef {
        track_id: Some(2),
        ..Default::default()
    };
    let a = c.credits(&two, false).await.unwrap();
    let names: Vec<&str> = a.roles[0].people.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["m8i", "Jane"]);
}

#[tokio::test]
async fn a_producer_added_by_hand_can_be_taken_back() {
    let (_dir, db, c) = library(Arc::new(Fake::default()));
    all(&c).await;
    let body = json!({"track_ids": [3, 4], "name": " Kenny  B "});
    let (status, v) = ask(&c, "POST", "/by-hand", body.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{v}");
    let ids: Vec<String> = v["added"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["id"].to_string())
        .collect();
    assert_eq!(ids.len(), 2);
    // Adding again changes nothing.
    let (_, again) = ask(&c, "POST", "/by-hand", body).await;
    assert_eq!(again["added"], json!([]));

    let (_, v) = ask(&c, "POST", "/produced", json!({"names": ["kenny b"]})).await;
    assert_eq!(titles(&v["tracks"]), ["b", "c"]);
    let song = SongRef {
        track_id: Some(4),
        ..Default::default()
    };
    let a = c.credits(&song, false).await.unwrap();
    let kenny = a.roles[0].people.iter().find(|p| p.name == "Kenny B");
    let kenny = kenny.expect("shown with the song's credits");
    assert_eq!(kenny.sources, ["you"]);
    assert!(kenny.own.is_some());

    // Undo of removing a song brings them back too.
    let removed = {
        let conn = db.conn();
        let r = murmur_core::trash::take(&conn, 4).unwrap();
        conn.execute("DELETE FROM tracks WHERE id = 4", []).unwrap();
        r.unwrap()
    };
    let (_, v) = ask(&c, "POST", "/produced", json!({"names": ["kenny b"]})).await;
    assert_eq!(titles(&v["tracks"]), ["b"]);
    murmur_core::trash::restore(&db.conn(), removed).unwrap();

    let path = format!("/by-hand?ids={}", ids.join(","));
    let (status, _) = ask(&c, "DELETE", &path, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, v) = ask(&c, "POST", "/produced", json!({"names": ["kenny b"]})).await;
    assert_eq!(v["tracks"], json!([]));

    for bad in [
        json!({"track_ids": [1], "name": " - "}),
        json!({"track_ids": [], "name": "x"}),
        json!({"track_ids": [1], "name": "x", "mbid": "nope"}),
    ] {
        let (status, _) = ask(&c, "POST", "/by-hand", bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = ask(
        &c,
        "POST",
        "/by-hand",
        json!({"track_ids": [99], "name": "x"}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn looking_everything_up_asks_about_each_song_once() {
    let fake = Arc::new(Fake::default());
    let (_dir, _db, c) = library(fake.clone());
    let (_, v) = ask(&c, "PUT", "/settings", json!({"look_all": true})).await;
    assert_eq!(
        v,
        json!({"enabled": true, "look_all": true, "total": 4, "left": 4})
    );
    let mut opened = 0;
    while let Some((answered, page)) = c.look_up_next().await.unwrap() {
        assert!(answered);
        opened += page as usize;
    }
    // The third song's page was kept with its download.
    assert_eq!((opened, fake.asked.load(Ordering::SeqCst)), (3, 3));
    let (_, v) = ask(&c, "GET", "/settings", Value::Null).await;
    assert_eq!(v["left"], 0);
}

#[tokio::test]
async fn a_source_that_never_answers_doesnt_keep_it_going() {
    let (_dir, db, c) = library(Arc::new(Fake {
        mb_down: true,
        ..Default::default()
    }));
    let mut tries = 0;
    while let Some((answered, _)) = c.look_up_next().await.unwrap() {
        assert!(!answered);
        tries += 1;
        assert!(tries < 20);
        // As if an hour went by.
        db.conn()
            .execute(
                "UPDATE song_credits SET checked_at = '2020-01-01T00:00:00Z'",
                [],
            )
            .unwrap();
    }
    assert_eq!(tries, 8);
}
