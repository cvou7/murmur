//! Find duplicates next to the modules whose data a merge moves: ratings,
//! plays, playlists and Listen later keep what the user put in them.

mod common;

use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur::{build_router, App};
use murmur_core::module::BoxFuture;
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{files, privacy, Config, CoreContext, Database, Module};
use murmur_duplicates::{video, Duplicates};
use murmur_playback::PlaybackConfig;
use serde_json::{json, Value};
use tower::ServiceExt;

/// YouTube Music, answering from here.
struct Site;

fn artist() -> Value {
    json!({ "text": "Otuka", "navigationEndpoint": { "browseEndpoint": {
        "browseId": "UCotuka", "pageType": "MUSIC_PAGE_TYPE_ARTIST" } } })
}

fn entry(id: &str, title: &str, kind: &str, line: Value) -> Value {
    json!({ "playlistPanelVideoRenderer": {
        "videoId": id,
        "title": { "runs": [{ "text": title }] },
        "longBylineText": { "runs": line },
        "lengthText": { "runs": [{ "text": "3:20" }] },
        "navigationEndpoint": { "watchEndpoint": { "watchEndpointMusicSupportedConfigs": {
            "watchEndpointMusicConfig": { "musicVideoType": kind } } } },
    }})
}

impl video::Site for Site {
    fn player(&self, id: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move {
            let views = json!([artist(), { "text": " • " }, { "text": "9K views" }]);
            let e = match id.as_str() {
                "vvvvvvvvvvv" => entry(&id, "Moon", "MUSIC_VIDEO_TYPE_OMV", views),
                _ => entry(&id, "A song", "MUSIC_VIDEO_TYPE_ATV", json!([])),
            };
            Ok(json!({ "contents": [e] }))
        })
    }
    fn search(&self, _: String, _: Option<&'static str>) -> BoxFuture<'_, anyhow::Result<Value>> {
        let column = |runs: Value| json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": runs } } });
        let row = json!({ "musicResponsiveListItemRenderer": {
            "playlistItemData": { "videoId": "sssssssssss" },
            "flexColumns": [
                column(json!([{ "text": "Moon" }])),
                column(json!([artist(), { "text": " • " }, { "text": "3:18" }])),
            ],
        }});
        Box::pin(async move { Ok(json!({ "contents": [row] })) })
    }
}

/// A Recycle Bin in a map, that refuses files named "stuck".
#[derive(Default)]
struct TestBin(std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, Vec<u8>>>);

impl files::Bin for TestBin {
    fn recycle(&self, p: &Path) -> Result<(), String> {
        if p.file_name().is_some_and(|n| n == "stuck.opus") {
            return Err("it's in use".into());
        }
        let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
        std::fs::remove_file(p).map_err(|e| e.to_string())?;
        self.0.lock().unwrap().insert(p.into(), bytes);
        Ok(())
    }
    fn put_back(&self, p: &Path) -> Result<bool, String> {
        match self.0.lock().unwrap().remove(p) {
            Some(b) => std::fs::write(p, b)
                .map(|()| true)
                .map_err(|e| e.to_string()),
            None => Ok(false),
        }
    }
}

struct Api {
    r: axum::Router,
    db: Arc<Database>,
    bin: Arc<TestBin>,
}

impl Api {
    async fn new() -> Api {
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
        let none = PlaybackConfig {
            mpv: "/not/here/mpv".into(),
            yt_dlp: "/not/here/yt-dlp".into(),
            ffmpeg: Some("/not/here/ffmpeg".into()),
            ..Default::default()
        };
        let bin = Arc::new(TestBin::default());
        let playback = murmur_playback::Playback::start_with(db.clone(), none)
            .await
            .unwrap();
        let modules: Vec<Arc<dyn Module>> = vec![
            Arc::new(playback),
            Arc::new(murmur_playlists::Playlists::start(&ctx).unwrap()),
            Arc::new(murmur_ratings::Ratings::start(&ctx).unwrap()),
            Arc::new(murmur_later::Later::start(&ctx).unwrap()),
            Arc::new(
                Duplicates::with_site(db.clone(), ctx.tools.clone(), Arc::new(Site))
                    .unwrap()
                    .with_bin(bin.clone()),
            ),
        ];
        let r = common::as_app(build_router(App {
            ctx,
            modules: Arc::new(modules),
            bin: bin.clone(),
            key: common::key(),
        }));
        Api { r, db, bin }
    }

