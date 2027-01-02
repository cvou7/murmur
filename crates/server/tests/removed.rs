//! What a removed song leaves behind, next to the modules that
//! read it: nothing of it shows in Stats, History or play counts, and all of
//! it comes back with the song.

mod common;

use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur::{build_router, App};
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{archive, files, privacy, Config, CoreContext, Database, Module};
use murmur_playback::PlaybackConfig;
use rusqlite::params;
use serde_json::{json, Value};
use tower::ServiceExt;

struct Api {
    r: axum::Router,
    db: Arc<Database>,
}

impl Api {
    /// The app on the database in `dir`, as it starts.
    async fn open(dir: &Path) -> Api {
        let db = Arc::new(Database::open(&dir.join("murmur.db")).unwrap());
        let ctx = CoreContext {
            sound: Default::default(),
            config: Arc::new(Config::parse(Path::new("t.toml"), "").unwrap()),
            db: db.clone(),
            tools: murmur_core::Tools::path_only(),
            listens: Default::default(),
            related: Default::default(),
            catalog: Default::default(),
            artist_order: Default::default(),
            shared_lists: Default::default(),
            parts: Default::default(),
        };
        let none = PlaybackConfig {
            mpv: "/not/here/mpv".into(),
            yt_dlp: "/not/here/yt-dlp".into(),
            ffmpeg: Some("/not/here/ffmpeg".into()),
            ..Default::default()
        };
        let playback = murmur_playback::Playback::start_with(db.clone(), none)
            .await
            .unwrap();
        let modules: Vec<Arc<dyn Module>> = vec![
            Arc::new(playback),
            Arc::new(murmur_playlists::Playlists::start(&ctx).unwrap()),
            Arc::new(murmur_ratings::Ratings::start(&ctx).unwrap()),
            Arc::new(murmur_stats::Stats::start(&ctx)),
        ];
        archive::settle(&db.conn()).unwrap();
        let r = common::as_app(build_router(App {
            ctx,
            modules: Arc::new(modules),
            bin: Arc::new(files::SystemBin),
            key: common::key(),
        }));
        Api { r, db }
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
    async fn remove(&self, id: i64) -> i64 {
        self.ok(
            "DELETE",
            &format!("/tracks/{id}?keep_file=true"),
            Value::Null,
        )
        .await["undo"]
            .as_i64()
            .unwrap()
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
        self.ok("GET", &format!("/playlists/{p}"), Value::Null)
            .await["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["track"]["id"].as_i64().unwrap())
            .collect()
    }
    /// The titles Stats has plays of, one per play.
    async fn in_stats(&self) -> Vec<String> {
        let r = self.ok("GET", "/stats", Value::Null).await;
        let mut out: Vec<String> = r["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                r["songs"][e["song"].as_u64().unwrap() as usize]["title"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        out.sort();
        out
    }
    async fn in_history(&self) -> usize {
        murmur_playback::plays::history(&self.db.conn(), "", 100, 0)
            .unwrap()
            .len()
    }
    fn plays(&self, id: i64) -> u64 {
        murmur_playback::plays::counts_by_track(&self.db.conn())
            .unwrap()
            .get(&id)
            .copied()
            .unwrap_or(0)
    }
    fn rating(&self, id: i64) -> Option<i64> {
        self.db
            .conn()
            .query_row(
                "SELECT rating FROM ratings WHERE track_id = ?1",
                [id],
                |r| r.get(0),
            )
            .ok()
    }
    fn exec(&self, sql: &str) {
        self.db.conn().execute_batch(sql).unwrap();
    }
    fn count(&self, table: &str) -> i64 {
        self.db
            .conn()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }
    fn played(&self, id: Option<i64>, source: &str, url: Option<&str>, title: &str, day: u32) {
        let c = self.db.conn();
        for (table, time, more, values) in [
            (
                "playback_plays",
                "played_at",
                ", kind, listened, heard",
                ", 'play', 60, 190",
            ),
            ("playback_history", "started_at", "", ""),
        ] {
            c.execute(
                &format!(
                    "INSERT INTO {table} ({time}, track_id, source, url, title, artist, duration{more})
                     VALUES (?1, ?2, ?3, ?4, ?5, 'Otuka', 200{values})"
                ),
                params![format!("2026-12-{day:02}T10:00:00Z"), id, source, url, title],
            )
            .unwrap();
        }
    }
    fn imported(&self, id: Option<i64>, title: &str, day: u32) {
        self.db
            .conn()
            .execute(
                "INSERT INTO playback_imported_plays (source, played_at, track_id, artist, title)
                 VALUES ('listenbrainz', ?1, ?2, 'Otuka', ?3)",
                params![format!("2026-11-{day:02}T10:00:00Z"), id, title],
            )
            .unwrap();
    }
    /// Everything about the library, to compare before and after.
    fn dump(&self) -> Vec<String> {
        let conn = self.db.conn();
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT IN ('removed_tracks', 'left_out_files')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let mut out = Vec::new();
        for t in tables {
            let mut st = conn.prepare(&format!("SELECT * FROM {t}")).unwrap();
            let n = st.column_count();
            let rows = st
                .query_map([], |r| {
                    let v: Vec<rusqlite::types::Value> =
                        (0..n).map(|i| r.get(i)).collect::<Result<_, _>>()?;
                    Ok(format!("{t} {v:?}"))
                })
                .unwrap();
            out.extend(rows.map(Result::unwrap));
        }
        out.sort();
        out
    }
}

fn local(db: &Database, title: &str, file: &str) -> i64 {
    tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "local".into(),
            title: title.into(),
            artist: Some("Otuka".into()),
            file_path: Some(file.into()),
            duration: Some(200.0),
            ..Default::default()
        },
    )
    .unwrap()
    .0
    .id
}

const MOON: &str = "https://music.youtube.com/watch?v=mmmmmmmmmmm";

fn stream(db: &Database) -> i64 {
    tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some("mmmmmmmmmmm".into()),
            source_url: Some(MOON.into()),
            title: "Moon".into(),
            artist: Some("Otuka".into()),
            duration: Some(200.0),
            ..Default::default()
        },
    )
    .unwrap()
    .0
    .id
}

