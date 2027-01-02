//! The phone apps module as a phone reaches it: over the
//! network, next to the modules it borrows playlists, ratings and plays from.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::http::Request;
use murmur::{build_router, App};
use murmur_core::listens::ListenEvent;
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{Config, CoreContext, Database, Module};
use serde_json::{json, Value};
use tower::ServiceExt;

struct Setup {
    api: axum::Router,
    db: Arc<Database>,
    ctx: CoreContext,
    phones: murmur_subsonic::Subsonic,
    http: reqwest::Client,
    port: u16,
    dir: tempfile::TempDir,
    password: String,
}

/// A second of silence, as a real file.
fn wav(path: &Path) {
    let data = vec![0u8; 16_000];
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, 1, 0]); // PCM, one channel
    out.extend(8000u32.to_le_bytes());
    out.extend(16_000u32.to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    std::fs::write(path, out).unwrap();
}

async fn setup() -> Setup {
    setup_with("").await
}

/// `more` goes at the end of the config; `DIR` in it is the test's folder.
async fn setup_with(more: &str) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().display().to_string().replace('\\', "/");
    let toml = format!(
        "[server]\ndata_dir = '{data}'\n{}",
        more.replace("DIR", &data)
    );
    let config = Arc::new(Config::parse(Path::new("t.toml"), &toml).unwrap());
    let db = Arc::new(Database::open_in_memory().unwrap());
    let ctx = CoreContext {
        config,
        db: db.clone(),
        tools: murmur_core::Tools::path_only(),
        listens: Default::default(),
        related: Default::default(),
        sound: Default::default(),
        catalog: Default::default(),
        artist_order: Default::default(),
        shared_lists: Default::default(),
        parts: Default::default(),
    };
    let phones = murmur_subsonic::Subsonic::start(&ctx).unwrap();
    let modules: Vec<Arc<dyn Module>> = vec![
        Arc::new(murmur_playback::Playback::start(&ctx).await.unwrap()),
        Arc::new(murmur_playlists::Playlists::start(&ctx).unwrap()),
        Arc::new(murmur_ratings::Ratings::start(&ctx).unwrap()),
        Arc::new(murmur_autoplaylists::AutoPlaylists::start(&ctx).unwrap()),
        Arc::new(phones.clone()),
    ];
    let api = build_router(App {
        ctx: ctx.clone(),
        modules: Arc::new(modules),
        bin: Arc::new(murmur_core::files::SystemBin),
        key: common::key(),
    });
    phones.open(api.clone(), common::key()).await;
    let api = common::as_app(api);
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    Setup {
        api,
        db,
        ctx,
        phones,
        http: reqwest::Client::builder().no_proxy().build().unwrap(),
        port,
        dir,
        password: String::new(),
    }
}

impl Setup {
    /// One of Murmur's own routes.
    async fn own(&self, method: &str, uri: &str, body: Value) -> Value {
        let host = format!("127.0.0.1:{}", self.ctx.config.port);
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header("host", host)
            .header("content-type", "application/json")
            .body(match body {
                Value::Null => Body::empty(),
                b => Body::from(b.to_string()),
            })
            .unwrap();
        let res = self.api.clone().oneshot(req).await.unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    }

    async fn turn_on(&mut self) -> Value {
        let b = json!({ "enabled": true, "port": self.port });
        let v = self.own("PUT", "/api/subsonic/settings", b).await;
        assert_eq!(v["listening"], true, "{v}");
        self.password = v["password"].as_str().unwrap().to_string();
        v
    }

    fn url(&self, method: &str, more: &str) -> String {
        let salt = "c19b2d";
        let token = format!("{:x}", md5::compute(format!("{}{salt}", self.password)));
        format!(
            "http://127.0.0.1:{}/rest/{method}.view?u=murmur&t={token}&s={salt}&v=1.13.0&c=Test&f=json&{more}",
            self.port
        )
    }

    async fn ask(&self, method: &str, more: &str) -> Value {
        let r = self.http.get(self.url(method, more)).send().await.unwrap();
        r.json::<Value>().await.unwrap()["subsonic-response"].take()
    }

    async fn ok(&self, method: &str, more: &str) -> Value {
        let v = self.ask(method, more).await;
        assert_eq!(v["status"], "ok", "{method} {more}: {v}");
        v
    }

    async fn fails(&self, method: &str, more: &str, code: u32) {
        let v = self.ask(method, more).await;
        assert_eq!(v["error"]["code"], code, "{method} {more}: {v}");
    }

