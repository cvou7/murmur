//! End-to-end tests of the downloads module against a fake yt-dlp.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur_core::http::{guard, Guard};
use murmur_core::module::BoxFuture;
use murmur_core::other_copy::{self, OtherCopies, Sites};
use murmur_core::{tracks, Database, Module};
use murmur_downloads::{jobs, Downloads, DownloadsConfig, Job, OnAdd, Settings, Status, Submitted};
use serde_json::{json, Value};
use tower::ServiceExt;

struct Env {
    _dir: tempfile::TempDir,
    db_path: PathBuf,
    library: PathBuf,
    cfg: DownloadsConfig,
    work: PathBuf,
}

/// Copies the fake tool under each real tool's name in a temp folder.
fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let fake = Path::new(env!("CARGO_BIN_EXE_fake-yt-dlp"));
    let exe = std::env::consts::EXE_SUFFIX;
    for name in ["yt-dlp", "ffmpeg", "ffprobe", "node"] {
        std::fs::copy(fake, bin.join(format!("{name}{exe}"))).unwrap();
    }
    let library = dir.path().join("library");
    let cfg = DownloadsConfig {
        library_dir: library.clone(),
        yt_dlp: bin.join(format!("yt-dlp{exe}")).display().to_string(),
        ffmpeg: Some(bin.join(format!("ffmpeg{exe}")).display().to_string()),
        node: Some(bin.join(format!("node{exe}")).display().to_string()),
        cookies_file: None,
        max_concurrent: 2,
    };
    Env {
        db_path: dir.path().join("murmur.db"),
        work: dir.path().join("work"),
        library,
        cfg,
        _dir: dir,
    }
}

async fn start(e: &Env) -> (Downloads, Arc<Database>) {
    let db = Arc::new(Database::open(&e.db_path).unwrap());
    let d = Downloads::start_with(db.clone(), e.cfg.clone(), e.work.clone())
        .await
        .unwrap();
    (d, db)
}