/// A library with a file (Tide) and a stream (Moon), both played, rated and
/// in a playlist, and a stream never saved (Rain).
async fn filled(a: &Api) -> (i64, i64, i64) {
    let tide = local(&a.db, "Tide", "C:/Music/tide.flac");
    let moon = stream(&a.db);
    a.played(Some(tide), "local", None, "Tide", 1);
    a.played(Some(tide), "local", None, "Tide", 2);
    a.imported(Some(tide), "Tide", 1);
    // Imported before the song was in the library: known by name only.
    a.imported(None, "tide", 2);
    // Streamed before it was saved, then after.
    a.played(None, "youtube", Some(MOON), "Moon", 3);
    a.played(Some(moon), "youtube", Some(MOON), "Moon", 4);
    a.played(
        None,
        "youtube",
        Some("https://music.youtube.com/watch?v=rrrrrrrrrrr"),
        "Rain",
        5,
    );
    a.exec(&format!(
        "INSERT INTO ratings (track_id, rating, rated_at) VALUES ({tide}, 81, '2026-12-01T00:00:00Z'), ({moon}, 74, '2026-12-02T00:00:00Z');
         INSERT INTO playback_imported_counts (track_id, source, plays) VALUES ({tide}, 'musicbee', 12);"
    ));
    privacy::set_in(
        &mut a.db.conn(),
        privacy::Scope::Scrobble,
        privacy::Kind::Song,
        &[tide.to_string()],
        true,
    )
    .unwrap();
    let p = a.playlist("Gym", &[moon, tide]).await;
    (tide, moon, p)
}

/// As if everything so far happened long ago, and the app started again.
fn a_month_later(a: &Api) {
    a.exec(
        "UPDATE playlists SET created_at = '2025-01-01T00:00:00Z';
            UPDATE removed_tracks SET removed_at = '2026-01-01T00:00:00Z' WHERE archive = 1",
    );
    archive::settle(&a.db.conn()).unwrap();
}