    fn file(&self, name: &str) -> PathBuf {
        let p = self.dir.path().join(name);
        wav(&p);
        p
    }

    fn song(&self, title: &str, album: Option<&str>, file: Option<&Path>) -> i64 {
        let t = NewTrack {
            source: "local".into(),
            title: title.into(),
            artist: Some("Otuka".into()),
            album: album.map(str::to_string),
            file_path: file.map(|p| p.display().to_string()),
            duration: Some(180.0),
            ..Default::default()
        };
        tracks::insert_or_get(&self.db.conn(), &t).unwrap().0.id
    }

    /// The song titles in a playlist, as the app gets them.
    async fn titles(&self, id: &str) -> Vec<String> {
        let v = self.ok("getPlaylist", &format!("id={id}")).await;
        let entries = v["playlist"]["entry"].as_array().unwrap();
        entries
            .iter()
            .map(|e| e["title"].as_str().unwrap().to_string())
            .collect()
    }
}

#[tokio::test]
async fn off_until_turned_on_and_only_with_the_password() {
    let mut s = setup().await;
    let v = s.own("GET", "/api/subsonic", Value::Null).await;
    assert_eq!(v["enabled"], false);
    assert_eq!(v["listening"], false);
    assert_eq!(v["reach"], "home");
    let v = s.turn_on().await;
    assert!(s.password.len() >= 16, "it makes a password: {v}");
    s.ok("ping", "").await;

    // Without one, or with another, nothing is told.
    let base = format!("http://127.0.0.1:{}", s.port);
    for more in ["", "u=murmur", "u=murmur&p=wrong", "u=murmur&p="] {
        let url = format!("{base}/rest/getArtists?f=json&{more}");
        let v: Value = s.http.get(url).send().await.unwrap().json().await.unwrap();
        assert_eq!(v["subsonic-response"]["status"], "failed", "{more}");
    }
    // Murmur's own routes aren't served here.
    for path in ["/api/tracks", "/api/subsonic", "/api/health"] {
        let r = s.http.get(format!("{base}{path}")).send().await.unwrap();
        assert_eq!(r.status(), 404, "{path}");
        // Nor to someone who got hold of the app's key: this isn't its door.
        let key = common::key();
        let r = s
            .http
            .get(format!("{base}{path}?murmur_key={}", key.address()))
            .header("x-murmur-key", key.whole());
        assert_eq!(r.send().await.unwrap().status(), 404, "{path}");
    }
    // The key opens nothing without the password, and is never passed on.
    let r = s
        .http
        .get(format!("{base}/rest/getPlaylists?f=json&u=murmur"))
        .header("x-murmur-key", common::key().whole());
    let r = r.send().await.unwrap().text().await.unwrap();
    assert!(r.contains("failed"), "{r}");
    for (method, more) in [("getPlaylists", ""), ("getAlbumList2", "type=newest")] {
        let r = s.http.get(s.url(method, more)).send().await.unwrap();
        let said = format!("{:?} {}", r.headers().clone(), r.text().await.unwrap());
        assert!(!said.contains(common::key().address()), "{said}");
    }
    // Something in between hides where the request is from.
    let passed = s
        .http
        .get(s.url("ping", ""))
        .header("X-Forwarded-For", "8.8.8.8");
    assert_eq!(passed.send().await.unwrap().status(), 403);

    // A short password isn't taken, and a new one replaces the old.
    let v = s
        .own(
            "PUT",
            "/api/subsonic/settings",
            json!({"password": "short"}),
        )
        .await;
    assert!(v["error"].is_string(), "{v}");
    s.own("POST", "/api/subsonic/password", Value::Null).await;
    s.fails("ping", "", 40).await;

    let off = json!({ "enabled": false });
    s.own("PUT", "/api/subsonic/settings", off).await;
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let fresh = reqwest::Client::builder().no_proxy().build().unwrap();
    assert!(fresh.get(format!("{base}/")).send().await.is_err());
}

#[tokio::test]
async fn a_port_in_use_is_said() {
    let s = setup().await;
    let taken = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let b = json!({ "enabled": true, "port": port });
    let v = s.own("PUT", "/api/subsonic/settings", b).await;
    assert_eq!(v["listening"], false);
    assert!(v["problem"].as_str().unwrap().contains("Another program"));
}

