mod common;

use std::sync::atomic::Ordering;

use common::{app, App};
use serde_json::{json, Value};

async fn make(a: &App, seed: Value) -> i64 {
    let (status, v) = a
        .call("POST", "/mixes", Some(json!({ "seed": seed })))
        .await;
    assert_eq!(status, 201, "{v}");
    v["id"].as_i64().unwrap()
}

fn songs(v: &Value) -> &Vec<Value> {
    v["songs"].as_array().unwrap()
}

fn titles(v: &Value) -> Vec<String> {
    songs(v)
        .iter()
        .map(|s| s["title"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn an_artist_fills_a_mix_of_new_songs() {
    let a = app();
    // The library has one of the songs the artist's mix would find.
    a.track("Alpha one", "Alpha", Some("https://soundcloud.com/al/one"));
    a.track("Alpha two", "Alpha", None);
    *a.sites.beside.lock().unwrap() = vec![("Alpha".into(), vec!["Beside".into()])];
    let id = make(&a, json!({"kind": "artist", "name": "Alpha"})).await;
    let path = format!("/mixes/{id}");
    let v = a.settled(&path).await;
    assert_eq!(v["name"], "Alpha mix");
    assert_eq!(songs(&v).len(), 30);
    // Only new by default, and every song says why it's there.
    assert!(songs(&v).iter().all(|s| s["track_id"].is_null()));
    assert!(!titles(&v).contains(&"Alpha one".to_string()));
    // Nor the one with nothing to play: it's still not new to them.
    assert!(!titles(&v).contains(&"Alpha two".to_string()));
    assert!(songs(&v)
        .iter()
        .all(|s| !s["reason"].as_str().unwrap().is_empty()));
    let by_alpha = songs(&v).iter().filter(|s| s["artist"] == "Alpha").count();
    assert!((1..=5).contains(&by_alpha), "{by_alpha}");
    // Each song keeps its artist's page, for the name to open.
    assert!(songs(&v)
        .iter()
        .all(|s| s["artist_page"]["site"] == "soundcloud"));

    // All the way to "mix in my library": the owned song comes in.
    let (status, _) = a.call("PUT", &path, Some(json!({"mix_in": 100}))).await;
    assert_eq!(status, 204);
    let v = a.settled(&path).await;
    assert!(titles(&v).contains(&"Alpha one".to_string()));
}

#[tokio::test]
async fn pins_stay_and_turned_down_songs_never_come_back() {
    let a = app();
    let id = make(
        &a,
        json!({"kind": "song", "url": "https://soundcloud.com/me/start", "title": "Start"}),
    )
    .await;
    let path = format!("/mixes/{id}");
    let v = a.settled(&path).await;
    assert_eq!(songs(&v).len(), 30);
    let pinned = songs(&v)[4].clone();
    let gone = songs(&v)[0].clone();

    let body = json!({"key": pinned["key"], "pinned": true});
    a.call("POST", &format!("{path}/pin"), Some(body)).await;
    let body = json!({"key": gone["key"], "removed": true});
    a.call("POST", &format!("{path}/remove"), Some(body)).await;
    a.call("POST", &format!("{path}/refresh"), None).await;
    let v = a.settled(&path).await;
    assert_eq!(songs(&v)[4]["key"], pinned["key"]);
    assert_eq!(songs(&v)[4]["pinned"], true);
    assert!(!titles(&v).contains(&gone["title"].as_str().unwrap().to_string()));
    // Ten others were left over, so a refresh brings them in.
    assert_eq!(songs(&v).len(), 30);

    // Two songs by one artist turned down: no more of them.
    let artist = songs(&v)[0]["artist"].clone();
    let theirs: Vec<Value> = songs(&v)
        .iter()
        .filter(|s| s["artist"] == artist && s["pinned"] == false)
        .take(2)
        .cloned()
        .collect();
    assert_eq!(theirs.len(), 2);
    for s in &theirs {
        let body = json!({"key": s["key"], "removed": true});
        a.call("POST", &format!("{path}/remove"), Some(body)).await;
    }
    a.call("POST", &format!("{path}/refresh"), None).await;
    let v = a.settled(&path).await;
    assert!(songs(&v)
        .iter()
        .all(|s| s["artist"] != artist || s["pinned"] == true));
}

#[tokio::test]
async fn offline_a_mix_keeps_its_songs() {
    let a = app();
    let id = make(&a, json!({"kind": "artist", "name": "Alpha"})).await;
    let path = format!("/mixes/{id}");
    let before = titles(&a.settled(&path).await);
    a.sites.offline.store(true, Ordering::SeqCst);
    a.call("POST", &format!("{path}/refresh"), None).await;
    let v = a.settled(&path).await;
    // Everything needed was kept, so it still fills.
    assert_eq!(titles(&v).len(), before.len());

    let other = make(&a, json!({"kind": "artist", "name": "Unheard Of"})).await;
    let v = a.settled(&format!("/mixes/{other}")).await;
    assert!(songs(&v).is_empty());
    assert_eq!(v["error"], "Couldn't reach the sites.");

    let (_, v) = a.call("GET", "/mixes", None).await;
    assert_eq!(v["mixes"].as_array().unwrap().len(), 2);
    a.call("DELETE", &path, None).await;
    assert_eq!(a.call("GET", &path, None).await.0, 404);
}

#[tokio::test]
async fn only_real_songs_can_seed_a_mix() {
    let a = app();
    for seed in [
        json!({"kind": "song", "url": "https://example.com/x", "title": "X"}),
        json!({"kind": "song", "track_id": 99}),
        json!({"kind": "artist", "name": "  "}),
    ] {
        let (status, _) = a
            .call("POST", "/mixes", Some(json!({ "seed": seed })))
            .await;
        assert_eq!(status, 400);
    }
}

#[tokio::test]
async fn mixes_are_made_from_what_the_owner_listens_to() {
    let a = app();
    let (_, v) = a.call("GET", "/mixes", None).await;
    assert_eq!(v["mixes"].as_array().unwrap().len(), 0, "nothing to go on");

    for artist in ["Alpha", "Beta", "Gamma", "Delta"] {
        a.track(&format!("{artist} song"), artist, None);
    }
    let v = a.settled("/mixes").await;
    let made = v["mixes"].as_array().unwrap();
    assert_eq!(made.len(), 4);
    assert_eq!(made[0]["name"], "New this week");
    assert!(made.iter().all(|m| m["auto"] == true && m["count"] == 30));
    let id = made[0]["id"].as_i64().unwrap();
    let path = format!("/mixes/{id}");
    // New songs only, and its picks are Murmur's to choose.
    let weekly = a.settled(&path).await;
    assert!(songs(&weekly).iter().all(|s| s["track_id"].is_null()));
    let (status, _) = a.call("DELETE", &path, None).await;
    assert_eq!(status, 400);

    // Asked again the same week, nothing is remade.
    let asked = a.sites.asked.load(Ordering::SeqCst);
    a.settled("/mixes").await;
    assert_eq!(a.sites.asked.load(Ordering::SeqCst), asked);

    // Made last week: renewed.
    a.db.conn()
        .execute(
            "UPDATE discovery_mixes SET made_at = made_at - 8 * 86400",
            [],
        )
        .unwrap();
    a.settled("/mixes").await;
    let renewed = a.settled(&path).await;
    assert!(renewed["made_at"].as_i64().unwrap() > weekly["made_at"].as_i64().unwrap() - 60);

    // Switched off, they're gone from the list; the user's stay.
    let (status, _) = a
        .call("PUT", "/mixes/auto", Some(json!({"on": false})))
        .await;
    assert_eq!(status, 204);
    let (_, v) = a.call("GET", "/mixes", None).await;
    assert_eq!(v["mixes"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn a_playlist_gets_songs_that_go_with_it_and_arent_in_it() {
    let a = app();
    let ids = [
        a.track("Start", "Alpha", Some("https://soundcloud.com/me/start")),
        a.track("Alpha one", "Alpha", None),
    ];
    let ask = |extra: Value| {
        let playlist = json!({"id": 1, "created_at": "2026-01-02T03:04:05Z"});
        let mut body = json!({ "playlist": playlist, "track_ids": ids });
        for (k, v) in extra.as_object().unwrap() {
            body[k] = v.clone();
        }
        body
    };
    let settled = |body: Value| {
        let a = &a;
        async move {
            let mut body = body;
            for _ in 0..500 {
                let (status, v) = a.call("POST", "/recommend", Some(body.clone())).await;
                // Refresh is asked once; after that only for progress.
                body.as_object_mut().unwrap().remove("refresh");
                assert_eq!(status, 200, "{v}");
                if v["refreshing"] != true {
                    return v;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            panic!("never settled");
        }
    };
    let v = settled(ask(json!({}))).await;
    assert!((10..=20).contains(&songs(&v).len()));
    assert!(!titles(&v).contains(&"Alpha one".to_string()));
    assert!(songs(&v)
        .iter()
        .all(|s| !s["reason"].as_str().unwrap().is_empty()));

    // Asked again, a day later or with the playlist changed, it's the same
    // list, and the sites aren't asked.
    a.db.conn()
        .execute("UPDATE discovery_cache SET fetched_at = 0", [])
        .unwrap();
    let asked = a.sites.asked.load(Ordering::SeqCst);
    let same = settled(ask(json!({}))).await;
    assert_eq!(songs(&same), songs(&v));
    let fewer = settled(ask(json!({ "track_ids": [ids[0]] }))).await;
    assert_eq!(songs(&fewer), songs(&v));
    assert_eq!(a.sites.asked.load(Ordering::SeqCst), asked);

    // A song since added to the playlist drops out; the rest stay in place.
    let first = songs(&v)[0].clone();
    let added = a.track(
        first["title"].as_str().unwrap(),
        first["artist"].as_str().unwrap(),
        None,
    );
    let with = settled(ask(json!({ "track_ids": [ids[0], ids[1], added] }))).await;
    assert!(!titles(&with).contains(&first["title"].as_str().unwrap().to_string()));
    let kept = &songs(&v)[1..];
    assert!(kept.iter().all(|s| songs(&with).contains(s)));

    // Refreshing leaves out what's been shown, and that list is kept in turn.
    let shown: Vec<Value> = songs(&v).iter().map(|s| s["url"].clone()).collect();
    let next = settled(ask(json!({ "refresh": true }))).await;
    assert!(songs(&next).iter().all(|s| !shown.contains(&s["url"])));
    assert_eq!(songs(&settled(ask(json!({}))).await), songs(&next));

    // "Not for me" takes it out at once, and it isn't offered again.
    let gone = songs(&next)[0].clone();
    let not_for_me = |on: bool| {
        json!({"url": gone["url"], "title": gone["title"], "artist": gone["artist"],
               "duration": gone["duration"], "dismissed": on})
    };
    let (status, _) = a
        .call("POST", "/recommend/dismiss", Some(not_for_me(true)))
        .await;
    assert_eq!(status, 204);
    let again = settled(ask(json!({}))).await;
    assert!(songs(&again).iter().all(|s| s["url"] != gone["url"]));
    let fresh = settled(ask(json!({ "refresh": true }))).await;
    assert!(songs(&fresh).iter().all(|s| s["url"] != gone["url"]));
    a.call("POST", "/recommend/dismiss", Some(not_for_me(false)))
        .await;
    // Undone before a refresh, it's back where it was.
    let gone = songs(&fresh)[0].clone();
    let turn = |on: bool| {
        json!({"url": gone["url"], "title": gone["title"], "artist": gone["artist"],
               "duration": gone["duration"], "dismissed": on})
    };
    a.call("POST", "/recommend/dismiss", Some(turn(true))).await;
    a.call("POST", "/recommend/dismiss", Some(turn(false)))
        .await;
    assert_eq!(songs(&settled(ask(json!({}))).await), songs(&fresh));
}