#[tokio::test]
async fn a_removed_song_leaves_stats_and_history_and_undo_puts_it_all_back() {
    let d = tempfile::tempdir().unwrap();
    let a = Api::open(d.path()).await;
    let (tide, moon, p) = filled(&a).await;
    let before = a.dump();
    let stats = a.in_stats().await;
    assert_eq!(stats.len(), 7);

    let undo_tide = a.remove(tide).await;
    let undo_moon = a.remove(moon).await;
    // A stream that was never saved still counts.
    assert_eq!(a.in_stats().await, ["Rain"]);
    assert_eq!(a.in_history().await, 1);
    assert_eq!(a.count("playback_imported_plays"), 0);
    assert_eq!(a.count("privacy_exclusions"), 0);
    assert!(a.in_playlist(p).await.is_empty());

    for t in [undo_moon, undo_tide] {
        a.ok("POST", &format!("/tracks/restore/{t}"), Value::Null)
            .await;
    }
    assert_eq!(a.dump(), before);
    assert_eq!(a.in_stats().await, stats);
}

#[tokio::test]
async fn a_song_added_again_long_after_gets_its_data_back_under_its_new_id() {
    let d = tempfile::tempdir().unwrap();
    let a = Api::open(d.path()).await;
    let (tide, moon, p) = filled(&a).await;
    let (tide_plays, moon_plays) = (a.plays(tide), a.plays(moon));
    assert_eq!((tide_plays, moon_plays), (14, 2));
    a.remove(tide).await;
    a.remove(moon).await;
    a_month_later(&a);
    assert_eq!(a.count("removed_tracks"), 0);
    assert!(d.path().join(archive::FILE).is_file());

    // Other songs, plays and playlist places have their old IDs now.
    let b = local(&a.db, "Other", "C:/Music/other.flac");
    let c = local(&a.db, "Another", "C:/Music/another.flac");
    assert!([b, c].contains(&tide));
    a.playlist("New", &[b, c]).await;
    a.played(Some(b), "local", None, "Other", 20);
    a.played(Some(c), "local", None, "Another", 21);
    assert_eq!((a.rating(b), a.rating(c)), (None, None));

    let moon2 = stream(&a.db);
    let tide2 = local(&a.db, "Tide", "C:/Music/tide.flac");
    assert_eq!((a.rating(tide2), a.rating(moon2)), (Some(81), Some(74)));
    assert_eq!((a.plays(tide2), a.plays(moon2)), (14, 2));
    let mut back = a.in_playlist(p).await;
    back.sort();
    assert_eq!(back, [moon2, tide2]);
    assert!(privacy::is_excluded(&a.db.conn(), Some(tide2)));
    assert!(!privacy::is_excluded(&a.db.conn(), Some(b)));
    assert_eq!((a.plays(b), a.plays(c)), (1, 1));
    assert_eq!(a.in_stats().await.len(), 9);

    // It works again and again, and never doubles a play.
    a.remove(tide2).await;
    assert_eq!(a.in_stats().await.len(), 5);
    let tide3 = local(&a.db, "Tide", "C:/Music/tide.flac");
    assert_eq!((a.rating(tide3), a.plays(tide3)), (Some(81), 14));
    assert_eq!(a.in_stats().await.len(), 9);
}

#[tokio::test]
async fn a_new_playlist_with_a_deleted_ones_id_doesnt_get_its_songs() {
    let d = tempfile::tempdir().unwrap();
    let a = Api::open(d.path()).await;
    let (tide, _, p) = filled(&a).await;
    a.remove(tide).await;
    a_month_later(&a);
    a.ok("DELETE", &format!("/playlists/{p}"), Value::Null)
        .await;
    assert_eq!(a.playlist("Sleep", &[]).await, p);
    let again = local(&a.db, "Tide", "C:/Music/tide.flac");
    assert_eq!(a.rating(again), Some(81));
    assert!(a.in_playlist(p).await.is_empty());
}