#[tokio::test]
async fn browse_and_play_without_touching_the_file() {
    let mut s = setup().await;
    let file = s.file("one.wav");
    let before = std::fs::read(&file).unwrap();
    let one = s.song("One", Some("First"), Some(&file));
    let gone = s.dir.path().join("gone.wav");
    s.song("Gone", Some("First"), Some(&gone));
    s.turn_on().await;

    let v = s.ok("getArtists", "").await;
    let artist = &v["artists"]["index"][0]["artist"][0];
    assert_eq!(artist["name"], "Otuka");
    let v = s
        .ok(
            "getArtist",
            &format!("id={}", artist["id"].as_str().unwrap()),
        )
        .await;
    let album = v["artist"]["album"][0]["id"].as_str().unwrap().to_string();
    let v = s.ok("getAlbum", &format!("id={album}")).await;
    // The song with no file and no link can't be played, so it isn't offered.
    assert_eq!(v["album"]["songCount"], 1);
    let song = &v["album"]["song"][0];
    assert_eq!(song["id"], format!("tr-{one}"));
    assert!(!song["path"].as_str().unwrap().contains("one.wav"));

    let url = s.url("stream", &format!("id=tr-{one}"));
    let whole = s.http.get(&url).send().await.unwrap();
    assert_eq!(whole.headers()["content-type"], "audio/wav");
    assert_eq!(whole.bytes().await.unwrap(), before);
    let part = s.http.get(&url).header("Range", "bytes=10-19");
    let part = part.send().await.unwrap();
    assert_eq!(part.status(), 206);
    assert_eq!(
        part.headers()["content-range"],
        format!("bytes 10-19/{}", before.len())
    );
    assert_eq!(part.bytes().await.unwrap(), before[10..20]);
    let head = s.http.head(&url).send().await.unwrap();
    assert_eq!(
        head.headers()["content-length"],
        before.len().to_string().as_str()
    );
    s.fails("getSong", "id=tr-999", 70).await;
    s.fails("deleteUser", "username=x", 0).await;
    assert_eq!(std::fs::read(&file).unwrap(), before);

    // POST with a form, as the formPost extension has it.
    let url = s.url("search3", "");
    let (base, query) = url.split_once('?').unwrap();
    let r = s
        .http
        .post(base)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(format!("{query}query=one"));
    let v: Value = r.send().await.unwrap().json().await.unwrap();
    assert_eq!(
        v["subsonic-response"]["searchResult3"]["song"][0]["title"],
        "One"
    );
}

#[tokio::test]
async fn playlists_change_through_murmurs_own_rules() {
    let mut s = setup().await;
    let mut ids = Vec::new();
    for t in ["A", "B", "C", "D"] {
        let f = s.file(&format!("{t}.wav"));
        ids.push(s.song(t, None, Some(&f)));
    }
    let hidden = s.song("Hidden", None, None);
    s.turn_on().await;
    let songs = |of: &[i64]| -> String { of.iter().map(|i| format!("&songId=tr-{i}")).collect() };
    let v = s
        .ok("createPlaylist", &format!("name=Gym{}", songs(&ids[..3])))
        .await;
    let id = v["playlist"]["id"].as_str().unwrap().to_string();
    assert_eq!(v["playlist"]["songCount"], 3);
    assert_eq!(s.titles(&id).await, ["A", "B", "C"]);

    // A song phones can't see is never dropped, whatever they send.
    let n = id.trim_start_matches("pl-").to_string();
    let add = json!({ "track_ids": [hidden] });
    s.own("POST", &format!("/api/playlists/{n}/tracks"), add)
        .await;
    s.ok(
        "createPlaylist",
        &format!("playlistId={id}{}", songs(&[ids[2], ids[0], ids[3]])),
    )
    .await;
    assert_eq!(s.titles(&id).await, ["C", "A", "D"]);
    let v = s
        .own("GET", &format!("/api/playlists/{n}"), Value::Null)
        .await;
    assert_eq!(v["entries"].as_array().unwrap().len(), 4);
    assert_eq!(v["entries"][2]["track"]["title"], "Hidden");

    // Places mean the list the app was shown, even when it's changed since.
    let first = v["entries"][0]["entry_id"].as_i64().unwrap();
    let gone = json!({ "entry_ids": [first] });
    s.own("POST", &format!("/api/playlists/{n}/entries/remove"), gone)
        .await;
    s.ok(
        "updatePlaylist",
        &format!(
            "playlistId={id}&songIndexToRemove=1&songIdToAdd=tr-{}&name=Run&comment=Fast",
            ids[1]
        ),
    )
    .await;
    assert_eq!(s.titles(&id).await, ["D", "B"]);
    let v = s.ok("getPlaylists", "").await;
    let p = &v["playlists"]["playlist"][0];
    assert_eq!((&p["name"], &p["comment"]), (&json!("Run"), &json!("Fast")));
    s.fails(
        "updatePlaylist",
        &format!("playlistId={id}&songIndexToRemove=9"),
        0,
    )
    .await;

    // Auto playlists are shown and can't be changed.
    let spec = json!({
        "name": "Everything", "match_all": true, "sort": "title",
        "rules": [{ "field": "title", "op": "contains", "value": "a" }],
    });
    let made = s.own("POST", "/api/autoplaylists", spec).await;
    let auto = format!("ap-{}", made["id"].as_i64().expect("made"));
    assert_eq!(s.titles(&auto).await, ["A"]);
    let v = s.ok("getPlaylists", "").await;
    assert_eq!(v["playlists"]["playlist"][1]["readonly"], true);
    s.fails("deletePlaylist", &format!("id={auto}"), 50).await;
    s.ok("deletePlaylist", &format!("id={id}")).await;
    s.fails("getPlaylist", &format!("id={id}"), 70).await;
}

