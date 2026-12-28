//! The Resolve metadata page end to end, with the sites answered from saved
//! files.

mod common;

use std::time::Duration;

use axum::http::StatusCode;
use common::*;
use murmur_core::track_sources;
use murmur_core::tracks::{self, NewTrack};
use murmur_metadata::sources::Seen;
use murmur_metadata::{watch, Metadata};
use serde_json::{json, Value};

const URL: &str = "https://www.youtube.com/watch?v=abcdefghijk";

fn kinds(item: &Value) -> Vec<&str> {
    item["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["kind"].as_str().unwrap())
        .collect()
}

async fn page(m: &Metadata) -> Value {
    let (st, v) = call(m, "GET", "/resolve", None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    v
}

/// Find fixes, and wait for it to end.
async fn find(m: &Metadata, body: Value) -> Value {
    let (st, v) = call(m, "POST", "/resolve/find", Some(body)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    for _ in 0..500 {
        let (_, p) = call(m, "GET", "/resolve/progress", None).await;
        if p["running"] == false {
            return p;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("Find fixes never ended");
}

fn apple(title: &str, artist: &str, album: &str, date: &str, secs: f64) -> Value {
    json!({"results": [{
        "wrapperType": "track", "kind": "song", "trackId": 1, "collectionId": 2,
        "trackName": title, "artistName": artist, "collectionName": album,
        "releaseDate": format!("{date}T12:00:00Z"), "trackTimeMillis": (secs * 1000.0) as i64,
        "artworkUrl100": "https://is1-ssl.mzstatic.com/x/100x100bb.jpg",
    }]})
}

fn deezer(title: &str, artist: &str, secs: f64) -> Value {
    json!({"data": [{
        "id": 5, "title": title, "duration": secs as i64, "artist": {"name": artist},
        "album": {"id": 6, "title": "pain"},
    }]})
}

fn song(title: &str, artist: Option<&str>, album: Option<&str>) -> NewTrack {
    NewTrack {
        source: "youtube".into(),
        source_id: Some("abcdefghijk".into()),
        source_url: Some(URL.into()),
        title: title.into(),
        artist: artist.map(str::to_string),
        album: album.map(str::to_string),
        duration: Some(142.0),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_year_becomes_the_full_date_only_after_a_yes_and_goes_back() {
    let s = setup(Fake {
        itunes: Some(apple("pain", "bleood", "pain", "2024-05-16", 142.0)),
        ..Default::default()
    });
    let id = add(&s.db, song("pain", Some("bleood"), Some("pain")));
    tracks::set_released(&s.db.conn(), id, Some("2024")).unwrap();

    let v = page(&s.m).await;
    assert_eq!(kinds(&v["items"][0]), ["date"]);
    assert_eq!(v["items"][0]["problems"][0]["detail"], "2024");
    assert_eq!(v["items"][0]["asked"], false);

    let p = find(&s.m, json!({})).await;
    assert_eq!((&p["done"], &p["total"]), (&json!(1), &json!(1)));
    let v = page(&s.m).await;
    let c = &v["items"][0]["choices"][0];
    assert_eq!(
        c["rows"],
        json!([{"field": "released", "current": "2024", "new": "2024-05-16", "same": false, "tick": true}]),
        "only what's wrong is offered"
    );
    assert_eq!(c["sources"], json!(["Apple Music"]));
    let date = || tracks::release_dates(&s.db.conn()).unwrap()[&id].clone();
    assert_eq!(date(), "2024", "nothing changes until the user says so");
    let (_, n) = call(&s.m, "GET", "/resolve/count", None).await;
    assert_eq!(n, json!({"songs": 1, "ready": 1}));

    let (st, out) = call(
        &s.m,
        "POST",
        &format!("/resolve/{id}/apply"),
        Some(json!({"choice": c["id"]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{out}");
    assert_eq!(date(), "2024-05-16");
    let v = page(&s.m).await;
    assert_eq!(v["items"], json!([]));
    assert_eq!(v["changed"][0]["rows"][0]["new"], "2024-05-16");

    let (st, _) = call(&s.m, "POST", &format!("/{id}/undo"), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(date(), "2024");
    // What was found still holds, so it needn't be looked up again.
    let v = page(&s.m).await;
    assert_eq!(v["items"][0]["choices"].as_array().unwrap().len(), 1);
    assert_eq!(v["changed"], json!([]));
}

#[tokio::test]
async fn a_match_that_is_not_plainly_the_song_is_never_offered() {
    // Another year, another length, another artist.
    for answer in [
        apple("pain", "bleood", "pain", "2025-03-01", 142.0),
        // January 1st in a shop only means the year.
        apple("pain", "bleood", "pain", "2024-01-01", 142.0),
        apple("pain", "bleood", "pain", "2024-05-16", 150.0),
        apple("pain", "someone else", "pain", "2024-05-16", 142.0),
        apple("pain (slowed)", "bleood", "pain", "2024-05-16", 142.0),
    ] {
        let s = setup(Fake {
            itunes: Some(answer.clone()),
            ..Default::default()
        });
        let id = add(&s.db, song("pain", Some("bleood"), Some("pain")));
        tracks::set_released(&s.db.conn(), id, Some("2024")).unwrap();
        find(&s.m, json!({})).await;
        let v = page(&s.m).await;
        assert_eq!(v["items"][0]["choices"], json!([]), "{answer}");
        assert_eq!(v["items"][0]["asked"], true);
    }
}

#[tokio::test]
async fn catalogs_that_agree_are_one_fix_and_ones_that_do_not_are_a_question() {
    let answers = |album: &str| Fake {
        itunes: Some(apple("pain", "bleood", album, "2024-05-16", 142.0)),
        deezer: Some(deezer("Pain", "bleood", 143.0)),
        deezer_album: Some(json!({
            "id": 6, "title": "pain", "record_type": "album", "release_date": "2024-05-16"
        })),
        ..Default::default()
    };
    let s = setup(answers("pain"));
    let id = add(&s.db, song("pain", Some("bleood"), None));
    find(&s.m, json!({})).await;
    let v = page(&s.m).await;
    let c = v["items"][0]["choices"].as_array().unwrap();
    assert_eq!(kinds(&v["items"][0]), ["album", "date"]);
    assert_eq!(c.len(), 1, "{c:?}");
    assert_eq!(c[0]["sources"], json!(["Apple Music", "Deezer"]));
    let fields: Vec<&str> = c[0]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["field"].as_str().unwrap())
        .collect();
    assert_eq!(
        fields,
        ["album", "released", "kind"],
        "nothing about its title"
    );

    // Apply all takes it, and one Undo takes them all back.
    let all = json!({"songs": [{"track_id": id, "choice": c[0]["id"]}]});
    let (st, out) = call(&s.m, "POST", "/resolve/apply", Some(all)).await;
    assert_eq!(st, StatusCode::OK, "{out}");
    assert_eq!(out["applied"], json!([id]));
    let album = |s: &Setup, id| tracks::get(&s.db.conn(), id).unwrap().unwrap().album;
    assert_eq!(album(&s, id).as_deref(), Some("pain"));
    let batch = out["batch"].as_str().unwrap();
    call(&s.m, "POST", &format!("/batch/{batch}/undo"), None).await;
    assert_eq!(album(&s, id), None);

    let s = setup(answers("pain (deluxe)"));
    let id = add(&s.db, song("pain", Some("bleood"), None));
    find(&s.m, json!({})).await;
    let v = page(&s.m).await;
    let c = v["items"][0]["choices"].as_array().unwrap();
    assert_eq!(c.len(), 2, "two albums: the user says which");
    let all = json!({"songs": [{"track_id": id, "choice": c[0]["id"]}]});
    let (_, out) = call(&s.m, "POST", "/resolve/apply", Some(all)).await;
    assert_eq!(out["applied"], json!([]), "never picked for the user");
}

#[tokio::test]
async fn a_reupload_gets_the_real_song_and_its_title_helps_without_a_catalog() {
    let s = setup(Fake {
        itunes: Some(apple("pain", "bleood", "pain", "2024-05-16", 141.0)),
        cover_exists: true,
        ..Default::default()
    });
    let id = add(
        &s.db,
        song(
            "bleood - pain (Official Audio)",
            Some("sad songs archive"),
            None,
        ),
    );
    tracks::set_released(&s.db.conn(), id, Some("2025-02-03")).unwrap();
    let v = page(&s.m).await;
    assert_eq!(kinds(&v["items"][0]), ["reupload", "album"]);
    let c = &v["items"][0]["choices"][0];
    assert_eq!(
        (&c["id"], &c["confirmed"]),
        (&json!("title"), &json!(false))
    );
    // Read from a title only: not something Apply all takes.
    let all = json!({"songs": [{"track_id": id, "choice": "title"}]});
    let (_, out) = call(&s.m, "POST", "/resolve/apply", Some(all)).await;
    assert_eq!(out["applied"], json!([]));

    find(&s.m, json!({})).await;
    let v = page(&s.m).await;
    let c = &v["items"][0]["choices"];
    assert_eq!(c.as_array().unwrap().len(), 1);
    let (st, out) = call(
        &s.m,
        "POST",
        &format!("/resolve/{id}/apply"),
        Some(json!({"choice": c[0]["id"]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{out}");
    let t = tracks::get(&s.db.conn(), id).unwrap().unwrap();
    assert_eq!(
        (t.title.as_str(), t.artist.as_deref()),
        ("pain", Some("bleood"))
    );
    assert_eq!(t.album.as_deref(), Some("pain"));
    assert_eq!(
        tracks::release_dates(&s.db.conn()).unwrap()[&id],
        "2024-05-16",
        "the song's date, not the reupload's"
    );
    assert_eq!(page(&s.m).await["items"], json!([]));
}

#[tokio::test]
async fn a_fix_found_for_other_details_no_longer_counts() {
    let s = setup(Fake {
        itunes: Some(apple("pain", "bleood", "pain", "2024-05-16", 142.0)),
        ..Default::default()
    });
    let id = add(&s.db, song("pain", Some("bleood"), None));
    find(&s.m, json!({})).await;
    let c = page(&s.m).await["items"][0]["choices"][0]["id"].clone();
    tracks::rename(&s.db.conn(), id, "pain ii", Some("bleood")).unwrap();
    let (st, _) = call(
        &s.m,
        "POST",
        &format!("/resolve/{id}/apply"),
        Some(json!({"choice": c})),
    )
    .await;
    assert_eq!(st, StatusCode::GONE);
    assert_eq!(page(&s.m).await["items"][0]["asked"], false);
}

#[tokio::test]
async fn fine_as_it_is_until_it_is_about_something_else() {
    let s = setup(Fake::default());
    let id = add(&s.db, song("pain", Some("bleood"), Some("pain")));
    tracks::set_released(&s.db.conn(), id, Some("2024")).unwrap();
    let kinds = json!({"kinds": ["date"]});
    let to = |what: &str| format!("/resolve/{id}/{what}");
    let (st, _) = call(&s.m, "POST", &to("dismiss"), Some(kinds.clone())).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let v = page(&s.m).await;
    assert_eq!(v["items"], json!([]));
    assert_eq!(v["dismissed"][0]["track_id"], id);
    tracks::set_released(&s.db.conn(), id, Some("2023")).unwrap();
    assert_eq!(page(&s.m).await["items"].as_array().unwrap().len(), 1);
    tracks::set_released(&s.db.conn(), id, Some("2024")).unwrap();
    assert_eq!(page(&s.m).await["items"], json!([]));
    call(&s.m, "POST", &to("show"), Some(kinds)).await;
    assert_eq!(page(&s.m).await["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_loose_soundcloud_single_misses_no_album_and_a_name_only_song_is_left_out() {
    let s = setup(Fake::default());
    let id = add(
        &s.db,
        NewTrack {
            source: "soundcloud".into(),
            source_url: Some("https://soundcloud.com/bleood/pain".into()),
            ..song("pain", Some("bleood"), None)
        },
    );
    tracks::set_released(&s.db.conn(), id, Some("2024-05-16")).unwrap();
    assert_eq!(
        kinds(&page(&s.m).await["items"][0]),
        ["album"],
        "not known yet"
    );
    tracks::set_release(&s.db.conn(), id, None).unwrap();
    assert_eq!(page(&s.m).await["items"], json!([]));
    add(
        &s.db,
        NewTrack {
            source: tracks::UNAVAILABLE.into(),
            title: "only a name".into(),
            ..Default::default()
        },
    );
    assert_eq!(page(&s.m).await["items"], json!([]));
}

#[tokio::test]
async fn a_removed_song_is_marked_and_the_mark_goes_when_it_is_back() {
    let fake = Fake::default();
    let (seen, closed) = (fake.seen.clone(), fake.closed.clone());
    let s = setup(fake);
    let id = add(&s.db, song("pain", Some("bleood"), Some("pain")));
    tracks::set_released(&s.db.conn(), id, Some("2024-05-16")).unwrap();
    let gone = || tracks::get(&s.db.conn(), id).unwrap().unwrap().source_gone;

    // No connection says nothing, and isn't kept as a look.
    assert!(watch::look(&s.m, id, URL).await.is_err());
    assert_eq!(track_sources::get(&s.db.conn(), id).unwrap(), None);

    // The site's short answer alone isn't proof...
    *seen.lock().unwrap() = Some(Seen::No);
    watch::look(&s.m, id, URL).await.unwrap();
    assert!(!gone());
    // ...nor is a country block or a bot check.
    for why in [
        "[youtube] abcdefghijk: Video unavailable. The uploader has not made this video available in your country",
        "[youtube] abcdefghijk: Sign in to confirm you’re not a bot",
    ] {
        *closed.lock().unwrap() = Some(why.into());
        watch::look(&s.m, id, URL).await.unwrap();
        assert!(!gone(), "{why}");
    }
    *closed.lock().unwrap() = Some(
        "[youtube] abcdefghijk: Video unavailable. This video has been removed by the uploader"
            .into(),
    );
    watch::look(&s.m, id, URL).await.unwrap();
    assert!(gone());
    let v = page(&s.m).await;
    assert_eq!(kinds(&v["items"][0]), ["gone"]);
    assert_eq!(v["items"][0]["gone_note"], "removed");

    *seen.lock().unwrap() = Some(Seen::Up {
        title: Some("pain".into()),
        author: Some("bleood - Topic".into()),
    });
    watch::look(&s.m, id, URL).await.unwrap();
    assert!(!gone(), "back up");
    assert_eq!(page(&s.m).await["items"], json!([]));
}

fn catalog_row(video: &str, title: &str, artist: &str, length: &str) -> Value {
    let artist_link = json!({"browseEndpoint": {"browseId": "x", "browseEndpointContextSupportedConfigs":
        {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ARTIST"}}}});
    json!({"musicResponsiveListItemRenderer": {
    "playlistItemData": {"videoId": video},
    "flexColumns": [
        {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": title}]}}},
        {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [
            {"text": artist, "navigationEndpoint": artist_link},
            {"text": " • "}, {"text": length}]}}},
    ]}})
}

#[tokio::test]
async fn a_removed_song_can_play_from_another_copy_and_go_back() {
    let fake = Fake {
        ytmusic: Some(json!({"contents": [
            catalog_row("abcdefghijk", "pain", "bleood", "2:22"),
            catalog_row("lmnopqrstuv", "pain", "bleood", "2:23"),
            catalog_row("aaaaaaaaaaa", "pain", "someone else", "2:22"),
        ]})),
        closed: std::sync::Arc::new(std::sync::Mutex::new(Some("x: Private video".into()))),
        ..Default::default()
    };
    *fake.seen.lock().unwrap() = Some(Seen::No);
    let s = setup(fake);
    let id = add(&s.db, song("pain", Some("bleood"), Some("pain")));
    tracks::set_released(&s.db.conn(), id, Some("2024-05-16")).unwrap();
    watch::look(&s.m, id, URL).await.unwrap();
    find(&s.m, json!({"track_ids": [id], "first": true})).await;
    let v = page(&s.m).await;
    let copies = v["items"][0]["copies"].as_array().unwrap();
    assert_eq!(copies.len(), 1, "not the removed one, not someone else's");

    let (st, out) = call(
        &s.m,
        "POST",
        &format!("/resolve/{id}/copy"),
        Some(json!({"choice": copies[0]["id"]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{out}");
    assert_eq!(
        out["track"]["id"], id,
        "the same song: plays and rating stay"
    );
    assert_eq!(out["track"]["source_id"], "lmnopqrstuv");
    assert_eq!(out["track"]["source_gone"], false);
    let v = page(&s.m).await;
    assert_eq!(v["items"], json!([]));
    assert_eq!(v["changed"][0]["what"], "copy");

    let (st, out) = call(&s.m, "POST", &format!("/resolve/{id}/copy/undo"), None).await;
    assert_eq!(st, StatusCode::OK, "{out}");
    assert_eq!(out["track"]["source_url"], URL);
    assert_eq!(out["track"]["source_gone"], true);
    let (st, _) = call(&s.m, "POST", &format!("/resolve/{id}/copy/undo"), None).await;
    assert_eq!(st, StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_source_that_renames_the_song_is_offered_never_taken() {
    let fake = Fake {
        page: Some(
            json!({"title": "pain ii (Official Audio)", "channel": "bleood", "duration": 142.0}),
        ),
        ..Default::default()
    };
    let seen = fake.seen.clone();
    let up = |t: &str| {
        Some(Seen::Up {
            title: Some(t.into()),
            author: Some("bleood".into()),
        })
    };
    *seen.lock().unwrap() = up("pain (Official Audio)");
    let s = setup(fake);
    let id = add(&s.db, song("pain", Some("bleood"), Some("pain")));
    tracks::set_released(&s.db.conn(), id, Some("2024-05-16")).unwrap();
    watch::look(&s.m, id, URL).await.unwrap();
    assert_eq!(
        page(&s.m).await["items"],
        json!([]),
        "the first look only notes it"
    );

    *seen.lock().unwrap() = up("pain ii (Official Audio)");
    watch::look(&s.m, id, URL).await.unwrap();
    let title = || tracks::get(&s.db.conn(), id).unwrap().unwrap().title;
    assert_eq!(title(), "pain");
    let v = page(&s.m).await;
    assert_eq!(kinds(&v["items"][0]), ["changed"]);
    assert_eq!(v["items"][0]["site"]["rows"][0]["new"], "pain ii");
    let (st, out) = call(
        &s.m,
        "POST",
        &format!("/resolve/{id}/apply"),
        Some(json!({"choice": "own"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{out}");
    assert_eq!(title(), "pain ii");
    watch::look(&s.m, id, URL).await.unwrap();
    assert_eq!(page(&s.m).await["items"], json!([]));

    // Words the song here doesn't show (more video words) aren't a change.
    *seen.lock().unwrap() = up("pain ii (Official Audio) [HD]");
    watch::look(&s.m, id, URL).await.unwrap();
    assert_eq!(page(&s.m).await["items"], json!([]));
}

#[tokio::test]
async fn a_library_file_is_never_written() {
    let s = setup(Fake {
        itunes: Some(apple("pain", "bleood", "pain", "2024-05-16", 2.0)),
        ..Default::default()
    });
    let path = s.dir.join("pain.wav");
    write_wav(&path);
    tag_file(&path, "pain", "bleood");
    let before = std::fs::read(&path).unwrap();
    let id = add(
        &s.db,
        NewTrack {
            source: "local".into(),
            title: "pain".into(),
            artist: Some("bleood".into()),
            file_path: Some(path.to_string_lossy().into()),
            duration: Some(2.0),
            ..Default::default()
        },
    );
    find(&s.m, json!({})).await;
    let c = page(&s.m).await["items"][0]["choices"][0]["id"].clone();
    let (st, _) = call(
        &s.m,
        "POST",
        &format!("/resolve/{id}/apply"),
        Some(json!({"choice": c})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let t = tracks::get(&s.db.conn(), id).unwrap().unwrap();
    assert_eq!(t.album.as_deref(), Some("pain"), "the app shows it");
    assert!(
        std::fs::read(&path).unwrap() == before,
        "the file is as it was"
    );
}

async fn take(m: &Metadata, id: i64, choice: &Value) {
    let (st, out) = call(
        m,
        "POST",
        &format!("/resolve/{id}/apply"),
        Some(json!({ "choice": choice })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{out}");
}

#[tokio::test]
async fn two_fixes_on_one_song_go_back_one_by_one() {
    let s = setup(Fake {
        itunes: Some(apple("pain", "bleood", "pain", "2024-05-16", 141.0)),
        ..Default::default()
    });
    let id = add(&s.db, song("bleood - pain", Some("archive"), None));
    let read = || {
        let t = tracks::get(&s.db.conn(), id).unwrap().unwrap();
        (t.title, t.artist.unwrap(), t.album)
    };
    let was = read();
    // Its title's names first, then the rest from a catalog.
    take(&s.m, id, &json!("title")).await;
    let named = read();
    assert_eq!(named, ("pain".into(), "bleood".into(), None));
    find(&s.m, json!({})).await;
    let c = page(&s.m).await["items"][0]["choices"][0]["id"].clone();
    let all = json!({"songs": [{"track_id": id, "choice": c}]});
    let (_, out) = call(&s.m, "POST", "/resolve/apply", Some(all)).await;
    assert_eq!(out["applied"], json!([id]));
    assert_eq!(read().2.as_deref(), Some("pain"));

    let undo = format!("/{id}/undo");
    assert_eq!(call(&s.m, "POST", &undo, None).await.0, StatusCode::OK);
    assert_eq!(read(), named);
    let v = page(&s.m).await;
    assert_eq!(
        v["changed"][0]["rows"][0]["new"], "pain",
        "the first can still be undone"
    );
    assert_eq!(call(&s.m, "POST", &undo, None).await.0, StatusCode::OK);
    assert_eq!(read(), was);
    assert_eq!(
        call(&s.m, "POST", &undo, None).await.0,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn undoing_a_batch_says_which_songs_changed_again_since() {
    let s = setup(Fake {
        itunes: Some(apple("pain", "bleood", "pain", "2024-05-16", 142.0)),
        ..Default::default()
    });
    let id = add(&s.db, song("pain", Some("bleood"), None));
    find(&s.m, json!({})).await;
    let c = page(&s.m).await["items"][0]["choices"][0]["id"].clone();
    let all = json!({"songs": [{"track_id": id, "choice": c}]});
    let (_, out) = call(&s.m, "POST", "/resolve/apply", Some(all)).await;
    let batch = format!("/batch/{}/undo", out["batch"].as_str().unwrap());
    // The user types another title on top.
    let typed = json!({"title": "Pain (demo)", "artist": "bleood", "album": "pain", "released": "2024-05-16"});
    let (st, out) = call(&s.m, "POST", &format!("/{id}/typed"), Some(typed)).await;
    assert!(st.is_success(), "{out}");
    let (_, out) = call(&s.m, "POST", &batch, None).await;
    assert_eq!(out, json!({"undone": 0, "changed_since": 1}));
    let (st, _) = call(&s.m, "POST", &format!("/{id}/undo"), None).await;
    assert_eq!(st, StatusCode::OK);
    let (_, out) = call(&s.m, "POST", &batch, None).await;
    assert_eq!(out, json!({"undone": 1, "changed_since": 0}));
}

#[tokio::test]
async fn a_song_with_one_detail_fixed_is_not_asked_about_again() {
    let s = setup(Fake {
        // The catalog knows the album, not the day.
        itunes: Some(apple("pain", "bleood", "pain", "2024-01-01", 142.0)),
        ..Default::default()
    });
    let id = add(&s.db, song("pain", Some("bleood"), None));
    tracks::set_released(&s.db.conn(), id, Some("2024")).unwrap();
    find(&s.m, json!({})).await;
    let c = page(&s.m).await["items"][0]["choices"][0]["id"].clone();
    take(&s.m, id, &c).await;
    let v = page(&s.m).await;
    assert_eq!(kinds(&v["items"][0]), ["date"]);
    assert_eq!(v["items"][0]["asked"], true);
    assert_eq!(v["items"][0]["choices"], json!([]));
}

#[tokio::test]
async fn a_busy_catalog_is_said_and_its_songs_are_tried_again() {
    let s = setup(Fake {
        mb_busy: true,
        ..Default::default()
    });
    add(&s.db, song("pain", Some("bleood"), None));
    let p = find(&s.m, json!({})).await;
    assert_eq!(
        p["error"],
        "Not every catalog answered for 1 song. Find fixes again later to try it."
    );
    assert_eq!(page(&s.m).await["items"][0]["asked"], false);
}

#[tokio::test]
async fn a_title_with_its_translation_on_its_own_album_is_fine() {
    let s = setup(Fake::default());
    let id = add(
        &s.db,
        song("蜃気楼 - Mirage", Some("Minuano"), Some("Butterfly Dream")),
    );
    tracks::set_released(&s.db.conn(), id, Some("2019-08-11")).unwrap();
    assert_eq!(page(&s.m).await["items"], json!([]));
}

#[tokio::test]
async fn names_read_from_titles_go_together_only_as_they_were_read() {
    let s = setup(Fake::default());
    let ids = ["bleood - pain", "m4ri - hollow", "zatru - drift"].map(|t| {
        let url = format!("https://www.youtube.com/watch?v={:x<11}", &t[..4]);
        let t = NewTrack {
            source_id: Some(url[url.len() - 11..].into()),
            source_url: Some(url),
            ..song(t, Some("archive"), None)
        };
        add(&s.db, t)
    });
    let one = |i: usize, title: &str, artist: &str| json!({"track_id": ids[i], "choice": "title", "read": {"title": title, "artists": [artist]}});
    // The last one isn't what the song offers.
    let all = json!({"songs": [one(0, "pain", "bleood"), one(1, "hollow", "m4ri"), one(2, "drift", "someone")]});
    let (st, out) = call(&s.m, "POST", "/resolve/apply", Some(all)).await;
    assert_eq!(st, StatusCode::OK, "{out}");
    let mut applied: Vec<i64> = serde_json::from_value(out["applied"].clone()).unwrap();
    applied.sort();
    assert_eq!(applied, ids[..2]);
    let names = |id: i64| {
        let t = tracks::get(&s.db.conn(), id).unwrap().unwrap();
        (t.title, t.artist.unwrap())
    };
    assert_eq!(names(ids[0]), ("pain".into(), "bleood".into()));
    assert_eq!(names(ids[2]), ("zatru - drift".into(), "archive".into()));
    let undo = format!("/batch/{}/undo", out["batch"].as_str().unwrap());
    let (_, out) = call(&s.m, "POST", &undo, None).await;
    assert_eq!(out, json!({"undone": 2, "changed_since": 0}));
    assert_eq!(names(ids[0]), ("bleood - pain".into(), "archive".into()));
    assert_eq!(names(ids[1]), ("m4ri - hollow".into(), "archive".into()));
}

/// A song that's been taken down, and nothing the catalogs are sure of.
fn taken_down(fake: Fake) -> (Setup, i64) {
    let s = setup(fake);
    let t = tracks::insert_or_get(&s.db.conn(), &song("pain", Some("bleood"), None))
        .unwrap()
        .0;
    track_sources::save(
        &s.db.conn(),
        t.id,
        &track_sources::Known {
            source_url: URL.into(),
            gone_since: Some("2026-12-01T00:00:00Z".into()),
            ..Default::default()
        },
    )
    .unwrap();
    (s, t.id)
}

fn found() -> Value {
    json!({"entries": [
        {"id": "zzzzzzzzzzz", "url": "https://www.youtube.com/watch?v=zzzzzzzzzzz",
         "title": "Bleood - Pain (Full Album)", "duration": 1642, "channel": "Necromuffin"},
        {"id": "yyyyyyyyyyy", "url": "https://www.youtube.com/watch?v=yyyyyyyyyyy",
         "title": "pain", "duration": 141, "channel": "bleood",
         "thumbnails": [{"url": "https://i.ytimg.com/vi/yyyyyyyyyyy/hq720.jpg"}]},
        // The one that's gone, and a link to somewhere else.
        {"id": "abcdefghijk", "url": URL, "title": "pain", "duration": 142},
        {"id": "x", "url": "https://example.com/pain", "title": "pain"}
    ]})
}

#[tokio::test]
async fn another_copy_can_be_searched_for_and_is_only_taken_when_picked() {
    let fake = Fake {
        listing: Some(found()),
        ..Default::default()
    };
    let asked = fake.asked.clone();
    let (s, id) = taken_down(fake);
    let path = format!("/resolve/{id}/search");
    let (st, v) = call(&s.m, "POST", &path, Some(json!({}))).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["query"], "bleood pain");
    let results = v["results"].as_array().unwrap();
    // The nearest length first; the dead link and the other site left out.
    // (The fake gives SoundCloud nothing: these rows have no page link.)
    let titles: Vec<&str> = results
        .iter()
        .map(|r| r["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["pain", "Bleood - Pain (Full Album)"]);
    let asked = asked.lock().unwrap().join("\n");
    assert!(asked.contains("listing ytsearch5:bleood pain"), "{asked}");
    assert!(asked.contains("listing scsearch5:bleood pain"), "{asked}");
    // Nothing moved by searching.
    let t = tracks::get(&s.db.conn(), id).unwrap().unwrap();
    assert_eq!(t.source_url.as_deref(), Some(URL));

    let pick = json!({"lookup_id": v["lookup_id"], "candidate": results[0]["id"]});
    let (st, v) = call(&s.m, "POST", &format!("/resolve/{id}/pick"), Some(pick)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let t = tracks::get(&s.db.conn(), id).unwrap().unwrap();
    assert_eq!(t.source_id.as_deref(), Some("yyyyyyyyyyy"));
    assert_eq!((t.id, t.title.as_str()), (id, "pain"));
    assert!(!t.source_gone);
    let changed = page(&s.m).await["changed"].clone();
    assert_eq!(changed[0]["what"], "copy");

    let (st, _) = call(&s.m, "POST", &format!("/resolve/{id}/copy/undo"), None).await;
    assert_eq!(st, StatusCode::OK);
    let t = tracks::get(&s.db.conn(), id).unwrap().unwrap();
    assert_eq!(t.source_url.as_deref(), Some(URL));
    assert!(t.source_gone, "it's still gone there");
}

#[tokio::test]
async fn a_pasted_link_is_shown_before_its_used_and_bad_ones_are_refused() {
    let (s, id) = taken_down(Fake {
        page: Some(json!({"title": "pain", "channel": "bleood", "duration": 140})),
        ..Default::default()
    });
    let path = format!("/resolve/{id}/search");
    let link = "https://soundcloud.com/bleood/pain?si=abc";
    let (st, v) = call(&s.m, "POST", &path, Some(json!({"query": link}))).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(
        v["results"][0]["link"],
        "https://soundcloud.com/bleood/pain"
    );
    assert_eq!(v["results"][0]["source_label"], "SoundCloud");

    for bad in ["https://example.com/pain", "   "] {
        let (st, v) = call(&s.m, "POST", &path, Some(json!({"query": bad}))).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{bad}: {v}");
    }
    let (st, _) = call(
        &s.m,
        "POST",
        &format!("/resolve/{id}/pick"),
        Some(json!({"lookup_id": 999, "candidate": "link"})),
    )
    .await;
    assert_eq!(st, StatusCode::GONE);

    // Back online: there's nothing to replace.
    track_sources::save(
        &s.db.conn(),
        id,
        &track_sources::Known {
            source_url: URL.into(),
            ..Default::default()
        },
    )
    .unwrap();
    let (st, v) = call(&s.m, "POST", &path, Some(json!({}))).await;
    assert_eq!(st, StatusCode::CONFLICT, "{v}");
}