#[tokio::test]
async fn only_the_same_song_gets_the_data() {
    let d = tempfile::tempdir().unwrap();
    let a = Api::open(d.path()).await;
    let (tide, ..) = filled(&a).await;
    a.remove(tide).await;
    let song = |title: &str, file: Option<&str>, duration| {
        let new = NewTrack {
            source: if file.is_some() { "local" } else { "youtube" }.into(),
            title: title.into(),
            artist: Some("Otuka".into()),
            file_path: file.map(Into::into),
            duration: Some(duration),
            ..Default::default()
        };
        tracks::insert_or_get(&a.db.conn(), &new).unwrap().0.id
    };
    // Another song at its place, a longer version, a stream with its names.
    for id in [
        song("Sun", Some("C:/Music/tide.flac"), 120.0),
        song("Tide", Some("C:/Music/tide long.flac"), 320.0),
        song("Tide", None, 200.0),
    ] {
        assert_eq!((a.rating(id), a.plays(id)), (None, 0));
    }
    // The file under another name.
    let moved = song("Tide", Some("C:/Music/Otuka/01 Tide.flac"), 200.2);
    assert_eq!(a.rating(moved), Some(81));
}

#[tokio::test]
async fn undo_after_the_song_was_added_again_says_so() {
    let d = tempfile::tempdir().unwrap();
    let a = Api::open(d.path()).await;
    let (tide, ..) = filled(&a).await;
    let undo = a.remove(tide).await;
    let again = local(&a.db, "Tide", "C:/Music/tide.flac");
    assert_eq!(a.rating(again), Some(81));
    let (s, _) = a
        .call("POST", &format!("/tracks/restore/{undo}"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(a.plays(again), 14);
}

#[tokio::test]
async fn taking_back_an_add_keeps_its_plays_as_a_streams() {
    let d = tempfile::tempdir().unwrap();
    let a = Api::open(d.path()).await;
    a.played(None, "youtube", Some(MOON), "Moon", 1);
    let moon = stream(&a.db);
    a.played(Some(moon), "youtube", Some(MOON), "Moon", 2);
    a.ok(
        "DELETE",
        &format!("/tracks/{moon}?undo_add=true"),
        Value::Null,
    )
    .await;
    assert_eq!(a.in_stats().await, ["Moon", "Moon"]);

    // Unless the add had brought archived data back: that goes there again.
    let moon = stream(&a.db);
    a.exec(&format!(
        "INSERT INTO ratings (track_id, rating) VALUES ({moon}, 74)"
    ));
    a.remove(moon).await;
    let moon = stream(&a.db);
    a.ok(
        "DELETE",
        &format!("/tracks/{moon}?undo_add=true"),
        Value::Null,
    )
    .await;
    assert!(a.in_stats().await.is_empty());
    let moon = stream(&a.db);
    assert_eq!((a.rating(moon), a.plays(moon)), (Some(74), 2));
}

#[tokio::test]
async fn a_failure_halfway_loses_nothing() {
    let d = tempfile::tempdir().unwrap();
    let a = Api::open(d.path()).await;
    let (tide, moon, _) = filled(&a).await;

    // The song can't be deleted: nothing about it moved.
    let before = a.dump();
    a.exec("CREATE TRIGGER stop BEFORE DELETE ON tracks BEGIN SELECT RAISE(ABORT, 'no'); END;");
    let (s, _) = a
        .call(
            "DELETE",
            &format!("/tracks/{tide}?keep_file=true"),
            Value::Null,
        )
        .await;
    assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR);
    a.exec("DROP TRIGGER stop;");
    assert_eq!(a.dump(), before);
    assert_eq!(a.count("removed_tracks"), 0);

    // The file can't be written: the data waits in the database.
    a.remove(tide).await;
    a.remove(moon).await;
    a.exec("UPDATE removed_tracks SET removed_at = '2026-01-01T00:00:00Z'");
    let file = d.path().join(archive::FILE);
    std::fs::create_dir(&file).unwrap();
    assert!(archive::settle(&a.db.conn()).is_err());
    assert_eq!(a.count("removed_tracks"), 2);
    std::fs::remove_dir(&file).unwrap();

    // Written to the file, but the app stopped before the database let go.
    a.exec(
        "CREATE TRIGGER stop BEFORE DELETE ON removed_tracks BEGIN SELECT RAISE(ABORT, 'no'); END;",
    );
    assert!(archive::settle(&a.db.conn()).is_err());
    a.exec("DROP TRIGGER stop;");
    assert_eq!(a.count("removed_tracks"), 2);
    let in_file = || -> i64 {
        rusqlite::Connection::open(&file)
            .unwrap()
            .query_row("SELECT COUNT(*) FROM removed_songs", [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(in_file(), 2);
    // In both places it's still one song, now and after the next start.
    archive::settle(&a.db.conn()).unwrap();
    assert_eq!((a.count("removed_tracks"), in_file()), (0, 2));

    // Bringing it back fails: the song is added, and its data stays archived.
    a.exec("CREATE TRIGGER stop BEFORE INSERT ON ratings BEGIN SELECT RAISE(ABORT, 'no'); END;");
    let again = local(&a.db, "Tide", "C:/Music/tide.flac");
    assert_eq!(a.plays(again), 0);
    a.exec("DROP TRIGGER stop;");
    a.remove(again).await;
    let again = local(&a.db, "Tide", "C:/Music/tide.flac");
    assert_eq!((a.rating(again), a.plays(again)), (Some(81), 14));
}

#[tokio::test]
async fn plays_left_by_songs_removed_before_are_archived_once() {
    let d = tempfile::tempdir().unwrap();
    {
        let a = Api::open(d.path()).await;
        let (tide, moon, _) = filled(&a).await;
        let gone = local(&a.db, "Gone", "C:/Music/gone.flac");
        a.played(Some(gone), "local", None, "Gone", 6);
        a.imported(None, "Gone", 6);
        // Downloaded, removed, and streamed since.
        a.played(
            None,
            "local",
            Some("https://soundcloud.com/otuka/dl"),
            "Dl",
            7,
        );
        a.played(
            None,
            "soundcloud",
            Some("https://soundcloud.com/otuka/dl"),
            "Dl",
            8,
        );
        // Removed and added again from the same file: only the link was lost.
        let back = local(&a.db, "Back", "C:/Music/back.flac");
        a.played(None, "local", None, "Back", 9);
        assert_eq!(a.plays(back), 0);
        // A song with these names is here, but it's longer: not touched.
        local(&a.db, "Close", "C:/Music/close.flac");
        a.played(None, "local", None, "Close", 10);
        a.exec(
            "UPDATE playback_plays SET duration = 90 WHERE title = 'Close';
                UPDATE playback_history SET duration = 90 WHERE title = 'Close';",
        );
        // The way removing worked: the snapshot, then the row, and the plays stay.
        for id in [tide, moon] {
            murmur_core::trash::take(&a.db.conn(), id).unwrap();
        }
        a.exec(&format!(
            "UPDATE removed_tracks SET archive = 1, uid = 'u' || id;
             DELETE FROM tracks WHERE id IN ({tide}, {moon}, {gone});
             DELETE FROM settings WHERE key = 'core.archive.leftovers_done';"
        ));
        assert_eq!(a.in_stats().await.len(), 13);
    }
    let a = Api::open(d.path()).await;
    assert_eq!(a.in_stats().await, ["Back", "Close", "Rain"]);
    assert_eq!(a.in_history().await, 3);
    let back = murmur_core::tracks::list(&a.db.conn(), 10).unwrap();
    let back = back.iter().find(|t| t.title == "Back").unwrap().id;
    assert_eq!(a.plays(back), 1);

    // And they come back with their songs, from the week's snapshot or not.
    let tide = local(&a.db, "Tide", "C:/Music/tide.flac");
    let gone = local(&a.db, "Gone", "D:/New place/gone.flac");
    assert_eq!((a.rating(tide), a.plays(tide)), (Some(81), 14));
    assert_eq!(a.plays(gone), 2);

    // Only once: a play that loses its song later isn't an old leftover.
    a.exec("UPDATE playback_plays SET track_id = NULL WHERE title = 'Gone'");
    archive::settle(&a.db.conn()).unwrap();
    assert_eq!(
        a.in_stats().await.iter().filter(|t| *t == "Gone").count(),
        2
    );
}

#[tokio::test]
async fn importing_a_history_again_leaves_archived_plays_out() {
    let d = tempfile::tempdir().unwrap();
    let a = Api::open(d.path()).await;
    let (tide, ..) = filled(&a).await;
    a.remove(tide).await;
    let import = json!({ "source": "listenbrainz", "items": [
        { "played_at": "2026-12-01T10:00:30Z", "artist": "Otuka", "title": "Tide" },
        { "played_at": "2026-11-01T10:00:00Z", "artist": "Otuka", "title": "Tide" },
        { "played_at": "2026-11-20T10:00:00Z", "artist": "Otuka", "title": "Sun" },
    ]});
    for later in [false, true] {
        if later {
            a_month_later(&a);
        }
        let mut dry = import.clone();
        dry["dry_run"] = json!(true);
        let r = a.ok("POST", "/playback/plays/imported/plays", dry).await;
        assert_eq!(
            (&r["added"], &r["already_imported"]),
            (&json!(1), &json!(2)),
            "{r}"
        );
    }
    a.ok("POST", "/playback/plays/imported/plays", import).await;
    assert!(!a.in_stats().await.contains(&"Tide".to_string()));
}

#[tokio::test]
async fn a_backup_carries_the_archive() {
    use murmur_backup::store::{apply_pending, dir_for, snapshot, stage_restore, Kind};
    let d = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let path = d.path().join("murmur.db");
    let made = {
        let a = Api::open(d.path()).await;
        let (tide, moon, _) = filled(&a).await;
        a.remove(tide).await;
        a_month_later(&a);
        a.remove(moon).await;
        snapshot(&path, &dir_for(&path), Kind::Manual, None, None).unwrap()
    };
    // Restored on another computer, where there's no archive file.
    let there = other.path().join("murmur.db");
    stage_restore(&dir_for(&there), Path::new(&made.path)).unwrap();
    apply_pending(&there, None).unwrap().unwrap();
    let a = Api::open(other.path()).await;
    assert!(other.path().join(archive::FILE).is_file());
    assert_eq!(a.count("removed_tracks"), 1);
    assert_eq!(a.in_stats().await, ["Rain"]);
    let tide = local(&a.db, "Tide", "C:/Music/tide.flac");
    let moon = stream(&a.db);
    assert_eq!((a.rating(tide), a.plays(tide)), (Some(81), 14));
    assert_eq!((a.rating(moon), a.plays(moon)), (Some(74), 2));
}

#[tokio::test]
async fn what_is_deleted_from_history_stays_deleted_when_a_removed_song_returns() {
    // In the database for the undo week, then in the archive file.
    for in_file in [false, true] {
        // Undone with the song still in the library, or removed again first.
        for removed_again in [false, true] {
            let d = tempfile::tempdir().unwrap();
            let a = Api::open(d.path()).await;
            let (tide, ..) = filled(&a).await;
            let (history, counted) = (a.in_history().await, a.plays(tide));
            a.remove(tide).await;
            if in_file {
                a_month_later(&a);
            }
            let delete = json!({ "which": "all" });
            let undo = a.ok("POST", "/playback/plays/history/delete", delete).await["undo"].clone();
            let back = local(&a.db, "Tide", "C:/Music/tide.flac");
            assert_eq!(a.in_history().await, 0, "file {in_file}");
            // MusicBee's total has no date and stays.
            assert_eq!(a.plays(back), 12);

            if removed_again {
                a.remove(back).await;
            }
            let restore = json!({ "undo": undo });
            a.ok("POST", "/playback/plays/history/restore", restore)
                .await;
            let again = if removed_again {
                local(&a.db, "Tide", "C:/Music/tide.flac")
            } else {
                back
            };
            assert_eq!(a.in_history().await, history, "file {in_file}");
            assert_eq!(a.plays(again), counted);
        }
    }
}