#[tokio::test]
async fn ratings_hearts_and_plays() {
    let mut s = setup().await;
    let f = s.file("a.wav");
    let id = s.song("A", Some("First"), Some(&f));
    s.turn_on().await;
    let rating = |v: &Value| v["ratings"][0]["rating"].clone();

    s.own(
        "POST",
        "/api/ratings",
        json!({ "track_ids": [id], "rating": 7.4 }),
    )
    .await;
    let v = s.ok("getSong", &format!("id=tr-{id}")).await;
    assert_eq!(v["song"]["userRating"], 4);
    // The same stars sent back don't round a finer rating.
    s.ok("setRating", &format!("id=tr-{id}&rating=4")).await;
    let v = s.own("GET", "/api/ratings", Value::Null).await;
    assert_eq!(rating(&v), 7.4);
    s.ok("setRating", &format!("id=tr-{id}&rating=5")).await;
    let v = s.own("GET", "/api/ratings", Value::Null).await;
    assert_eq!(rating(&v), 10.0);
    s.ok("setRating", &format!("id=tr-{id}&rating=0")).await;
    let v = s.ok("getSong", &format!("id=tr-{id}")).await;
    assert!(v["song"]["userRating"].is_null());

    s.ok("star", &format!("id=tr-{id}")).await;
    let v = s.ok("getStarred2", "").await;
    assert_eq!(v["starred2"]["song"][0]["title"], "A");
    s.ok("unstar", &format!("id=tr-{id}")).await;
    let v = s.ok("getStarred2", "").await;
    assert_eq!(v["starred2"]["song"], json!([]));

    // "Now playing" isn't a play; a play sent twice is one; Last.fm hears it.
    let mut heard = s.ctx.listens.subscribe();
    s.ok("scrobble", &format!("id=tr-{id}&submission=false"))
        .await;
    let v = s.ok("getNowPlaying", "").await;
    assert_eq!(v["nowPlaying"]["entry"][0]["title"], "A");
    let play = format!("id=tr-{id}&time=1766592000000&submission=true");
    s.ok("scrobble", &play).await;
    s.ok("scrobble", &play).await;
    let v = s.own("GET", "/api/playback/plays", Value::Null).await;
    assert_eq!(v["plays"].as_array().unwrap().len(), 1);
    assert_eq!(v["plays"][0]["played_at"], "2025-12-24T16:00:00Z");
    match heard.try_recv().unwrap() {
        ListenEvent::Played(l) => assert_eq!((l.track_id, l.started), (Some(id), 1766592000)),
        e => panic!("{e:?}"),
    }
    assert!(heard.try_recv().is_err());
    let v = s.ok("getSong", &format!("id=tr-{id}")).await;
    assert_eq!(v["song"]["playCount"], 1);
    s.phones.shutdown().await;
}

/// A site that puts one song beside any other.
struct Beside(&'static str);

impl murmur_core::related::Related for Beside {
    fn related<'a>(
        &'a self,
        _: &'a murmur_core::related::Seed,
    ) -> murmur_core::module::BoxFuture<'a, anyhow::Result<Vec<murmur_core::related::RelatedSong>>>
    {
        Box::pin(async {
            let song = |title: &str| murmur_core::related::RelatedSong {
                url: format!("https://www.youtube.com/watch?v={title}"),
                title: title.into(),
                artist: Some("Someone".into()),
                ..Default::default()
            };
            Ok(vec![song(self.0), song("Not in the library")])
        })
    }
}

