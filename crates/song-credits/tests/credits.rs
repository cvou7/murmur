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
