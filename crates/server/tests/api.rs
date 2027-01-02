//! The core routes the desktop app relies on.

mod common;

use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use lofty::config::WriteOptions;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::tag::{Accessor, Tag, TagExt, TagType};
use murmur::{build_router, App};
use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{Config, CoreContext, Database, Module};
use tower::ServiceExt;

struct Dummy;

impl Module for Dummy {
    fn name(&self) -> &'static str {
        "dummy"
    }
    fn router(&self) -> axum::Router {
        axum::Router::new()
    }
    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async {
            ModuleHealth {
                ok: true,
                details: serde_json::json!({}),
            }
        })
    }
}

fn app(modules: Vec<Arc<dyn Module>>) -> (axum::Router, Arc<Database>) {
    app_with_bin(modules, Arc::new(murmur_core::files::SystemBin))
}

fn app_with_bin(
    modules: Vec<Arc<dyn Module>>,
    bin: Arc<dyn murmur_core::files::Bin>,
) -> (axum::Router, Arc<Database>) {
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
    let router = common::as_app(build_router(App {
        ctx,
        modules: Arc::new(modules),
        bin,
        key: common::key(),
    }));
    (router, db)
}

fn get(uri: &str, origin: Option<&str>) -> Request<Body> {
    let mut b = Request::get(uri).header("host", "127.0.0.1:8643");
    if let Some(o) = origin {
        b = b.header("origin", o);
    }
    b.body(Body::empty()).unwrap()
}

async fn body(r: axum::response::Response) -> Vec<u8> {
    axum::body::to_bytes(r.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec()
}

async fn json(r: axum::response::Response) -> serde_json::Value {
    serde_json::from_slice(&body(r).await).unwrap()
}

#[tokio::test]
async fn modules_lists_only_modules_that_are_on() {
    let (none, _) = app(vec![]);
    let r = none.oneshot(get("/api/modules", None)).await.unwrap();
    assert_eq!(json(r).await["modules"], serde_json::json!([]));

    let (one, _) = app(vec![Arc::new(Dummy)]);
    let r = one.oneshot(get("/api/modules", None)).await.unwrap();
    assert_eq!(json(r).await["modules"], serde_json::json!(["dummy"]));
}

#[tokio::test]
async fn desktop_app_can_read_responses_other_sites_cannot() {
    let (router, _) = app(vec![]);
    let r = router
        .clone()
        .oneshot(get("/api/modules", Some("http://tauri.localhost")))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(
        r.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "http://tauri.localhost"
    );
    let r = router
        .oneshot(get("/api/tracks", Some("https://evil.example")))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn tracks_are_paged_with_a_total() {
    let (router, db) = app(vec![]);
    for n in 0..5 {
        tracks::insert_or_get(
            &db.conn(),
            &NewTrack {
                source: "youtube".into(),
                source_id: Some(format!("id{n}")),
                title: format!("Song {n}"),
                ..Default::default()
            },
        )
        .unwrap();
    }
    let r = router
        .clone()
        .oneshot(get("/api/tracks?limit=2&offset=1", None))
        .await
        .unwrap();
    let v = json(r).await;
    assert_eq!(v["total"], 5);
    let titles: Vec<_> = v["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(titles, ["Song 3", "Song 2"], "newest first, one skipped");

    let r = router
        .clone()
        .oneshot(get("/api/tracks/1", None))
        .await
        .unwrap();
    assert_eq!(json(r).await["title"], "Song 0");
    let r = router.oneshot(get("/api/tracks/99", None)).await.unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
}

/// A tiny valid WAV file: 0.01 s of silence.
fn write_wav(path: &Path) {
    let samples = 441u32;
    let data_len = samples * 2;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&44100u32.to_le_bytes());
    b.extend_from_slice(&88200u32.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(b.len() + data_len as usize, 0);
    std::fs::write(path, b).unwrap();
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfake image bytes";

#[tokio::test]
async fn cover_comes_from_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let with_cover = dir.path().join("with.wav");
    let without_cover = dir.path().join("without.wav");
    write_wav(&with_cover);
    write_wav(&without_cover);
    let mut tag = Tag::new(TagType::Id3v2);
    tag.set_title("Song".into());
    tag.push_picture(
        Picture::unchecked(PNG.to_vec())
            .pic_type(PictureType::CoverFront)
            .mime_type(MimeType::Png)
            .build(),
    );
    tag.save_to_path(&with_cover, WriteOptions::default())
        .unwrap();

    let (router, db) = app(vec![]);
    let add = |id: &str, path: Option<&Path>| {
        tracks::insert_or_get(
            &db.conn(),
            &NewTrack {
                source: "soundcloud".into(),
                source_id: Some(id.into()),
                title: id.into(),
                file_path: path.map(|p| p.display().to_string()),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id
    };
    let a = add("a", Some(&with_cover));
    let b = add("b", Some(&without_cover));
    let c = add("c", None);
    // A downloaded song without embedded art falls back to its source's art.
    let d = add("d", Some(&without_cover));
    db.conn()
        .execute(
            "UPDATE tracks SET cover_url = 'https://i.ytimg.com/vi/x/hq.jpg' WHERE id = ?1",
            [d],
        )
        .unwrap();

    let r = router
        .clone()
        .oneshot(get(&format!("/api/tracks/{d}/cover"), None))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(
        r.headers()[header::LOCATION],
        "https://i.ytimg.com/vi/x/hq.jpg"
    );

    let r = router
        .clone()
        .oneshot(get(&format!("/api/tracks/{a}/cover"), None))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.headers()[header::CONTENT_TYPE], "image/png");
    assert_eq!(body(r).await, PNG);

    for id in [b, c, 999] {
        let r = router
            .clone()
            .oneshot(get(&format!("/api/tracks/{id}/cover"), None))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::NOT_FOUND, "track {id}");
    }
}

/// Stands in for the search module (only its name matters to the cover rule).
struct FakeSearch;

impl Module for FakeSearch {
    fn name(&self) -> &'static str {
        "search"
    }
    fn router(&self) -> axum::Router {
        axum::Router::new()
    }
    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async {
            ModuleHealth {
                ok: true,
                details: serde_json::json!({}),
            }
        })
    }
}