#[tokio::test]
async fn a_radio_is_made_of_the_librarys_own_songs() {
    let mut s = setup().await;
    let f = s.file("a.wav");
    let one = s.song("One", Some("First"), Some(&f));
    s.song("Two", Some("Second"), Some(&s.file("b.wav")));
    for (title, artist) in [("Beside", "Someone"), ("Unlike", "Nobody")] {
        let t = NewTrack {
            source: "local".into(),
            title: title.into(),
            artist: Some(artist.into()),
            file_path: Some(s.file(&format!("{title}.wav")).display().to_string()),
            ..Default::default()
        };
        tracks::insert_or_get(&s.db.conn(), &t).unwrap();
    }
    s.turn_on().await;
    let titles = |v: &Value, key: &str| -> Vec<String> {
        let all = v[key]["song"].as_array().unwrap();
        all.iter()
            .map(|x| x["title"].as_str().unwrap().to_string())
            .collect()
    };
    // With search off, what the library knows is enough.
    let v = s.ok("getSimilarSongs2", &format!("id=tr-{one}")).await;
    assert_eq!(titles(&v, "similarSongs2"), ["Two"]);
    // The site's song comes first, and only the one that's here.
    s.ctx.related.provide(Arc::new(Beside("Beside")));
    let v = s.ok("getSimilarSongs", &format!("id=tr-{one}")).await;
    assert_eq!(titles(&v, "similarSongs"), ["Beside", "Two"]);
    let v = s
        .ok("getSimilarSongs2", &format!("id=tr-{one}&count=1"))
        .await;
    assert_eq!(titles(&v, "similarSongs2"), ["Beside"]);
    s.fails("getSimilarSongs2", "id=tr-999", 70).await;
}

/// A stand-in for yt-dlp that writes down what it was asked and leaves a
/// file where it was told to.
#[cfg(unix)]
#[tokio::test]
async fn a_song_with_no_file_is_fetched_once_and_cleared_when_off() {
    use std::os::unix::fs::PermissionsExt;
    let mut s = setup_with("[subsonic]\nyt_dlp = 'DIR/yt-dlp'\n").await;
    let dir = s.dir.path().to_path_buf();
    let tool = dir.join("yt-dlp");
    let script = format!(
        "#!/bin/sh\n[ -e '{0}/asked' ] && ok=1\necho \"$@\" >> '{0}/asked'\nfor a; do case \"$last\" in -o) name=$a;; -P) to=$a;; esac; last=$a; done\n[ $ok ] || {{ printf cut > \"$to/${{name%.*}}.m4a\"; exit 1; }}\nprintf sound > \"$to/${{name%.*}}.m4a\"\n",
        dir.display()
    );
    std::fs::write(&tool, script).unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let link = "https://www.youtube.com/watch?v=aaaaaaaaaaa";
    let t = NewTrack {
        source: "youtube".into(),
        source_id: Some("aaaaaaaaaaa".into()),
        source_url: Some(link.into()),
        title: "Stream".into(),
        duration: Some(100.0),
        ..Default::default()
    };
    let id = tracks::insert_or_get(&s.db.conn(), &t).unwrap().0.id;
    s.turn_on().await;
    let url = s.url("stream", &format!("id=tr-{id}"));
    // Stopped halfway: what it left isn't taken for the song.
    let r = s.http.get(&url).send().await.unwrap();
    assert_eq!(r.status(), 404);
    // Two at once, as apps do to load ahead: one fetch.
    let (a, b) = tokio::join!(s.http.get(&url).send(), s.http.get(&url).send());
    for r in [a.unwrap(), b.unwrap()] {
        assert_eq!(r.headers()["content-type"], "audio/mp4");
        assert_eq!(r.text().await.unwrap(), "sound");
    }
    let asked = std::fs::read_to_string(dir.join("asked")).unwrap();
    assert_eq!(asked.lines().count(), 2);
    assert!(asked.trim_end().ends_with(&format!("-- {link}")), "{asked}");

    let only = json!({ "streaming": false });
    s.own("PUT", "/api/subsonic/settings", only).await;
    s.fails("getSong", &format!("id=tr-{id}"), 70).await;
    let folder = dir.join("phone-streams");
    assert!(folder.exists());
    let off = json!({ "enabled": false });
    s.own("PUT", "/api/subsonic/settings", off).await;
    assert!(!folder.exists());
}