async fn wait_finished(d: &Downloads, id: i64) -> Job {
    for _ in 0..400 {
        let j = d.job(id).unwrap().unwrap();
        if matches!(j.status, Status::Done | Status::Failed) {
            return j;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("job {id} did not finish");
}

fn queued(s: Submitted) -> Job {
    match s {
        Submitted::Queued(j) => j,
        other => panic!("expected a queued job, got {other:?}"),
    }
}

#[tokio::test]
async fn downloads_once_per_song_whatever_the_url() {
    let e = env();
    let (d, db) = start(&e).await;
    d.tools_checked().await;
    assert!(d.tool_report().ok, "{:?}", d.tool_report().problems);

    // YouTube: tracking parameters are gone before the job is created.
    let job = queued(
        d.submit("https://youtu.be/AAAAAAAAAAA?si=tracking")
            .await
            .unwrap(),
    );
    assert_eq!(job.url, "https://www.youtube.com/watch?v=AAAAAAAAAAA");
    let job = wait_finished(&d, job.id).await;
    assert_eq!(job.status, Status::Done, "{:?}", job.error);
    assert!(!job.duplicate);
    assert_eq!(job.progress, Some(1.0));
    assert_eq!(job.downloaded_bytes, job.total_bytes);
    let track = tracks::get(&db.conn(), job.track_id.unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(track.source, "youtube");
    assert_eq!(track.source_id.as_deref(), Some("AAAAAAAAAAA"));
    assert_eq!(track.format.as_deref(), Some("opus"));
    assert_eq!(track.artist.as_deref(), Some("Artist"));
    // The site's picture is kept with the song, not only inside the file.
    assert_eq!(
        track.cover_url.as_deref(),
        Some("https://i.ytimg.com/vi/AAAAAAAAAAA/maxresdefault.jpg")
    );
    let file = PathBuf::from(track.file_path.clone().unwrap());
    assert!(file.starts_with(&e.library) && file.is_file(), "{file:?}");
    let raw: String = db
        .conn()
        .query_row(
            "SELECT raw_metadata FROM tracks WHERE id = ?1",
            [track.id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(raw.contains("\"uploader\"") && !raw.contains("formats"));

    // The same video through YouTube Music is answered from the archive, no job.
    match d
        .submit("https://music.youtube.com/watch?v=AAAAAAAAAAA&si=other")
        .await
        .unwrap()
    {
        Submitted::AlreadyDownloaded(t) => assert_eq!(t.id, track.id),
        other => panic!("expected the existing track, got {other:?}"),
    }

    // SoundCloud: the ID is only known after yt-dlp reads the link, so a short
    // link to a song we have ends as a duplicate job pointing at the same track.
    let sc = wait_finished(
        &d,
        queued(
            d.submit("https://soundcloud.com/Artist/Song?si=1&utm_source=x")
                .await
                .unwrap(),
        )
        .id,
    )
    .await;
    assert_eq!(sc.status, Status::Done, "{:?}", sc.error);
    let short = wait_finished(
        &d,
        queued(d.submit("https://on.soundcloud.com/xyz123").await.unwrap()).id,
    )
    .await;
    assert_eq!(short.status, Status::Done);
    assert!(short.duplicate);
    assert_eq!(short.track_id, sc.track_id);
    // And the long link again is caught before queueing.
    assert!(matches!(
        d.submit("https://soundcloud.com/artist/song")
            .await
            .unwrap(),
        Submitted::AlreadyDownloaded(_)
    ));

    assert_eq!(tracks::list(&db.conn(), 100).unwrap().len(), 2);
    assert_eq!(std::fs::read_dir(&e.library).unwrap().count(), 2);
}

#[tokio::test]
async fn downloading_a_streaming_entry_fills_it_in_place() {
    let e = env();
    let (d, db) = start(&e).await;
    // Added from search: no file yet, title and cover from the search result.
    let (entry, _) = tracks::insert_or_get(
        &db.conn(),
        &tracks::NewTrack {
            source: "soundcloud".into(),
            source_id: Some("1001".into()),
            source_url: Some("https://soundcloud.com/artist/song".into()),
            title: "Song as shown in search".into(),
            cover_url: Some("https://i1.sndcdn.com/a-t300x300.jpg".into()),
            ..Default::default()
        },
    )
    .unwrap();
    // Being in the library without a file doesn't count as downloaded.
    let job = queued(
        d.submit("https://soundcloud.com/artist/song")
            .await
            .unwrap(),
    );
    let job = wait_finished(&d, job.id).await;
    assert_eq!(job.status, Status::Done, "{:?}", job.error);
    assert!(!job.duplicate);
    assert_eq!(job.track_id, Some(entry.id));
    let t = tracks::get(&db.conn(), entry.id).unwrap().unwrap();
    assert_eq!(t.title, "Song as shown in search");
    assert_eq!(t.artist.as_deref(), Some("sc artist"));
    assert!(t.file_path.is_some_and(|f| Path::new(&f).is_file()));
    assert_eq!(tracks::count(&db.conn()).unwrap(), 1);
    // Now it is downloaded.
    assert!(matches!(
        d.submit("https://soundcloud.com/artist/song")
            .await
            .unwrap(),
        Submitted::AlreadyDownloaded(_)
    ));
}

#[tokio::test]
async fn a_song_whose_file_was_deleted_downloads_again_with_fresh_names() {
    let e = env();
    let (d, db) = start(&e).await;
    let job = queued(d.submit("https://youtu.be/AAAAAAAAAAA").await.unwrap());
    let job = wait_finished(&d, job.id).await;
    assert_eq!(job.status, Status::Done, "{:?}", job.error);
    let id = job.track_id.unwrap();
    // Names from an older download, then the user deletes the file.
    tracks::rename(&db.conn(), id, "Old title", Some("Old artist")).unwrap();
    let old = tracks::get(&db.conn(), id).unwrap().unwrap();
    assert!(!old.file_missing);
    std::fs::remove_file(old.file_path.as_deref().unwrap()).unwrap();
    let gone = tracks::get(&db.conn(), id).unwrap().unwrap();
    assert!(gone.file_missing);

    // Auto-organize dealt with the old file.
    db.conn()
        .execute_batch(&format!(
            "CREATE TABLE organize_seen (track_id INTEGER PRIMARY KEY);
             INSERT INTO organize_seen VALUES ({id});"
        ))
        .unwrap();

    // Not "already downloaded": it's queued and fills in the same song.
    let again = queued(
        d.submit("https://www.youtube.com/watch?v=AAAAAAAAAAA")
            .await
            .unwrap(),
    );
    let again = wait_finished(&d, again.id).await;
    assert_eq!(again.status, Status::Done, "{:?}", again.error);
    assert!(!again.duplicate);
    assert_eq!(again.track_id, Some(id));
    let t = tracks::get(&db.conn(), id).unwrap().unwrap();
    assert!(!t.file_missing);
    assert!(t
        .file_path
        .as_deref()
        .is_some_and(|f| Path::new(f).is_file()));
    let seen: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM organize_seen", [], |r| r.get(0))
        .unwrap();
    assert_eq!(seen, 0, "the new file is organized like any new download");
    // The site's names, not the old ones; the old ones are the job's "before".
    assert_ne!(t.title, "Old title");
    assert_eq!(t.artist.as_deref(), Some("Artist"));
    assert_eq!(tracks::count(&db.conn()).unwrap(), 1);
    assert!(matches!(
        d.submit("https://youtu.be/AAAAAAAAAAA").await.unwrap(),
        Submitted::AlreadyDownloaded(_)
    ));
}

#[tokio::test]
async fn on_add_setting_defaults_to_ask_and_persists() {
    let e = env();
    let (d, _db) = start(&e).await;
    assert_eq!(d.settings().unwrap().on_add, OnAdd::Ask);
    d.set_settings(Settings {
        on_add: OnAdd::Never,
    })
    .unwrap();
    drop(d);
    let (d, _db) = start(&e).await;
    assert_eq!(d.settings().unwrap().on_add, OnAdd::Never);

    let app = axum::Router::new().nest("/api/downloads", d.router());
    let res = app
        .clone()
        .oneshot(
            Request::put("/api/downloads/settings")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"on_add":"sometimes"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let res = app
        .oneshot(
            Request::put("/api/downloads/settings")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"on_add":"always"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(d.settings().unwrap().on_add, OnAdd::Always);
}

#[tokio::test]
async fn failed_job_keeps_yt_dlp_error() {
    let e = env();
    let (d, _db) = start(&e).await;
    let job = queued(
        d.submit("https://www.youtube.com/watch?v=failfailfai")
            .await
            .unwrap(),
    );
    let job = wait_finished(&d, job.id).await;
    assert_eq!(job.status, Status::Failed);
    assert_eq!(
        job.error.as_deref(),
        Some("ERROR: [youtube] failfailfai: Video unavailable")
    );
}

#[tokio::test]
async fn job_running_at_shutdown_is_resumed_on_start() {
    let e = env();
    {
        // A previous run that stopped mid-download.
        let db = Database::open(&e.db_path).unwrap();
        db.migrate("downloads", jobs::MIGRATIONS).unwrap();
        let c = db.conn();
        jobs::create(&c, "https://www.youtube.com/watch?v=BBBBBBBBBBB").unwrap();
        let j = jobs::claim_next(&c).unwrap().unwrap();
        assert_eq!(j.status, Status::Downloading);
    }
    let (d, _db) = start(&e).await;
    let job = wait_finished(&d, 1).await;
    assert_eq!(job.status, Status::Done, "{:?}", job.error);
    assert_eq!(job.attempts, 2);
}

#[tokio::test]
async fn http_api_validates_and_guards() {
    let e = env();
    let (d, _db) = start(&e).await;
    let key = murmur_core::AppKey::generate().unwrap();
    let app = axum::Router::new()
        .nest("/api/downloads", d.router())
        .layer(axum::middleware::from_fn_with_state(
            Guard::new(8643, &[], key.clone()),
            guard,
        ));

    let post = |body: &str, origin: Option<&str>| {
        let mut b = Request::post("/api/downloads")
            .header("host", "127.0.0.1:8643")
            .header(murmur_core::http::KEY_HEADER, key.whole())
            .header("content-type", "application/json");
        if let Some(o) = origin {
            b = b.header("origin", o);
        }
        b.body(Body::from(body.to_string())).unwrap()
    };

    let r = app
        .clone()
        .oneshot(post(r#"{"url":"https://example.com/x"}"#, None))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    let r = app
        .clone()
        .oneshot(post(r#"{"url":"x","cmd":"calc"}"#, None))
        .await
        .unwrap();
    assert_eq!(
        r.status(),
        StatusCode::BAD_REQUEST,
        "unknown fields are refused"
    );

    // A web page in the user's browser can't use the server.
    let r = app
        .clone()
        .oneshot(post(
            r#"{"url":"https://youtu.be/CCCCCCCCCCC"}"#,
            Some("https://evil.example"),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    // Nor through DNS rebinding.
    let req = Request::get("/api/downloads/jobs")
        .header("host", "evil.example:8643")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    let r = app
        .clone()
        .oneshot(post(r#"{"url":"https://youtu.be/CCCCCCCCCCC?si=x"}"#, None))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::ACCEPTED);

    let req = Request::get("/api/downloads/jobs")
        .header("host", "localhost:8643")
        .header(murmur_core::http::KEY_HEADER, key.whole())
        .body(Body::empty())
        .unwrap();
    let r = app.oneshot(req).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let body = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        v["jobs"][0]["url"],
        "https://www.youtube.com/watch?v=CCCCCCCCCCC"
    );
}

#[tokio::test]
async fn names_are_cleaned_with_undo_and_suggestions() {
    use murmur_downloads::cleanup::{Action, Current, SuggestionState};
    let e = env();
    let (d, db) = start(&e).await;

    // A channel's music video: cleaned on its own.
    let job = queued(
        d.submit("https://www.youtube.com/watch?v=cleanmeup01")
            .await
            .unwrap(),
    );
    let job = wait_finished(&d, job.id).await;
    assert_eq!(job.status, Status::Done, "{:?}", job.error);
    let t = tracks::get(&db.conn(), job.track_id.unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(
        (t.title.as_str(), t.artist.as_deref()),
        ("Clean Me", Some("The Artist"))
    );
    let ch = job.names.clone().expect("the change is kept");
    assert_eq!(
        ch.original.title.as_deref(),
        Some("The Artist - Clean Me (Official Video) [HD]")
    );
    assert_eq!(ch.suggestion, None);

    let (job, t) = d.act_on_names(job.id, Action::Undo).unwrap();
    assert_eq!(job.names.as_ref().unwrap().current, Current::Original);
    assert_eq!(t.title, "The Artist - Clean Me (Official Video) [HD]");
    assert_eq!(t.artist.as_deref(), Some("TheArtistVEVO"));
    assert!(
        d.act_on_names(job.id, Action::Undo).is_err(),
        "nothing left to undo"
    );

    // Someone else's upload: only a suggestion.
    let job = queued(
        d.submit("https://www.youtube.com/watch?v=repostsong1")
            .await
            .unwrap(),
    );
    let job = wait_finished(&d, job.id).await;
    let t = tracks::get(&db.conn(), job.track_id.unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(t.title, "Somebody - Their Song (prod. x)");
    assert_eq!(t.artist.as_deref(), Some("Reposter"));
    let s = job.names.as_ref().unwrap().suggestion.clone().unwrap();
    assert_eq!(
        (s.title.as_str(), s.artists.clone()),
        ("Their Song (prod. x)", vec!["Somebody".to_string()])
    );

    let (job, t) = d.act_on_names(job.id, Action::Apply).unwrap();
    assert_eq!(
        (t.title.as_str(), t.artist.as_deref()),
        ("Their Song (prod. x)", Some("Somebody"))
    );
    assert_eq!(job.names.as_ref().unwrap().current, Current::Suggestion);
    let (_, t) = d.act_on_names(job.id, Action::Undo).unwrap();
    assert_eq!(t.artist.as_deref(), Some("Reposter"));
    let (job, _) = d.act_on_names(job.id, Action::Dismiss).unwrap();
    assert_eq!(
        job.names.unwrap().suggestion_state,
        Some(SuggestionState::Dismissed)
    );

    // A song already clean keeps nothing.
    let job = queued(
        d.submit("https://www.youtube.com/watch?v=plainsong01")
            .await
            .unwrap(),
    );
    let job = wait_finished(&d, job.id).await;
    assert!(job.names.is_none());
}

#[tokio::test]
async fn a_download_never_lands_on_a_file_already_in_the_library() {
    let e = env();
    // The user's file (the old script's, say) with the very name yt-dlp would use.
    std::fs::create_dir_all(&e.library).unwrap();
    let theirs = e
        .library
        .join("Artist - Song BBBBBBBBBBB [BBBBBBBBBBB].opus");
    std::fs::write(&theirs, b"the user's file").unwrap();
    let modified = std::fs::metadata(&theirs).unwrap().modified().unwrap();

    let (d, db) = start(&e).await;
    let job = queued(
        d.submit("https://www.youtube.com/watch?v=BBBBBBBBBBB")
            .await
            .unwrap(),
    );
    let job = wait_finished(&d, job.id).await;
    assert_eq!(job.status, Status::Done, "{:?}", job.error);

    assert_eq!(std::fs::read(&theirs).unwrap(), b"the user's file");
    assert_eq!(
        std::fs::metadata(&theirs).unwrap().modified().unwrap(),
        modified
    );
    let track = tracks::get(&db.conn(), job.track_id.unwrap())
        .unwrap()
        .unwrap();
    let ours = e
        .library
        .join("Artist - Song BBBBBBBBBBB [BBBBBBBBBBB] (2).opus");
    assert_eq!(
        track.file_path.as_deref(),
        Some(ours.display().to_string().as_str())
    );
    assert!(murmur_core::files::is_owned(&db.conn(), &ours));
    assert!(!murmur_core::files::is_recorded(&db.conn(), &theirs));
    // Murmur's work copy is gone.
    let left: Vec<_> = std::fs::read_dir(e.work.join("incoming"))
        .map(|r| r.flatten().collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
}

/// Answers like YouTube Music and SoundCloud for one age-restricted song.
struct OtherSites {
    on_soundcloud: bool,
}

impl Sites for OtherSites {
    fn player(&self, id: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move {
            Ok(json!({ "contents": [{ "playlistPanelVideoRenderer": {
                "videoId": id,
                "title": { "runs": [{ "text": "Late Night" }] },
                "longBylineText": { "runs": [{ "text": "The Artist" }] },
                "lengthText": { "runs": [{ "text": "3:20" }] },
            }}]}))
        })
    }

    fn songs(&self, _: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { Ok(json!({})) })
    }

    fn soundcloud(&self, _: PathBuf, _: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        let title = if self.on_soundcloud {
            "Late Night"
        } else {
            "Late Night (Sped Up)"
        };
        Box::pin(async move {
            Ok(json!({ "entries": [{
                "title": title, "uploader": "The Artist", "duration": 200.4,
                "webpage_url": "https://soundcloud.com/artist/song",
            }]}))
        })
    }
}

#[tokio::test]
async fn an_age_restricted_song_downloads_from_an_exact_copy() {
    let e = env();
    let (d, db) = start(&e).await;
    d.use_copies(OtherCopies::with_sites(
        db.clone(),
        Arc::new(OtherSites {
            on_soundcloud: true,
        }),
    ));
    let link = "https://www.youtube.com/watch?v=agegated001";
    let job = queued(d.submit(link).await.unwrap());
    let job = wait_finished(&d, job.id).await;
    assert_eq!(job.status, Status::Done, "{:?}", job.error);
    assert_eq!(job.copy_from.as_deref(), Some("SoundCloud"));
    // Saved as the song that was asked for, not as the copy.
    let t = tracks::get(&db.conn(), job.track_id.unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(t.source, "youtube");
    assert_eq!(t.source_id.as_deref(), Some("agegated001"));
    assert_eq!(t.source_url.as_deref(), Some(link));
    assert_eq!(t.title, "Late Night");
    assert_eq!(t.artist.as_deref(), Some("The Artist"));
}

#[tokio::test]
async fn an_age_restricted_song_with_no_exact_copy_says_so() {
    let e = env();
    let (d, db) = start(&e).await;
    d.use_copies(OtherCopies::with_sites(
        db.clone(),
        Arc::new(OtherSites {
            on_soundcloud: false,
        }),
    ));
    let job = queued(
        d.submit("https://www.youtube.com/watch?v=agegated001")
            .await
            .unwrap(),
    );
    let job = wait_finished(&d, job.id).await;
    assert_eq!(job.status, Status::Failed);
    assert_eq!(job.error.as_deref(), Some(other_copy::NO_COPY));
    assert_eq!(tracks::count(&db.conn()).unwrap(), 0);
}