    async fn call(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api{uri}"))
            .header("host", "127.0.0.1:8643")
            .header("content-type", "application/json")
            .body(match body {
                Value::Null => Body::empty(),
                v => Body::from(v.to_string()),
            })
            .unwrap();
        let res = self.r.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }
    async fn ok(&self, method: &str, uri: &str, body: Value) -> Value {
        let (s, v) = self.call(method, uri, body).await;
        assert!(s.is_success(), "{method} {uri}: {s} {v}");
        v
    }
    async fn get(&self, uri: &str) -> Value {
        self.ok("GET", uri, Value::Null).await
    }

    fn song(&self, id: &str, title: &str, file: Option<&str>) -> i64 {
        tracks::insert_or_get(
            &self.db.conn(),
            &NewTrack {
                source: "youtube".into(),
                source_id: Some(id.into()),
                source_url: Some(format!("https://music.youtube.com/watch?v={id}")),
                title: title.into(),
                artist: Some("Otuka".into()),
                file_path: file.map(Into::into),
                duration: Some(200.0),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id
    }
    fn played(&self, id: Option<i64>, url: &str) {
        self.db
            .conn()
            .execute(
                "INSERT INTO playback_plays (played_at, kind, track_id, source, url, title, listened)
                 VALUES ('2026-12-01T10:00:00Z', 'play', ?1, 'youtube', ?2, 'Moon', 190)",
                rusqlite::params![id, url],
            )
            .unwrap();
    }
    async fn playlist(&self, name: &str, songs: &[i64]) -> i64 {
        let p = self.ok("POST", "/playlists", json!({ "name": name })).await["id"]
            .as_i64()
            .unwrap();
        self.ok(
            "POST",
            &format!("/playlists/{p}/tracks"),
            json!({ "track_ids": songs }),
        )
        .await;
        p
    }
    async fn in_playlist(&self, p: i64) -> Vec<i64> {
        self.get(&format!("/playlists/{p}")).await["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["track"]["id"].as_i64().unwrap())
            .collect()
    }
    fn dump(&self) -> Vec<String> {
        let conn = self.db.conn();
        let mut out = Vec::new();
        for t in [
            "tracks",
            "track_links",
            "ratings",
            "playback_plays",
            "playback_imported_counts",
            "playlist_entries",
            "privacy_exclusions",
            "later_items",
            "left_out_files",
            "left_out_reasons",
        ] {
            let mut st = conn.prepare(&format!("SELECT * FROM {t}")).unwrap();
            let n = st.column_count();
            let mut rows: Vec<String> = st
                .query_map([], |r| {
                    let v: Vec<rusqlite::types::Value> =
                        (0..n).map(|i| r.get(i)).collect::<Result<_, _>>()?;
                    Ok(format!("{t} {v:?}"))
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
            rows.sort();
            out.extend(rows);
        }
        out
    }
}

#[tokio::test]
async fn a_merge_keeps_everything_and_undo_puts_it_all_back() {
    let a = Api::new().await;
    let keep = a.song("aaaaaaaaaaa", "Moon", Some("/not/here/moon.opus"));
    let copy = a.song("bbbbbbbbbbb", "Moon", None);
    let other = a.song("ccccccccccc", "Sun", None);
    let (link_a, link_b) = (
        "https://music.youtube.com/watch?v=aaaaaaaaaaa",
        "https://music.youtube.com/watch?v=bbbbbbbbbbb",
    );
    a.played(Some(keep), link_a);
    a.played(Some(copy), link_b);
    // Played before it was in the library: known by its link.
    a.played(None, link_b);
    a.ok(
        "POST",
        "/playback/plays/imported",
        json!({ "source": "test", "items": [
            { "track_id": keep, "plays": 3 }, { "track_id": copy, "plays": 4, "skips": 1 } ] }),
    )
    .await;
    a.ok(
        "POST",
        "/ratings",
        json!({ "track_ids": [copy], "rating": 8.3 }),
    )
    .await;
    let both = a.playlist("Both", &[copy, other, keep]).await;
    let only = a.playlist("Only the copy", &[other, copy]).await;
    a.ok(
        "POST",
        "/later",
        json!({ "kind": "song", "url": link_b, "title": "Moon", "artist": "Otuka" }),
    )
    .await;
    let later = a.get("/later").await;
    privacy::set(
        &mut a.db.conn(),
        privacy::Kind::Song,
        &[copy.to_string()],
        true,
    )
    .unwrap();

    let list = a.get("/duplicates").await;
    let groups = list["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1, "{list}");
    assert_eq!(groups[0]["certainty"], "sure");
    assert_eq!(groups[0]["songs"].as_array().unwrap().len(), 2);
    let counts = a.get("/playback/plays/counts").await;

    let before = a.dump();
    let done = a
        .ok(
            "POST",
            "/duplicates/merge",
            json!({ "groups": [{ "keep": keep, "merge": [copy] }] }),
        )
        .await;

    assert!(a.get("/duplicates").await["groups"]
        .as_array()
        .unwrap()
        .is_empty());
    {
        let conn = a.db.conn();
        assert!(tracks::get(&conn, copy).unwrap().is_none());
        // Either link finds the one song.
        for id in ["aaaaaaaaaaa", "bbbbbbbbbbb"] {
            let t = tracks::find_song(&conn, "youtube", Some(id), None).unwrap();
            assert_eq!(t.unwrap().id, keep);
        }
        let plays: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM playback_plays WHERE track_id = ?1",
                [keep],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(plays, 3);
        let imported: (i64, i64) = conn
            .query_row(
                "SELECT plays, skips FROM playback_imported_counts WHERE track_id = ?1",
                [keep],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(imported, (7, 1));
        assert!(privacy::is_excluded(&conn, Some(keep)));
    }
    let ratings = a.get("/ratings").await;
    assert!(ratings.to_string().contains("8.3"), "{ratings}");
    assert_eq!(a.in_playlist(both).await, [other, keep]);
    assert_eq!(a.in_playlist(only).await, [other, keep]);
    assert_eq!(a.get("/later").await, later);

    let uri = format!("/duplicates/merge/undo/{}", done["undo"]);
    a.ok("POST", &uri, Value::Null).await;
    assert_eq!(a.dump(), before);
    assert_eq!(a.get("/playback/plays/counts").await, counts);
    // Once only.
    let (s, _) = a.call("POST", &uri, Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_kept_songs_rating_wins_and_changes_since_stay() {
    let a = Api::new().await;
    let keep = a.song("aaaaaaaaaaa", "Moon", None);
    let copy = a.song("bbbbbbbbbbb", "Moon", None);
    let rate = |id: i64, r: f64| json!({ "track_ids": [id], "rating": r });
    a.ok("POST", "/ratings", rate(keep, 6.0)).await;
    a.ok("POST", "/ratings", rate(copy, 9.0)).await;
    let done = a
        .ok(
            "POST",
            "/duplicates/merge",
            json!({ "groups": [{ "keep": keep, "merge": [copy] }] }),
        )
        .await;
    let of = |v: Value, id: i64| {
        v["ratings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["track_id"] == id)
            .map(|r| r["rating"].as_f64().unwrap())
    };
    assert_eq!(of(a.get("/ratings").await, keep), Some(6.0));
    a.ok("POST", "/ratings", rate(keep, 7.5)).await;
    let uri = format!("/duplicates/merge/undo/{}", done["undo"]);
    a.ok("POST", &uri, Value::Null).await;
    assert_eq!(of(a.get("/ratings").await, keep), Some(7.5));
    assert_eq!(of(a.get("/ratings").await, copy), Some(9.0));
}

#[tokio::test]
async fn a_merge_never_touches_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let (x, y) = (dir.path().join("a.opus"), dir.path().join("b.opus"));
    std::fs::write(&x, b"one").unwrap();
    std::fs::write(&y, b"two").unwrap();
    let a = Api::new().await;
    let keep = a.song("aaaaaaaaaaa", "Moon", x.to_str());
    let copy = a.song("bbbbbbbbbbb", "Moon", y.to_str());
    let done = a
        .ok(
            "POST",
            "/duplicates/merge",
            json!({ "groups": [{ "keep": keep, "merge": [copy] }] }),
        )
        .await;
    assert_eq!(std::fs::read(&x).unwrap(), b"one");
    assert_eq!(std::fs::read(&y).unwrap(), b"two");
    // Scans don't bring the copy back.
    let key = files::path_key(y.to_str().unwrap());
    assert!(files::left_out(&a.db.conn()).unwrap().contains(&key));
    a.ok(
        "POST",
        &format!("/duplicates/merge/undo/{}", done["undo"]),
        Value::Null,
    )
    .await;
    assert!(!files::left_out(&a.db.conn()).unwrap().contains(&key));
}

#[tokio::test]
async fn one_bad_song_stops_the_whole_merge() {
    let a = Api::new().await;
    let x = a.song("aaaaaaaaaaa", "Moon", None);
    let y = a.song("bbbbbbbbbbb", "Moon", None);
    let (s, _) = a
        .call(
            "POST",
            "/duplicates/merge",
            json!({ "groups": [{ "keep": x, "merge": [y] }, { "keep": 999, "merge": [x] }] }),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(tracks::get(&a.db.conn(), y).unwrap().is_some());
    let (s, _) = a
        .call(
            "POST",
            "/duplicates/merge",
            json!({ "groups": [{ "keep": x, "merge": [x] }] }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
}

#[tokio::test]
async fn songs_said_to_be_different_stay_off_the_list() {
    let a = Api::new().await;
    let ids: Vec<i64> = ["aaaaaaaaaaa", "bbbbbbbbbbb", "ccccccccccc"]
        .iter()
        .map(|id| a.song(id, "Moon", None))
        .collect();
    let group = |v: Value| -> Vec<i64> {
        v["groups"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|g| g["songs"].as_array().unwrap())
            .map(|s| s["track"]["id"].as_i64().unwrap())
            .collect()
    };
    assert_eq!(group(a.get("/duplicates").await), ids);
    // One of the three isn't the song.
    let one = json!({ "from": ids[2], "ids": &ids[..2], "dismissed": true });
    a.ok("POST", "/duplicates/dismiss", one).await;
    assert_eq!(group(a.get("/duplicates").await), &ids[..2]);
    let all = |on: bool| json!({ "ids": ids, "dismissed": on });
    a.ok("POST", "/duplicates/dismiss", all(true)).await;
    assert!(group(a.get("/duplicates").await).is_empty());
    a.ok("POST", "/duplicates/dismiss", all(false)).await;
    assert_eq!(group(a.get("/duplicates").await), ids);
}

#[tokio::test]
async fn a_saved_music_video_can_be_swapped_for_its_song() {
    let a = Api::new().await;
    let id = a.song("vvvvvvvvvvv", "Moon", None);
    let plain = a.song("ppppppppppp", "Sun", None);
    let p = a.playlist("Mix", &[id]).await;
    a.ok(
        "POST",
        "/ratings",
        json!({ "track_ids": [id], "rating": 8.3 }),
    )
    .await;
    assert_eq!(a.get("/duplicates/status").await["videos"]["waiting"], 2);
    a.ok("POST", "/duplicates/videos/check", json!({ "run": true }))
        .await;
    for _ in 0..200 {
        if a.get("/duplicates/status").await["videos"]["running"] == false {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let v = a.get("/duplicates/videos").await;
    assert_eq!(v["items"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(v["items"][0]["song"]["how"], "same_artist");
    assert_eq!(v["items"][0]["track"]["id"], id);

    // Not one the check found.
    let (s, _) = a
        .call(
            "POST",
            "/duplicates/videos/swap",
            json!({ "ids": [id, plain] }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // Kept, and taken back.
    for (keep, n) in [(true, 0), (false, 1)] {
        a.ok(
            "POST",
            "/duplicates/videos/keep",
            json!({ "id": id, "keep": keep }),
        )
        .await;
        let v = a.get("/duplicates/videos").await;
        assert_eq!(v["items"].as_array().unwrap().len(), n);
    }

    let before = a.dump();
    let done = a
        .ok("POST", "/duplicates/videos/swap", json!({ "ids": [id] }))
        .await;
    {
        let conn = a.db.conn();
        let t = tracks::get(&conn, id).unwrap().unwrap();
        assert_eq!(t.source_id.as_deref(), Some("sssssssssss"));
        // The video's link still finds it.
        let old = tracks::find_song(&conn, "youtube", Some("vvvvvvvvvvv"), None).unwrap();
        assert_eq!(old.unwrap().id, id);
    }
    assert_eq!(a.in_playlist(p).await, [id]);
    assert!(a.get("/ratings").await.to_string().contains("8.3"));
    a.ok(
        "POST",
        &format!("/duplicates/videos/undo/{}", done["undo"]),
        Value::Null,
    )
    .await;
    assert_eq!(a.dump(), before);
}

#[tokio::test]
async fn a_video_whose_song_is_saved_too_offers_that_song() {
    let a = Api::new().await;
    let id = a.song("vvvvvvvvvvv", "Moon (Video)", None);
    let song = a.song("sssssssssss", "Moon", None);
    a.ok("POST", "/duplicates/videos/check", json!({ "run": true }))
        .await;
    for _ in 0..200 {
        if a.get("/duplicates/status").await["videos"]["running"] == false {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let v = a.get("/duplicates/videos").await;
    assert_eq!(v["items"][0]["track"]["id"], id);
    assert_eq!(v["items"][0]["have"]["id"], song);
}

#[tokio::test]
async fn a_song_merged_twice_is_followed_and_undone_in_order() {
    let a = Api::new().await;
    let ids: Vec<i64> = ["aaaaaaaaaaa", "bbbbbbbbbbb", "ccccccccccc"]
        .iter()
        .map(|id| a.song(id, "Moon", None))
        .collect();
    let mut undo = Vec::new();
    for (keep, lose) in [(ids[1], ids[0]), (ids[2], ids[1])] {
        let r = a
            .ok(
                "POST",
                "/duplicates/merge",
                json!({ "groups": [{ "keep": keep, "merge": [lose] }] }),
            )
            .await;
        undo.push(r["undo"].as_i64().unwrap());
    }
    // An old queue that names the first song plays the one that's left.
    let left = murmur_core::merge::resolve(&a.db.conn(), ids[0]).unwrap();
    assert_eq!(left.unwrap().id, ids[2]);
    let uri = |t: i64| format!("/duplicates/merge/undo/{t}");
    let (s, _) = a.call("POST", &uri(undo[0]), Value::Null).await;
    assert_eq!(s, StatusCode::CONFLICT);
    a.ok("POST", &uri(undo[1]), Value::Null).await;
    a.ok("POST", &uri(undo[0]), Value::Null).await;
    for (id, link) in ids
        .iter()
        .zip(["aaaaaaaaaaa", "bbbbbbbbbbb", "ccccccccccc"])
    {
        let t = tracks::find_song(&a.db.conn(), "youtube", Some(link), None).unwrap();
        assert_eq!(t.unwrap().id, *id);
    }
}

#[tokio::test]
async fn a_copy_its_site_took_down_is_not_the_one_to_keep() {
    let a = Api::new().await;
    // Added first, so it would be the one to keep if both still played.
    let gone = a.song("aaaaaaaaaaa", "Moon", None);
    let there = a.song("bbbbbbbbbbb", "Moon", None);
    let keep = |v: Value| v["groups"][0]["keep"].as_i64();
    assert_eq!(keep(a.get("/duplicates").await), Some(gone));
    let known = murmur_core::track_sources::Known {
        source_url: "https://music.youtube.com/watch?v=aaaaaaaaaaa".into(),
        gone_since: Some("2026-12-01T00:00:00Z".into()),
        ..Default::default()
    };
    murmur_core::track_sources::save(&a.db.conn(), gone, &known).unwrap();
    assert_eq!(keep(a.get("/duplicates").await), Some(there));
}

/// Makes a file and a song that plays it.
fn with_file(a: &Api, dir: &Path, name: &str, id: &str) -> (i64, std::path::PathBuf) {
    let p = dir.join(name);
    std::fs::write(&p, name).unwrap();
    (a.song(id, "Moon", p.to_str()), p)
}

#[tokio::test]
async fn a_merge_can_send_the_other_files_to_the_bin_and_undo_brings_them_back() {
    let dir = tempfile::tempdir().unwrap();
    let a = Api::new().await;
    let (keep, x) = with_file(&a, dir.path(), "a.opus", "aaaaaaaaaaa");
    let (copy, y) = with_file(&a, dir.path(), "b.opus", "bbbbbbbbbbb");
    let (third, stuck) = with_file(&a, dir.path(), "stuck.opus", "ccccccccccc");
    let before = a.dump();
    let done = a
        .ok(
            "POST",
            "/duplicates/merge",
            json!({ "groups": [{ "keep": keep, "merge": [copy, third] }], "recycle": true }),
        )
        .await;
    assert_eq!(done["recycled"], 1);
    // One that can't go stays, and the merge still stands.
    assert_eq!(done["stayed"][0]["path"], stuck.to_str().unwrap());
    assert!(x.exists() && !y.exists() && stuck.exists());
    assert!(tracks::get(&a.db.conn(), third).unwrap().is_none());

    let undone = a
        .ok(
            "POST",
            &format!("/duplicates/merge/undo/{}", done["undo"]),
            Value::Null,
        )
        .await;
    assert_eq!(undone["files_missing"], 0);
    assert_eq!(std::fs::read(&y).unwrap(), b"b.opus");
    assert_eq!(a.dump(), before);
}

#[tokio::test]
async fn undo_says_when_a_file_was_emptied_from_the_bin() {
    let dir = tempfile::tempdir().unwrap();
    let a = Api::new().await;
    let (keep, _) = with_file(&a, dir.path(), "a.opus", "aaaaaaaaaaa");
    let (copy, _) = with_file(&a, dir.path(), "b.opus", "bbbbbbbbbbb");
    let body = json!({ "groups": [{ "keep": keep, "merge": [copy] }], "recycle": true });
    let done = a.ok("POST", "/duplicates/merge", body).await;
    a.bin.0.lock().unwrap().clear();
    let undone = a
        .ok(
            "POST",
            &format!("/duplicates/merge/undo/{}", done["undo"]),
            Value::Null,
        )
        .await;
    assert_eq!(undone["files_missing"], 1);
    assert!(tracks::get(&a.db.conn(), copy).unwrap().is_some());
}

#[tokio::test]
async fn the_only_file_and_a_shared_file_never_go_to_the_bin() {
    let dir = tempfile::tempdir().unwrap();
    let a = Api::new().await;
    // The kept copy only streams, so the other's file is the only one.
    let streams = a.song("aaaaaaaaaaa", "Moon", None);
    let (only, x) = with_file(&a, dir.path(), "only.opus", "bbbbbbbbbbb");
    // Two songs on one file.
    let (one, y) = with_file(&a, dir.path(), "shared.opus", "ccccccccccc");
    let two = a.song("ddddddddddd", "Moon", y.to_str());
    let done = a
        .ok(
            "POST",
            "/duplicates/merge",
            json!({ "recycle": true, "groups": [
                { "keep": streams, "merge": [only] }, { "keep": one, "merge": [two] }] }),
        )
        .await;
    assert_eq!(done["recycled"], 0);
    assert!(x.exists() && y.exists());
}

#[cfg(unix)]
#[tokio::test]
async fn a_file_reached_through_a_linked_folder_is_still_the_songs() {
    let dir = tempfile::tempdir().unwrap();
    let a = Api::new().await;
    let real = dir.path().join("real");
    std::fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, dir.path().join("link")).unwrap();
    let (keep, x) = with_file(&a, &real, "a.opus", "aaaaaaaaaaa");
    let same = dir.path().join("link/a.opus");
    let copy = a.song("bbbbbbbbbbb", "Moon", same.to_str());
    let body = json!({ "groups": [{ "keep": keep, "merge": [copy] }], "recycle": true });
    let done = a.ok("POST", "/duplicates/merge", body).await;
    assert_eq!(done["recycled"], 0);
    assert!(x.exists());
}
