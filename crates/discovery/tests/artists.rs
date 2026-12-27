mod common;

use std::sync::atomic::Ordering;

use common::app;
use serde_json::{json, Value};

fn names(v: &Value) -> Vec<&str> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn suggests_artists_the_owner_does_not_have_most_shared_first() {
    let a = app();
    a.track("Song", "Alpha", None);
    a.track("Other", "Beta feat. Gamma", None);
    *a.sites.beside.lock().unwrap() = vec![
        (
            "Alpha".into(),
            vec!["Only Alpha".into(), "Shared".into(), "Gamma".into()],
        ),
        ("Beta".into(), vec!["Shared".into()]),
    ];

    let v = a.settled("/artists").await;
    // Gamma is already in the library, as a feature.
    assert_eq!(names(&v), ["Shared", "Only Alpha"]);
    assert_eq!(v["items"][0]["because"], json!(["Alpha", "Beta"]));
    assert_eq!(v["based_on"], 2);

    // Answered from what's kept: nothing more is asked.
    let asked = a.sites.asked.load(Ordering::SeqCst);
    a.settled("/artists").await;
    assert_eq!(a.sites.asked.load(Ordering::SeqCst), asked);

    // "Not for me", and undone.
    let no = json!({"name": "Shared", "dismissed": true});
    a.call("POST", "/artists/dismiss", Some(no)).await;
    assert_eq!(names(&a.settled("/artists").await), ["Only Alpha"]);
    let yes = json!({"name": "Shared", "dismissed": false});
    a.call("POST", "/artists/dismiss", Some(yes)).await;
    assert_eq!(
        names(&a.settled("/artists").await),
        ["Shared", "Only Alpha"]
    );

    // Added to the library since: gone.
    a.track("New one", "Shared", None);
    assert_eq!(names(&a.settled("/artists").await), ["Only Alpha"]);

    let (status, songs) = a
        .call("GET", "/artists/songs?site=youtube&id=id-Only_Alpha", None)
        .await;
    assert!(status.is_success());
    assert_eq!(songs["songs"][0]["artist"], "Only Alpha");
}

#[tokio::test]
async fn offline_it_says_so_and_keeps_what_it_had() {
    let a = app();
    for name in ["Alpha", "Beta", "Delta", "Epsilon", "Zeta"] {
        a.track("Song", name, None);
    }
    *a.sites.beside.lock().unwrap() = vec![("Alpha".into(), vec!["Found".into()])];
    a.sites.offline.store(true, Ordering::SeqCst);
    let v = a.settled("/artists").await;
    assert_eq!(v["error"], "Couldn't reach the sites.");
    // It gave up instead of asking about everyone.
    assert_eq!(a.sites.asked.load(Ordering::SeqCst), 3);

    a.sites.offline.store(false, Ordering::SeqCst);
    a.call("POST", "/artists/refresh", None).await;
    let v = a.settled("/artists").await;
    assert_eq!(names(&v), ["Found"]);
    assert_eq!(v["error"], Value::Null);
}