/// Every library song's picture follows one rule (file, saved art, art from
/// its link), so a song whose file is gone, or a stream saved without art,
/// still has the same picture on every screen.
#[tokio::test]
async fn cover_follows_one_rule_for_every_song() {
    let check = |router: axum::Router, id: i64| async move {
        let r = router
            .oneshot(get(&format!("/api/tracks/{id}/cover"), None))
            .await
            .unwrap();
        match r.status() {
            StatusCode::TEMPORARY_REDIRECT => {
                Some(r.headers()[header::LOCATION].to_str().unwrap().to_string())
            }
            s => {
                assert_eq!(s, StatusCode::NOT_FOUND);
                None
            }
        }
    };
    for search_on in [true, false] {
        let modules: Vec<Arc<dyn Module>> = if search_on {
            vec![Arc::new(FakeSearch)]
        } else {
            vec![]
        };
        let (router, db) = app(modules);
        let add = |source: &str, id: &str, url: &str, file: Option<&str>, cover: Option<&str>| {
            tracks::insert_or_get(
                &db.conn(),
                &NewTrack {
                    source: source.into(),
                    source_id: Some(id.into()),
                    source_url: Some(url.into()),
                    title: id.into(),
                    file_path: file.map(str::to_string),
                    cover_url: cover.map(str::to_string),
                    ..Default::default()
                },
            )
            .unwrap()
            .0
            .id
        };
        let gone = "C:/nowhere/gone.opus";
        let yt = add(
            "youtube",
            "dQw4w9WgXcQ",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            Some(gone),
            None,
        );
        let sc = add(
            "soundcloud",
            "1",
            "https://soundcloud.com/a/b",
            Some(gone),
            None,
        );
        let saved = add(
            "soundcloud",
            "2",
            "https://soundcloud.com/a/c",
            None,
            Some("https://i1.sndcdn.com/c.jpg"),
        );

        assert_eq!(
            check(router.clone(), yt).await.as_deref(),
            Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/mqdefault.jpg")
        );
        assert_eq!(
            check(router.clone(), saved).await.as_deref(),
            Some("https://i1.sndcdn.com/c.jpg")
        );
        let sc_art = check(router.clone(), sc).await;
        if search_on {
            assert_eq!(
                sc_art.as_deref(),
                Some("/api/search/cover?url=https%3A%2F%2Fsoundcloud.com%2Fa%2Fb")
            );
        } else {
            assert_eq!(sc_art, None);
        }

        // Art found later for a link is kept, and then wins.
        tracks::save_found_cover(
            &db.conn(),
            "https://soundcloud.com/a/b",
            "https://i1.sndcdn.com/b.jpg",
        )
        .unwrap();
        assert_eq!(
            check(router.clone(), sc).await.as_deref(),
            Some("https://i1.sndcdn.com/b.jpg")
        );
        // ...but never replaces art a song already has.
        tracks::save_found_cover(
            &db.conn(),
            "https://soundcloud.com/a/c",
            "https://i1.sndcdn.com/x.jpg",
        )
        .unwrap();
        assert_eq!(
            check(router.clone(), saved).await.as_deref(),
            Some("https://i1.sndcdn.com/c.jpg")
        );
    }
}

