//! Look up metadata end to end, with the sites answered from saved files.

mod common;

use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use common::*;
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{files, tags};
use serde_json::{json, Value};

#[tokio::test]
async fn a_streaming_song_is_looked_up_picked_and_undone() {
    let s = setup(Fake {
        page: Some(
            json!({"title": "i am impossible (Official Video)", "channel": "Lucy Bedroque", "upload_date": "20240302", "duration": 142.5, "thumbnail": "https://i.ytimg.com/vi/abcdefghijk/maxresdefault.jpg"}),
        ),
        recordings: Some(fixture("mb_recordings.json")),
        cover_exists: true,
        ..Default::default()
    });
    let id = streaming(&s.db);

    let (st, v) = call(&s.m, "GET", &format!("/{id}/lookup"), None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let cands = v["candidates"].as_array().unwrap();
    assert_eq!(
        cands[0]["candidate"]["source"], "own",
        "the song's own page comes first"
    );
    assert_eq!(cands[0]["candidate"]["released_note"], "upload date");
    // The official single fits (title, artist, length) and comes before the rest.
    assert_eq!(cands[1]["candidate"]["kind"], "single");
    assert_eq!(cands[1]["fit"]["good"], true);
    assert_eq!(v["file"], "none");
    assert!(v["picked"].is_null());

    let single = &cands[1];
    let fields = ticked(single);
    assert!(fields.contains(&"title".to_string()), "Official Video goes");
    assert!(fields.contains(&"album".to_string()));
    assert!(fields.contains(&"cover".to_string()));
    assert!(!fields.contains(&"artist".to_string()), "already the same");

    let (st, out) = call(
        &s.m,
        "POST",
        &format!("/{id}/apply"),
        Some(json!({"lookup_id": v["lookup_id"], "candidate": single["candidate"]["id"], "fields": fields})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{out}");
    let t = tracks::get(&s.db.conn(), id).unwrap().unwrap();
    assert_eq!(t.title, "i am impossible");
    assert_eq!(t.album.as_deref(), Some("i am impossible"));
    assert_eq!(t.release_kind.as_deref(), Some("single"));
    assert_eq!(
        tracks::release_dates(&s.db.conn()).unwrap()[&id],
        "2024-03-01"
    );
    assert!(tracks::chosen(&s.db.conn(), id)
        .unwrap()
        .cover_url
        .unwrap()
        .contains("coverartarchive"));
    // The background release lookup leaves a taken date alone.
    assert!(!tracks::fill_released(&s.db.conn(), id, "2024-03-05").unwrap());

    // Remembered.
    let (_, again) = call(&s.m, "GET", &format!("/{id}/lookup"), None).await;
    assert_eq!(again["picked"]["source_label"], "MusicBrainz");
    assert_eq!(again["picked"]["can_undo"], true);

    let (st, _) = call(&s.m, "POST", &format!("/{id}/undo"), None).await;
    assert_eq!(st, StatusCode::OK);
    let t = tracks::get(&s.db.conn(), id).unwrap().unwrap();
    assert_eq!(t.title, "i am impossible (Official Video)");
    assert_eq!(t.album, None);
    assert_eq!(t.release_kind, None);
    assert_eq!(
        tracks::chosen(&s.db.conn(), id).unwrap(),
        Default::default()
    );
    assert!(!tracks::release_dates(&s.db.conn())
        .unwrap()
        .contains_key(&id));
}

#[tokio::test]
async fn undo_refuses_when_the_song_changed_since() {
    let s = setup(Fake {
        recordings: Some(fixture("mb_recordings.json")),
        ..Default::default()
    });
    let id = streaming(&s.db);
    let (_, v) = call(&s.m, "GET", &format!("/{id}/lookup"), None).await;
    // The site didn't answer: said, not hidden.
    assert!(v["problems"][0].as_str().unwrap().contains("didn't answer"));
    let c = &v["candidates"][0];
    let (st, _) = call(
        &s.m,
        "POST",
        &format!("/{id}/apply"),
        Some(json!({"lookup_id": v["lookup_id"], "candidate": c["candidate"]["id"], "fields": ["title"]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    tracks::rename(&s.db.conn(), id, "edited by hand", Some("Lucy Bedroque")).unwrap();
    let (st, e) = call(&s.m, "POST", &format!("/{id}/undo"), None).await;
    assert_eq!(st, StatusCode::CONFLICT, "{e}");
    assert_eq!(
        tracks::get(&s.db.conn(), id).unwrap().unwrap().title,
        "edited by hand"
    );
}

#[tokio::test]
async fn a_missing_cover_is_not_taken() {
    let s = setup(Fake {
        recordings: Some(fixture("mb_recordings.json")),
        cover_exists: false,
        ..Default::default()
    });
    let id = streaming(&s.db);
    let (_, v) = call(&s.m, "GET", &format!("/{id}/lookup"), None).await;
    let c = &v["candidates"][0];
    let (st, out) = call(
        &s.m,
        "POST",
        &format!("/{id}/apply"),
        Some(json!({"lookup_id": v["lookup_id"], "candidate": c["candidate"]["id"], "fields": ["album", "cover"]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(out["note"].as_str().unwrap().contains("no cover"));
    assert_eq!(tracks::chosen(&s.db.conn(), id).unwrap().cover_url, None);
}

#[tokio::test]
async fn none_of_these_is_remembered_and_changes_nothing() {
    let s = setup(Fake::default());
    let id = streaming(&s.db);
    let (st, _) = call(&s.m, "POST", &format!("/{id}/none"), None).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let (_, v) = call(&s.m, "GET", &format!("/{id}/lookup"), None).await;
    assert_eq!(v["picked"]["state"], "none");
    assert_eq!(
        tracks::get(&s.db.conn(), id).unwrap().unwrap().title,
        "i am impossible (Official Video)"
    );
}

#[tokio::test]
async fn a_download_gets_its_file_written_and_put_back() {
    let s = setup(Fake {
        recordings: Some(fixture("mb_recordings.json")),
        cover_exists: true,
        ..Default::default()
    });
    let file = s.dir.join("song.wav");
    write_wav(&file);
    tag_file(&file, "i am impossible (Official Video)", "Lucy Bedroque");
    files::record_made(&s.db.conn(), &file).unwrap();
    let id = add(
        &s.db,
        NewTrack {
            source: "youtube".into(),
            source_id: Some("abcdefghijk".into()),
            source_url: Some("https://www.youtube.com/watch?v=abcdefghijk".into()),
            title: "i am impossible (Official Video)".into(),
            artist: Some("Lucy Bedroque".into()),
            duration: Some(142.0),
            file_path: Some(file.display().to_string()),
            raw_metadata: Some("{}".into()),
            ..Default::default()
        },
    );
    let (_, v) = call(&s.m, "GET", &format!("/{id}/lookup"), None).await;
    assert_eq!(v["file"], "written");
    let single = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["candidate"]["kind"] == "single")
        .unwrap();
    let (st, _) = call(
        &s.m,
        "POST",
        &format!("/{id}/apply"),
        Some(json!({"lookup_id": v["lookup_id"], "candidate": single["candidate"]["id"], "fields": ["title", "album", "released"]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let info = tags::read(&file).unwrap();
    assert_eq!(info.title.as_deref(), Some("i am impossible"));
    assert_eq!(info.album.as_deref(), Some("i am impossible"));
    assert_eq!(info.released.as_deref(), Some("2024-03-01"));
    assert_eq!(
        info.artist.as_deref(),
        Some("Lucy Bedroque"),
        "the artist stays"
    );

    let (st, _) = call(&s.m, "POST", &format!("/{id}/undo"), None).await;
    assert_eq!(st, StatusCode::OK);
    let info = tags::read(&file).unwrap();
    assert_eq!(
        info.title.as_deref(),
        Some("i am impossible (Official Video)")
    );
    assert_eq!(info.album, None);
    assert_eq!(info.released, None);
}

#[tokio::test]
async fn a_library_file_is_never_written() {
    let s = setup(Fake {
        recordings: Some(fixture("mb_recordings.json")),
        ..Default::default()
    });
    let file = s.dir.join("theirs.wav");
    write_wav(&file);
    tag_file(&file, "i am impossible", "Lucy Bedroque");
    let before = std::fs::read(&file).unwrap();
    let id = add(
        &s.db,
        NewTrack {
            source: "local".into(),
            title: "i am impossible".into(),
            artist: Some("Lucy Bedroque".into()),
            duration: Some(142.0),
            file_path: Some(file.display().to_string()),
            ..Default::default()
        },
    );
    let (_, v) = call(&s.m, "GET", &format!("/{id}/lookup"), None).await;
    assert_eq!(v["file"], "left_alone");
    assert_eq!(v["candidates"][0]["candidate"]["source_label"], "Your file");
    let single = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["candidate"]["kind"] == "single")
        .unwrap();
    let (st, _) = call(
        &s.m,
        "POST",
        &format!("/{id}/apply"),
        Some(json!({"lookup_id": v["lookup_id"], "candidate": single["candidate"]["id"], "fields": ["album", "released"]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "the file is untouched"
    );
    assert_eq!(
        tracks::get(&s.db.conn(), id)
            .unwrap()
            .unwrap()
            .album
            .as_deref(),
        Some("i am impossible")
    );
}

#[tokio::test]
async fn a_release_is_used_for_the_whole_album_and_undone_together() {
    let s = setup(Fake {
        recordings: Some(json!({"recordings": [{
            "id": "33333333-3333-3333-3333-333333333333", "title": "syxx illusions", "length": 131000,
            "artist-credit": [{"name": "Lucy Bedroque", "artist": {"name": "Lucy Bedroque"}}],
            "releases": [{"id": "dddddddd-dddd-dddd-dddd-dddddddddddd", "title": "syxx illusions", "status": "Official",
                "date": "2024-08-02", "release-group": {"primary-type": "EP"},
                "media": [{"track": [{"number": "1", "title": "syxx illusions"}]}]}]
        }]})),
        release: Some(fixture("mb_release.json")),
        cover_exists: true,
        ..Default::default()
    });
    let song = |title: &str, d: f64, sid: &str| NewTrack {
        source: "soundcloud".into(),
        source_id: Some(sid.into()),
        title: title.into(),
        artist: Some("Lucy Bedroque".into()),
        album: Some("syxx illusions".into()),
        duration: Some(d),
        ..Default::default()
    };
    let a = add(&s.db, song("syxx illusions", 131.2, "1"));
    let b = add(&s.db, song("warning 1313", 99.4, "2"));
    let c = add(&s.db, song("bonus", 50.0, "3"));

    let (_, v) = call(&s.m, "GET", &format!("/{a}/lookup"), None).await;
    assert_eq!(v["album_songs"], 3, "the songs on its album in the library");
    let ep = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["candidate"]["kind"] == "ep")
        .unwrap();
    let (st, plan) = call(
        &s.m,
        "POST",
        "/album/plan",
        Some(json!({"lookup_id": v["lookup_id"], "candidate": ep["candidate"]["id"]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{plan}");
    assert_eq!(plan["pairs"].as_array().unwrap().len(), 2);
    assert_eq!(plan["songs_left"][0]["title"], "bonus");
    assert_eq!(plan["tracks_left"][0]["title"], "à la mode");
    let songs: Vec<Value> = plan["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| json!({"track_id": p["track_id"], "fields": ticked(p)}))
        .collect();
    let (st, out) = call(
        &s.m,
        "POST",
        "/album/apply",
        Some(json!({"plan_id": plan["plan_id"], "songs": songs})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{out}");
    assert_eq!(out["applied"], 2);
    for id in [a, b] {
        assert_eq!(
            tracks::get(&s.db.conn(), id)
                .unwrap()
                .unwrap()
                .release_kind
                .as_deref(),
            Some("ep")
        );
    }
    assert_eq!(
        tracks::get(&s.db.conn(), c).unwrap().unwrap().release_kind,
        None,
        "unpaired songs stay"
    );
    assert_eq!(
        tracks::get(&s.db.conn(), b)
            .unwrap()
            .unwrap()
            .artist
            .as_deref(),
        Some("Lucy Bedroque"),
        "artists aren't ticked on the album step"
    );

    let batch = out["batch"].as_str().unwrap();
    let (st, u) = call(&s.m, "POST", &format!("/batch/{batch}/undo"), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(u["undone"], 2);
    assert_eq!(
        tracks::get(&s.db.conn(), a).unwrap().unwrap().release_kind,
        None
    );
}

#[tokio::test]
async fn an_expired_lookup_and_unknown_fields_are_refused() {
    let s = setup(Fake::default());
    let id = streaming(&s.db);
    let (st, _) = call(
        &s.m,
        "POST",
        &format!("/{id}/apply"),
        Some(json!({"lookup_id": 999, "candidate": "own", "fields": ["title"]})),
    )
    .await;
    assert_eq!(st, StatusCode::GONE);
    let (st, _) = call(
        &s.m,
        "POST",
        &format!("/{id}/apply"),
        Some(json!({"lookup_id": 1, "candidate": "own", "fields": ["path"]})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn apple_music_and_deezer_are_asked_too_and_deezer_albums_work_for_the_album_step() {
    let s = setup(Fake {
        itunes: Some(fixture("itunes_search.json")),
        deezer: Some(fixture("deezer_search.json")),
        deezer_album: Some(fixture("deezer_album.json")),
        cover_exists: true,
        ..Default::default()
    });
    let song = |title: &str, d: f64, sid: &str| NewTrack {
        source: "soundcloud".into(),
        source_id: Some(sid.into()),
        title: title.into(),
        artist: Some("Lucy Bedroque".into()),
        album: Some("syxx illusions".into()),
        duration: Some(d),
        ..Default::default()
    };
    let a = add(&s.db, song("warning 1313", 99.0, "1"));
    let b = add(&s.db, song("syxx illusions", 131.0, "2"));
    let (st, v) = call(&s.m, "GET", &format!("/{a}/lookup"), None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let labels: Vec<&str> = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["candidate"]["source_label"].as_str().unwrap())
        .collect();
    assert!(labels.contains(&"Apple Music"));
    let dz = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["candidate"]["source"] == "deezer")
        .unwrap();
    assert_eq!(
        dz["candidate"]["released"], "2024-08-02",
        "read from its album page"
    );
    assert_eq!(dz["candidate"]["kind"], "ep");
    assert_eq!(dz["fit"]["good"], true);

    let (st, plan) = call(
        &s.m,
        "POST",
        "/album/plan",
        Some(json!({"lookup_id": v["lookup_id"], "candidate": dz["candidate"]["id"]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{plan}");
    let paired: Vec<i64> = plan["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["track_id"].as_i64().unwrap())
        .collect();
    assert_eq!(paired.len(), 2);
    assert!(paired.contains(&a) && paired.contains(&b));
    assert_eq!(plan["tracks_left"][0]["title"], "à la mode");
}

/// A cover with some structure, as PNG or JPEG bytes.
fn cover_art(size: u32, flip: bool, fmt: image::ImageFormat) -> Vec<u8> {
    let img = image::RgbImage::from_fn(size, size, |x, y| {
        let (fx, fy) = (x as f32 / size as f32, y as f32 / size as f32);
        let band = (((fx + fy) * 4.0) as u32 % 2) as u8;
        let v = if fx > 0.6 && fy < 0.4 {
            230
        } else {
            40 + band * 120
        };
        let v = if flip { 255 - v } else { v };
        image::Rgb([v, v / 2, 255 - v])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, fmt)
        .unwrap();
    out.into_inner()
}

#[tokio::test]
async fn a_cover_that_is_the_songs_own_is_marked_same() {
    let s = setup(Fake {
        recordings: Some(fixture("mb_recordings.json")),
        cover_exists: true,
        pictures: vec![
            (
                "img.example/mine".into(),
                cover_art(600, false, image::ImageFormat::Png),
            ),
            (
                "coverartarchive.org".into(),
                cover_art(250, false, image::ImageFormat::Jpeg),
            ),
            (
                "i.ytimg.com".into(),
                cover_art(300, true, image::ImageFormat::Png),
            ),
        ],
        page: Some(
            json!({"title": "i am impossible (Official Video)", "channel": "Lucy Bedroque", "duration": 142.5, "thumbnail": "https://i.ytimg.com/vi/abcdefghijk/maxresdefault.jpg"}),
        ),
        ..Default::default()
    });
    let id = streaming(&s.db);
    s.db.conn()
        .execute(
            "UPDATE tracks SET cover_url = 'https://img.example/mine.jpg' WHERE id = ?1",
            [id],
        )
        .unwrap();
    let (st, v) = call(&s.m, "GET", &format!("/{id}/lookup"), None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let cover_row = |c: &Value| {
        c["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["field"] == "cover")
            .cloned()
    };
    let cands = v["candidates"].as_array().unwrap();
    let mb: Vec<&Value> = cands
        .iter()
        .filter(|c| c["candidate"]["source"] == "musicbrainz")
        .collect();
    let mb_covers: Vec<Value> = mb.iter().filter_map(|c| cover_row(c)).collect();
    assert!(
        !mb_covers.is_empty(),
        "a MusicBrainz release offers its cover"
    );
    for r in mb_covers {
        assert_eq!(r["same"], true, "{r}");
        assert_eq!(r["tick"], false);
    }
    let own = cands
        .iter()
        .find(|c| c["candidate"]["source"] == "own")
        .unwrap();
    if let Some(r) = cover_row(own) {
        assert_eq!(r["same"], false, "a different picture stays a change: {r}");
    }
}

#[tokio::test]
async fn a_search_uses_the_owners_words_and_still_fits_against_the_song() {
    let asked_log = Arc::new(Mutex::new(Vec::new()));
    let s = setup(Fake {
        recordings: Some(fixture("mb_recordings.json")),
        asked: asked_log.clone(),
        ..Default::default()
    });
    let file = s.dir.join("demo.wav");
    write_wav(&file);
    let id = add(
        &s.db,
        NewTrack {
            source: "local".into(),
            title: "demo 3 final".into(),
            file_path: Some(file.display().to_string()),
            ..Default::default()
        },
    );
    let (st, v) = call(
        &s.m,
        "GET",
        &format!("/{id}/lookup?title=i%20am%20impossible"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let asked = asked_log.lock().unwrap().clone();
    assert!(
        asked.iter().any(|a| a.starts_with("mb recording")
            && a.contains("recording:\"i am impossible\"")
            && !a.contains("artist:")
            && !a.contains("dur:")),
        "title alone: {asked:?}"
    );
    let mb = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["candidate"]["source"] == "musicbrainz")
        .expect("found by the typed title");
    assert_eq!(
        mb["fit"]["title"], "other",
        "fit compares with the song as it is"
    );

    let (st, _) = call(
        &s.m,
        "GET",
        &format!("/{id}/lookup?title={}", "x".repeat(400)),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn typed_details_are_applied_and_undone() {
    let s = setup(Fake::default());
    let file = s.dir.join("mine.wav");
    write_wav(&file);
    let before = std::fs::read(&file).unwrap();
    let id = add(
        &s.db,
        NewTrack {
            source: "local".into(),
            title: "demo 3 final".into(),
            file_path: Some(file.display().to_string()),
            ..Default::default()
        },
    );
    let (st, v) = call(
        &s.m,
        "POST",
        &format!("/{id}/typed"),
        Some(json!({"released": "May 2024"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");

    let (st, v) = call(
        &s.m,
        "POST",
        &format!("/{id}/typed"),
        Some(json!({"title": "night drive", "artist": "me, a friend", "album": "tapes", "kind": "ep", "released": "2024-05", "cover": null})),
    )
    .await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "unknown boxes are refused: {v}"
    );

    let (st, v) = call(
        &s.m,
        "POST",
        &format!("/{id}/typed"),
        Some(json!({"title": "night drive", "artist": "me, a friend", "album": "tapes", "kind": "ep", "released": "2024-05"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let t = tracks::get(&s.db.conn(), id).unwrap().unwrap();
    assert_eq!(t.title, "night drive");
    assert_eq!(t.artist.as_deref(), Some("me, a friend"));
    assert_eq!(t.album.as_deref(), Some("tapes"));
    assert_eq!(t.release_kind.as_deref(), Some("ep"));
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "a scanned file is untouched"
    );

    let (_, v) = call(&s.m, "GET", &format!("/{id}/lookup"), None).await;
    assert_eq!(v["picked"]["source_label"], "Edited by you");
    assert_eq!(v["picked"]["can_undo"], true);

    let (st, _) = call(&s.m, "POST", &format!("/{id}/undo"), None).await;
    assert!(st.is_success());
    let t = tracks::get(&s.db.conn(), id).unwrap().unwrap();
    assert_eq!(t.title, "demo 3 final");
    assert_eq!(t.artist, None);
    assert_eq!(t.album, None);
}

#[tokio::test]
async fn a_streaming_song_is_overridden_and_gets_its_site_details_back() {
    let s = setup(Fake {
        page: Some(
            json!({"title": "i am impossible (Official Video)", "channel": "Lucy Bedroque", "upload_date": "20240302", "duration": 142.5}),
        ),
        ..Default::default()
    });
    let id = streaming(&s.db);
    let (st, v) = call(
        &s.m,
        "POST",
        &format!("/{id}/typed"),
        Some(json!({"title": "i am impossible", "album": "pain"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let t = tracks::get(&s.db.conn(), id).unwrap().unwrap();
    assert_eq!(t.title, "i am impossible");
    assert_eq!(t.album.as_deref(), Some("pain"));

    // The site's own details are still there to take back.
    let (_, v) = call(&s.m, "GET", &format!("/{id}/lookup"), None).await;
    assert_eq!(v["picked"]["source_label"], "Edited by you");
    let own = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["candidate"]["source"] == "own")
        .expect("the site's own details");
    assert_eq!(
        own["candidate"]["title"],
        "i am impossible (Official Video)"
    );
    let (st, v) = call(
        &s.m,
        "POST",
        &format!("/{id}/apply"),
        Some(json!({"lookup_id": v["lookup_id"], "candidate": "own", "fields": ["title"]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let t = tracks::get(&s.db.conn(), id).unwrap().unwrap();
    assert_eq!(t.title, "i am impossible (Official Video)");
}

#[tokio::test]
async fn youtube_music_is_asked_and_its_release_date_read_but_only_on_search() {
    let asked_log = Arc::new(Mutex::new(Vec::new()));
    let s = setup(Fake {
        page: Some(
            json!({"track": "Mantras", "artists": ["diegointhedark"], "album": "Mantras", "release_date": "20260601", "duration": 134.0}),
        ),
        ytmusic: Some(json!({"contents": [{"musicResponsiveListItemRenderer": {
        "playlistItemData": {"videoId": "abcdefghijk"},
        "flexColumns": [
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Mantras"}]}}},
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [
                {"text": "diegointhedark", "navigationEndpoint": {"browseEndpoint": {"browseId": "UCx", "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ARTIST"}}}}},
                {"text": " • "},
                {"text": "2:14"}
            ]}}}
        ]}}]})),
        asked: asked_log.clone(),
        ..Default::default()
    });
    let id = add(
        &s.db,
        NewTrack {
            source: "soundcloud".into(),
            source_id: Some("1".into()),
            source_url: Some("https://soundcloud.com/diegointhedark/mantras".into()),
            title: "1 🙞 Mantras ༺iทƬ૨ѳ ✧ Prod me".into(),
            artist: Some("diegointhedark".into()),
            duration: Some(134.0),
            ..Default::default()
        },
    );
    // Opening asks no site.
    let (st, v) = call(&s.m, "GET", &format!("/{id}/lookup?ask=false"), None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["asked"], false);
    assert!(
        asked_log.lock().unwrap().is_empty(),
        "{:?}",
        asked_log.lock().unwrap()
    );

    let (_, v) = call(
        &s.m,
        "GET",
        &format!("/{id}/lookup?title=mantras&artist=diegointhedark"),
        None,
    )
    .await;
    assert!(asked_log
        .lock()
        .unwrap()
        .iter()
        .any(|a| a == "ytm mantras diegointhedark"));
    let ytm = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["candidate"]["source"] == "youtube_music")
        .expect("a YouTube Music match");
    assert_eq!(
        ytm["candidate"]["released"], "2026-06-01",
        "read from its page"
    );
    assert_eq!(ytm["candidate"]["album"], "Mantras");
}

#[tokio::test]
async fn an_album_is_searched_by_its_name_and_a_release_paired() {
    let asked_log = Arc::new(Mutex::new(Vec::new()));
    let s = setup(Fake {
        ytmusic: Some(json!({"contents": [{"musicResponsiveListItemRenderer": {
        "navigationEndpoint": {"browseEndpoint": {"browseId": "MPREb_pain1"}},
        "flexColumns": [
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "pain"}]}}},
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "EP"}, {"text": " • "}, {"text": "bleood"}, {"text": " • "}, {"text": "2025"}]}}}
        ]}}]})),
        listing: Some(json!({"entries": [
            {"title": "hurt", "duration": 120.0},
            {"title": "pain", "duration": 150.0}
        ]})),
        asked: asked_log.clone(),
        ..Default::default()
    });
    let song = |title: &str, d: f64, sid: &str| NewTrack {
        source: "soundcloud".into(),
        source_id: Some(sid.into()),
        title: title.into(),
        artist: Some("bleood".into()),
        album: Some("pain".into()),
        duration: Some(d),
        ..Default::default()
    };
    let a = add(&s.db, song("hurt", 121.0, "1"));
    let b = add(&s.db, song("pain", 150.0, "2"));
    let (st, v) = call(
        &s.m,
        "GET",
        &format!("/{a}/lookup?album=pain&artist=bleood"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["releases"], true);
    let asked = asked_log.lock().unwrap().clone();
    assert!(
        asked
            .iter()
            .any(|x| x.starts_with("mb release")
                && x.contains("release:\"pain\" AND artist:\"bleood\"")),
        "{asked:?}"
    );
    assert!(
        asked.iter().any(|x| x.contains("search/album")),
        "{asked:?}"
    );
    let r = &v["candidates"][0];
    assert_eq!(r["candidate"]["source"], "youtube_music");
    assert_eq!(r["fit"]["title"], "same", "compared with the song's album");
    let (st, plan) = call(
        &s.m,
        "POST",
        "/album/plan",
        Some(json!({"lookup_id": v["lookup_id"], "candidate": r["candidate"]["id"], "track_ids": [a, b]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{plan}");
    assert_eq!(plan["pairs"].as_array().unwrap().len(), 2, "{plan}");
}