fn send(method: &str, uri: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "127.0.0.1:8643")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn songs_from_search_are_added_once_as_streaming_entries() {
    let (router, db) = app(vec![]);
    let song = serde_json::json!({
        "url": "https://music.youtube.com/watch?v=LUjGtyYEi90&si=tracking",
        "title": " Weird Fishes / Arpeggi ",
        "artist": "Radiohead",
        "album": "In Rainbows",
        "duration": 319.0,
        "cover_url": "https://lh3.googleusercontent.com/x=w240-h240",
        "source_id": "ignored-for-youtube",
    });
    let r = router
        .clone()
        .oneshot(send("POST", "/api/tracks", song.clone()))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CREATED);
    let v = json(r).await;
    assert_eq!(v["added"], true);
    let t = &v["track"];
    assert_eq!(t["title"], "Weird Fishes / Arpeggi");
    assert_eq!(t["source"], "youtube");
    assert_eq!(t["source_id"], "LUjGtyYEi90");
    assert_eq!(
        t["source_url"],
        "https://music.youtube.com/watch?v=LUjGtyYEi90"
    );
    assert_eq!(t["file_path"], serde_json::Value::Null);
    assert_eq!(t["album"], "In Rainbows");

    // Same song through a plain YouTube link: the existing entry.
    let mut again = song.clone();
    again["url"] = "https://youtu.be/LUjGtyYEi90".into();
    let r = router
        .clone()
        .oneshot(send("POST", "/api/tracks", again))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(json(r).await["added"], false);
    assert_eq!(tracks::count(&db.conn()).unwrap(), 1);

    // Looking a song up by any of its links finds it and adds nothing.
    let r = router
        .clone()
        .oneshot(get(
            "/api/tracks/lookup?url=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3DLUjGtyYEi90",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(json(r).await["title"], "Weird Fishes / Arpeggi");
    let r = router
        .clone()
        .oneshot(get(
            "/api/tracks/lookup?url=https%3A%2F%2Fyoutu.be%2Fxxxxxxxxxxx",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
    assert_eq!(tracks::count(&db.conn()).unwrap(), 1);

    // SoundCloud keeps the numeric ID; a non-https cover is dropped.
    let sc = serde_json::json!({
        "url": "https://soundcloud.com/Artist/Song?si=x",
        "source_id": "123456",
        "title": "SC",
        "cover_url": "http://i1.sndcdn.com/a.jpg",
    });
    let r = router
        .clone()
        .oneshot(send("POST", "/api/tracks", sc))
        .await
        .unwrap();
    let t = json(r).await["track"].clone();
    assert_eq!(t["source_id"], "123456");
    assert_eq!(t["source_url"], "https://soundcloud.com/artist/song");
    assert_eq!(t["cover_url"], serde_json::Value::Null);

    // Links from other sites, or with no title, are refused.
    for bad in [
        serde_json::json!({"url": "https://example.com/watch?v=LUjGtyYEi90", "title": "x"}),
        serde_json::json!({"url": "https://youtu.be/LUjGtyYEi90", "title": "  "}),
        serde_json::json!({"url": "https://youtu.be/LUjGtyYEi90", "title": "x", "file_path": "C:/x"}),
    ] {
        let r = router
            .clone()
            .oneshot(send("POST", "/api/tracks", bad))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn only_streaming_entries_can_be_removed() {
    let (router, db) = app(vec![]);
    let (stream, _) = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some("aaaaaaaaaaa".into()),
            title: "s".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("l.opus");
    std::fs::write(&file, b"x").unwrap();
    let (local, _) = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some("bbbbbbbbbbb".into()),
            title: "l".into(),
            file_path: Some(file.display().to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    // A song whose file is gone is a streaming entry like any other.
    let (gone, _) = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some("ccccccccccc".into()),
            title: "g".into(),
            file_path: Some("C:/nowhere/g.opus".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let del = |id: i64| {
        send(
            "DELETE",
            &format!("/api/tracks/{id}"),
            serde_json::json!(null),
        )
    };
    let r = router.clone().oneshot(del(local.id)).await.unwrap();
    assert_eq!(r.status(), StatusCode::CONFLICT);
    let r = router.clone().oneshot(del(stream.id)).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let r = router.clone().oneshot(del(gone.id)).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let r = router.oneshot(del(stream.id)).await.unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
    assert_eq!(tracks::count(&db.conn()).unwrap(), 1);
}

#[tokio::test]
async fn a_removed_song_can_be_restored() {
    let (router, db) = app(vec![]);
    let (t, _) = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some("aaaaaaaaaaa".into()),
            title: "s".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let r = router
        .clone()
        .oneshot(send(
            "DELETE",
            &format!("/api/tracks/{}", t.id),
            serde_json::json!(null),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let body = axum::body::to_bytes(r.into_body(), usize::MAX)
        .await
        .unwrap();
    let token = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["undo"]
        .as_i64()
        .unwrap();
    assert_eq!(tracks::count(&db.conn()).unwrap(), 0);
    let r = router
        .clone()
        .oneshot(send(
            "POST",
            &format!("/api/tracks/restore/{token}"),
            serde_json::json!(null),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(tracks::count(&db.conn()).unwrap(), 1);
    // Once only.
    let r = router
        .oneshot(send(
            "POST",
            &format!("/api/tracks/restore/{token}"),
            serde_json::json!(null),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
}

/// A Recycle Bin of its own: a folder files are moved into and back out of.
struct FolderBin {
    dir: std::path::PathBuf,
    refuse: bool,
}

impl murmur_core::files::Bin for FolderBin {
    fn recycle(&self, p: &Path) -> Result<(), String> {
        if self.refuse {
            return Err("the Recycle Bin is not available on this drive".into());
        }
        std::fs::rename(p, self.dir.join(p.file_name().unwrap())).map_err(|e| e.to_string())
    }
    fn put_back(&self, p: &Path) -> Result<bool, String> {
        let binned = self.dir.join(p.file_name().unwrap());
        if !binned.exists() {
            return Ok(false);
        }
        std::fs::rename(binned, p).map_err(|e| e.to_string())?;
        Ok(true)
    }
}

fn song_with_file(db: &Database, id: &str, file: &Path) -> i64 {
    tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some(id.into()),
            title: id.into(),
            file_path: Some(file.display().to_string()),
            ..Default::default()
        },
    )
    .unwrap()
    .0
    .id
}

#[tokio::test]
async fn a_song_and_its_file_go_to_the_recycle_bin_and_come_back_with_undo() {
    let dir = tempfile::tempdir().unwrap();
    let bin_dir = dir.path().join("bin");
    std::fs::create_dir(&bin_dir).unwrap();
    let (router, db) = app_with_bin(
        vec![],
        Arc::new(FolderBin {
            dir: bin_dir.clone(),
            refuse: false,
        }),
    );
    let file = dir.path().join("song.opus");
    std::fs::write(&file, b"music").unwrap();
    let id = song_with_file(&db, "aaaaaaaaaaa", &file);
    let r = router
        .clone()
        .oneshot(send(
            "DELETE",
            &format!("/api/tracks/{id}?recycle_file=true"),
            serde_json::json!(null),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let v = json(r).await;
    assert_eq!(v["recycled"], true);
    assert!(!file.exists());
    assert!(bin_dir.join("song.opus").exists());
    assert_eq!(tracks::count(&db.conn()).unwrap(), 0);
    // Not left out: the file is gone, not kept.
    assert!(murmur_core::files::left_out(&db.conn()).unwrap().is_empty());

    let token = v["undo"].as_i64().unwrap();
    let r = router
        .oneshot(send(
            "POST",
            &format!("/api/tracks/restore/{token}"),
            serde_json::json!(null),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(json(r).await["file_back"], true);
    assert_eq!(std::fs::read(&file).unwrap(), b"music");
    let t = tracks::get(&db.conn(), id).unwrap().unwrap();
    assert!(!t.file_missing);
}

#[tokio::test]
async fn a_file_the_bin_cannot_take_stays_with_its_song() {
    let dir = tempfile::tempdir().unwrap();
    let (router, db) = app_with_bin(
        vec![],
        Arc::new(FolderBin {
            dir: dir.path().to_path_buf(),
            refuse: true,
        }),
    );
    let file = dir.path().join("song.opus");
    std::fs::write(&file, b"music").unwrap();
    let id = song_with_file(&db, "aaaaaaaaaaa", &file);
    let r = router
        .oneshot(send(
            "DELETE",
            &format!("/api/tracks/{id}?recycle_file=true"),
            serde_json::json!(null),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CONFLICT);
    let msg = json(r).await["error"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(msg.contains("still in your library"), "{msg}");
    assert!(file.exists());
    assert!(tracks::get(&db.conn(), id).unwrap().is_some());
    // Nothing left to undo.
    let n: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM removed_tracks", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn a_file_another_song_plays_is_not_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let bin_dir = dir.path().join("bin");
    std::fs::create_dir(&bin_dir).unwrap();
    let (router, db) = app_with_bin(
        vec![],
        Arc::new(FolderBin {
            dir: bin_dir,
            refuse: false,
        }),
    );
    let file = dir.path().join("song.opus");
    std::fs::write(&file, b"music").unwrap();
    let a = song_with_file(&db, "aaaaaaaaaaa", &file);
    // The same file, spelled the way another program might.
    let other = std::path::PathBuf::from(file.display().to_string().replace('/', "\\"));
    let _ = song_with_file(&db, "bbbbbbbbbbb", &other);
    let r = router
        .oneshot(send(
            "DELETE",
            &format!("/api/tracks/{a}?recycle_file=true"),
            serde_json::json!(null),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CONFLICT);
    assert!(file.exists());
    assert!(tracks::get(&db.conn(), a).unwrap().is_some());
}

fn put(uri: &str, v: serde_json::Value) -> Request<Body> {
    Request::put(uri)
        .header("host", "127.0.0.1:8643")
        .header("content-type", "application/json")
        .body(Body::from(v.to_string()))
        .unwrap()
}

#[tokio::test]
async fn privacy_exclusions_are_listed_changed_and_checked() {
    let (router, db) = app(vec![]);
    let (t, _) = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some("p1".into()),
            title: "Private song".into(),
            artist: Some("A".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let r = router
        .clone()
        .oneshot(get("/api/privacy", None))
        .await
        .unwrap();
    assert_eq!(json(r).await["songs"].as_array().unwrap().len(), 0);
    let r = router
        .clone()
        .oneshot(put(
            "/api/privacy",
            serde_json::json!({"kind": "song", "refs": [t.id.to_string()], "excluded": true}),
        ))
        .await
        .unwrap();
    let v = json(r).await;
    assert_eq!(v["songs"][0]["title"], "Private song");
    assert!(murmur_core::privacy::is_excluded(&db.conn(), Some(t.id)));
    let r = router
        .clone()
        .oneshot(put(
            "/api/privacy",
            serde_json::json!({"kind": "folder", "refs": ["D:\\Media\\Private"], "excluded": true}),
        ))
        .await
        .unwrap();
    assert_eq!(json(r).await["folders"][0], "D:\\Media\\Private");
    // A folder must be a full path, and songs must be numbers.
    for bad in [
        serde_json::json!({"kind": "folder", "refs": ["Private"], "excluded": true}),
        serde_json::json!({"kind": "song", "refs": ["x"], "excluded": true}),
        serde_json::json!({"kind": "nope", "refs": [], "excluded": true}),
    ] {
        let r = router
            .clone()
            .oneshot(put("/api/privacy", bad))
            .await
            .unwrap();
        assert_eq!(r.status(), 400);
    }
    let r = router
        .clone()
        .oneshot(put(
            "/api/privacy",
            serde_json::json!({"kind": "song", "refs": [t.id.to_string()], "excluded": false}),
        ))
        .await
        .unwrap();
    assert_eq!(json(r).await["songs"].as_array().unwrap().len(), 0);
    assert!(!murmur_core::privacy::is_excluded(&db.conn(), Some(t.id)));
}

#[tokio::test]
async fn song_info_reports_the_file_or_its_absence() {
    let (router, db) = app(vec![]);
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("a.wav");
    murmur_playback::testing::write_wav(&wav, 1.0, 0.1);
    let mk = |title: &str, path: Option<String>| NewTrack {
        source: "local".into(),
        title: title.into(),
        file_path: path,
        ..Default::default()
    };
    let (have, _) =
        tracks::insert_or_get(&db.conn(), &mk("have", Some(wav.display().to_string()))).unwrap();
    let (gone, _) = tracks::insert_or_get(
        &db.conn(),
        &mk(
            "gone",
            Some(dir.path().join("nope.wav").display().to_string()),
        ),
    )
    .unwrap();

    let r = router
        .clone()
        .oneshot(get(&format!("/api/tracks/{}/info", have.id), None))
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&body(r).await).unwrap();
    assert_eq!(v["file_exists"], true);
    assert!(v["size_bytes"].as_u64().unwrap() > 0);
    assert!(v["audio"]["sample_rate_hz"].as_u64().is_some(), "{v}");

    let r = router
        .clone()
        .oneshot(get(&format!("/api/tracks/{}/info", gone.id), None))
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&body(r).await).unwrap();
    assert_eq!(v["file_exists"], false);
    assert!(v["audio"].is_null());

    // Revealing a file that isn't there is refused, never attempted.
    let req = Request::post(format!("/api/tracks/{}/reveal", gone.id))
        .header("host", "127.0.0.1:8643")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router.oneshot(req).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn songs_say_their_release_date_from_the_site_or_the_download() {
    let (router, db) = app(vec![]);
    let song = serde_json::json!({
        "url": "https://soundcloud.com/lucybedroque/2010bieber",
        "source_id": "2062684328",
        "title": "2010 justin bieber",
        "year": 2025,
        "released": "2025-05-16",
    });
    let r = router
        .clone()
        .oneshot(send("POST", "/api/tracks", song))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CREATED);
    let added = json(r).await["track"]["id"].as_i64().unwrap();
    // A download's own metadata says when it was uploaded.
    let downloaded = {
        let conn = db.conn();
        let (t, _) = tracks::insert_or_get(
            &conn,
            &tracks::NewTrack {
                source: "youtube".into(),
                source_id: Some("abcdefghijk".into()),
                source_url: Some("https://www.youtube.com/watch?v=abcdefghijk".into()),
                title: "x".into(),
                raw_metadata: Some(r#"{"upload_date":"20190704"}"#.into()),
                ..Default::default()
            },
        )
        .unwrap();
        t.id
    };
    let v = json(
        router
            .oneshot(get("/api/tracks/years", None))
            .await
            .unwrap(),
    )
    .await;
    // As precise as known: the site's full date, the download's upload day.
    assert_eq!(v["years"][added.to_string()], "2025-05-16");
    assert_eq!(v["years"][downloaded.to_string()], "2019-07-04");
    assert_eq!(v["reading"], false);
}

#[test]
fn release_dates_keep_only_what_is_known() {
    assert_eq!(tracks::tidy_date("2024").as_deref(), Some("2024"));
    assert_eq!(tracks::tidy_date("2024-05").as_deref(), Some("2024-05"));
    assert_eq!(tracks::tidy_date("20240516").as_deref(), Some("2024-05-16"));
    assert_eq!(
        tracks::tidy_date(" 2024-05-16 ").as_deref(),
        Some("2024-05-16")
    );
    assert_eq!(tracks::tidy_date("2024-13-01"), None);
    assert_eq!(tracks::tidy_date("1850"), None);
    assert_eq!(tracks::tidy_date("May 2024"), None);
    assert_eq!(tracks::tidy_date(""), None);
}

/// The real server, not one that adds the key for the test.
#[tokio::test]
async fn nothing_answers_without_the_key() {
    let config = Arc::new(Config::parse(Path::new("t.toml"), "").unwrap());
    let router = build_router(App {
        ctx: CoreContext {
            parts: Default::default(),
            sound: Default::default(),
            config,
            db: Arc::new(Database::open_in_memory().unwrap()),
            tools: murmur_core::Tools::path_only(),
            listens: Default::default(),
            related: Default::default(),
            catalog: Default::default(),
            artist_order: Default::default(),
            shared_lists: Default::default(),
        },
        modules: Arc::new(vec![]),
        bin: Arc::new(murmur_core::files::SystemBin),
        key: common::key(),
    });
    for uri in [
        "/health",
        "/api/modules",
        "/api/tracks",
        "/api/tracks/1/cover",
        "/api/privacy",
    ] {
        for origin in [None, Some("http://tauri.localhost")] {
            let r = router.clone().oneshot(get(uri, origin)).await.unwrap();
            assert_eq!(r.status(), StatusCode::UNAUTHORIZED, "{uri} {origin:?}");
        }
    }
    let uri = format!("/api/tracks?limit=5&murmur_key={}", common::key().address());
    let r = router.oneshot(get(&uri, None)).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
}
