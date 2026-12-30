//! Artist and release pages against a fake backend: no network, no yt-dlp.

use std::ffi::OsString;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur_core::module::BoxFuture;
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{Database, Module};
use murmur_search::pages::{ReleaseKind, Site};
use murmur_search::ytmusic::Filter;
use murmur_search::{Backend, Search, SearchConfig, SearchError};
use serde_json::Value;
use tower::ServiceExt;

fn text(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn json(name: &str) -> Value {
    serde_json::from_str(&text(name)).unwrap()
}

/// Every request the fake was asked, in order.
#[derive(Default)]
struct Calls(Mutex<Vec<String>>);

impl Calls {
    fn log(&self, s: String) {
        self.0.lock().unwrap().push(s);
    }
    fn count(&self, part: &str) -> usize {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.contains(part))
            .count()
    }
    fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

struct Fake {
    calls: Arc<Calls>,
}

impl Backend for Fake {
    fn ytmusic(&self, q: &str, filter: Filter) -> BoxFuture<'_, anyhow::Result<Value>> {
        self.calls.log(format!("ytmusic {filter:?} {q}"));
        Box::pin(async move {
            match filter {
                Filter::Artists => Ok(json("ytm_search_artists.json")),
                Filter::Albums => Ok(json("ytm_search_albums.json")),
                Filter::Songs => anyhow::bail!("YouTube Music answered 403 Forbidden"),
                _ => anyhow::bail!("not in this test"),
            }
        })
    }

    fn ytmusic_browse(&self, body: Value) -> BoxFuture<'_, anyhow::Result<Value>> {
        let id = body["browseId"].as_str().unwrap_or("").to_string();
        let params = body
            .get("params")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        self.calls.log(format!("browse {id} {params}"));
        Box::pin(async move {
            if id.starts_with("UC") {
                Ok(json("ytm_artist.json"))
            } else if id.starts_with("MPAD") {
                Ok(json("ytm_discography.json"))
            } else if id == "MPREb_i9VZdpk3p8K" {
                Ok(json("ytm_single.json"))
            } else if id == "MPREb_aaaaaaaaaaa" {
                let mut v = json("ytm_album.json");
                assert!(mark_first_row_as_video(&mut v));
                Ok(v)
            } else if id.starts_with("MPREb_") {
                Ok(json("ytm_album.json"))
            } else {
                anyhow::bail!("YouTube Music answered 400 Bad Request")
            }
        })
    }

    fn web_page(&self, url: String) -> BoxFuture<'_, anyhow::Result<String>> {
        self.calls.log(format!("web {url}"));
        Box::pin(async move {
            if url.starts_with("https://soundcloud.com/oembed?") {
                return if url.contains("gone-song") {
                    anyhow::bail!("the site answered 404 Not Found")
                } else {
                    Ok(
                        r#"{"thumbnail_url":"https://i1.sndcdn.com/artworks-abc-t500x500.jpg"}"#
                            .to_string(),
                    )
                };
            }
            let path = url.trim_start_matches("https://soundcloud.com/");
            if path.starts_with("search/sets?") {
                return Ok(r#"<noscript>off</noscript><noscript><ul>
                    <li><h2><a href="/kennymason/sets/bulldawg-graveyard-shift">BULLDAWG</a></h2></li>
                    <li><h2><a href="/kennymason">Kenny Mason</a></h2></li>
                    </ul></noscript>"#
                    .to_string());
            }
            Ok(text(if path.ends_with("/popular-tracks") {
                "sc_popular.html"
            } else if path.ends_with("/albums") {
                "sc_albums.html"
            } else if path.contains("/sets/") {
                "sc_set.html"
            } else if path.ends_with("/recommended") {
                "sc_recommended.html"
            } else {
                "sc_small_popular.html"
            }))
        })
    }

    fn yt_dlp(&self, args: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Value>> {
        let all: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        self.calls.log(format!("yt-dlp {}", all.join(" ")));
        let albums = all.last().is_some_and(|u| u.ends_with("/albums"));
        Box::pin(async move {
            Ok(json(if albums {
                "sc_albums_flat.json"
            } else {
                "sc_tracks_flat.json"
            }))
        })
    }

    fn yt_dlp_problem(&self) -> Option<String> {
        None
    }
}

fn setup() -> (Search, Arc<Calls>, Arc<Database>) {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let calls = Arc::new(Calls::default());
    let s = Search::with_backend(
        db.clone(),
        &SearchConfig::default(),
        Box::new(Fake {
            calls: calls.clone(),
        }),
    );
    (s, calls, db)
}

const KENNY: &str = "UCWHyQ2-tYWMrWCZH_fpRjDA";

#[tokio::test]
async fn youtube_music_artist_page_is_fetched_once_for_all_its_sections() {
    let (s, calls, _db) = setup();
    let (a, d, r) = tokio::join!(
        s.artist(Site::Youtube, KENNY),
        s.discography(Site::Youtube, KENNY),
        s.related(Site::Youtube, KENNY),
    );
    let (a, d, r) = (a.unwrap(), d.unwrap(), r.unwrap());
    assert_eq!(a.name, "Kenny Mason");
    assert_eq!(a.popular.len(), 5);
    assert_eq!(r.len(), 10);
    assert_eq!(
        calls.count(&format!("browse {KENNY}")),
        1,
        "{:?}",
        calls.all()
    );
    // All albums fit on the page; the singles have a "more" link.
    assert_eq!(calls.count("browse MPAD"), 1);
    assert!(calls
        .all()
        .iter()
        .any(|c| c.ends_with("ggMIegYIAhoCAQI%3D")));
    // The page's 8 albums plus the full singles list, newest first.
    assert!(d.releases.len() > 8);
    let years: Vec<u16> = d.releases.iter().filter_map(|r| r.year).collect();
    assert!(years.windows(2).all(|w| w[0] >= w[1]), "{years:?}");
    assert!(d.releases.iter().any(|r| r.kind == ReleaseKind::Album));

    // Opening it again comes from memory.
    s.artist(Site::Youtube, KENNY).await.unwrap();
    s.discography(Site::Youtube, KENNY).await.unwrap();
    assert_eq!(calls.count("browse"), 2);
}

#[tokio::test]
async fn releases_say_which_songs_are_in_the_library() {
    let (s, calls, db) = setup();
    tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some("d9zk2j3JPK4".into()),
            title: "Everything In Its Right Place".into(),
            // A file that exists (a gone file counts as not downloaded).
            file_path: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml").into()),
            ..Default::default()
        },
    )
    .unwrap();
    let r = s.release(Site::Youtube, "MPREb_E7NpKw54NIT").await.unwrap();
    assert_eq!(r.tracks.len(), 34);
    assert_eq!(
        r.tracks[0].library.as_ref().map(|l| l.downloaded),
        Some(true)
    );
    assert!(r.tracks[1].library.is_none());
    s.release(Site::Youtube, "MPREb_E7NpKw54NIT").await.unwrap();
    assert_eq!(calls.count("browse MPREb"), 1);
}

#[tokio::test]
async fn bad_ids_never_reach_the_sites() {
    let (s, calls, _db) = setup();
    for (site, id) in [
        (Site::Youtube, "--exec calc"),
        (Site::Youtube, "VLOLAK5uy_mk1BEhFnj4bSlQ2UOpykWxi5amu08Q"),
        (Site::Soundcloud, "a/../../b"),
        (Site::Soundcloud, "discover"),
    ] {
        assert!(
            matches!(s.artist(site, id).await, Err(SearchError::Id(_))),
            "{id}"
        );
    }
    assert!(matches!(
        s.release(Site::Soundcloud, "kennymason/albums").await,
        Err(SearchError::Id(_))
    ));
    assert!(calls.all().is_empty());
}

#[tokio::test]
async fn soundcloud_artist_page() {
    let (s, calls, _db) = setup();
    let a = s.artist(Site::Soundcloud, "KennyMason").await.unwrap();
    assert_eq!(a.id, "kennymason");
    assert_eq!(a.name, "KENNY MASON");
    assert_eq!(a.audience.as_deref(), Some("29.9K followers"));
    assert_eq!(a.popular.len(), 30);
    assert_eq!(a.link, "https://soundcloud.com/kennymason");
    assert_eq!(
        calls.all(),
        ["web https://soundcloud.com/kennymason/popular-tracks"]
    );

    // All uploads through yt-dlp's flat listing, the link after "--".
    let t = s
        .artist_tracks(Site::Soundcloud, "kennymason")
        .await
        .unwrap();
    assert_eq!(t.len(), 20);
    assert_eq!(t[0].artist.as_deref(), Some("KENNY MASON"));
    let run = calls
        .all()
        .into_iter()
        .find(|c| c.starts_with("yt-dlp"))
        .unwrap();
    assert!(
        run.ends_with("-- https://soundcloud.com/kennymason/tracks"),
        "{run}"
    );

    // Albums with covers and years from each album's page.
    let d = s.discography(Site::Soundcloud, "kennymason").await.unwrap();
    // The full list from yt-dlp, not just the few the page shows.
    assert_eq!(d.releases.len(), 17);
    assert_eq!(d.releases[0].id, "kennymason/sets/bulldawg-graveyard-shift");
    assert!(d.releases[0].cover_url.is_some());
    assert_eq!(d.releases[0].year, Some(2026));
}

#[tokio::test]
async fn soundcloud_album_fills_in_tracks_from_the_uploads() {
    let (s, _calls, _db) = setup();
    let r = s
        .release(Site::Soundcloud, "kennymason/sets/bulldawg-graveyard-shift")
        .await
        .unwrap();
    assert_eq!(r.title, "BULLDAWG: GRAVEYARD SHIFT");
    assert_eq!(r.track_count, 19);
    // Five came in full; the others that are among the newest uploads are
    // matched by ID.
    assert!(r.tracks.len() > 5, "{}", r.tracks.len());
    let numbers: Vec<u32> = r.tracks.iter().filter_map(|t| t.track_number).collect();
    assert_eq!(numbers, (1..=r.tracks.len() as u32).collect::<Vec<_>>());
    assert!(r
        .tracks
        .iter()
        .all(|t| !t.title.is_empty() && t.cover_url.is_some()));
    assert_eq!(r.artist_page.unwrap().id, "kennymason");
}

#[tokio::test]
async fn soundcloud_related_artists_come_from_recommended_tracks() {
    let (s, calls, _db) = setup();
    let r = s.related(Site::Soundcloud, "kennymason").await.unwrap();
    assert!(!r.is_empty());
    let all = calls.all();
    assert!(all
        .iter()
        .any(|c| c == "web https://soundcloud.com/kennymason/hit-prod-julien-earle/recommended"));
    // Profiles of the other accounts, never the artist's own.
    assert!(all.iter().any(|c| c == "web https://soundcloud.com/cordae"));
    assert!(!all
        .iter()
        .any(|c| c == "web https://soundcloud.com/kennymason"));
}

#[tokio::test]
async fn http_routes() {
    let (s, _calls, _db) = setup();
    let app = axum::Router::new().nest("/api/search", s.router());
    let get = |uri: String| Request::get(uri).body(Body::empty()).unwrap();
    let body = |r: axum::response::Response| async move {
        let b = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice::<Value>(&b).unwrap()
    };

    let r = app
        .clone()
        .oneshot(get(format!("/api/search/artist?site=youtube&id={KENNY}")))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let v = body(r).await;
    assert_eq!(v["name"], "Kenny Mason");
    // The wide header has no profile picture: YouTube Music's artist search
    // has one for the same channel.
    let img = v["image"].as_str().unwrap();
    assert!(
        img.contains("googleusercontent.com") && img.contains("=w544-h544"),
        "{img}"
    );

    let r = app
        .clone()
        .oneshot(get("/api/search/artist?site=youtube&id=nope".into()))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    let r = app
        .clone()
        .oneshot(get("/api/search/artist?site=myspace&id=x".into()))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);

    let r = app
        .clone()
        .oneshot(get(
            "/api/search/artists?site=youtube&q=kenny%20mason".into()
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(body(r).await["results"][0]["id"], KENNY);

    let r = app
        .clone()
        .oneshot(get(
            "/api/search/link?url=https%3A%2F%2Fsoundcloud.com%2Fkennymason%2Fsets%2Fbulldawg-1"
                .into(),
        ))
        .await
        .unwrap();
    let v = body(r).await;
    assert_eq!(v["page"]["kind"], "release");
    assert_eq!(v["page"]["id"], "kennymason/sets/bulldawg-1");
    let r = app
        .clone()
        .oneshot(get("/api/search/link?url=radiohead".into()))
        .await
        .unwrap();
    assert_eq!(body(r).await["page"], Value::Null);

    let r = app
        .oneshot(get(
            "/api/search/release?site=youtube&id=MPREb_i9VZdpk3p8K".into()
        ))
        .await
        .unwrap();
    let v = body(r).await;
    assert_eq!(v["kind"], "single");
    assert_eq!(v["tracks"][0]["track_number"], 1);
}

#[tokio::test]
async fn soundcloud_song_art_is_looked_up_once_and_only_for_soundcloud_songs() {
    let (s, calls, _db) = setup();
    let app = axum::Router::new().nest("/api/search", s.router());
    let get = |uri: String| Request::get(uri).body(Body::empty()).unwrap();
    let res = app
        .clone()
        .oneshot(get(
            "/api/search/cover?url=https%3A%2F%2Fsoundcloud.com%2Fkennymason%2Fhit%3Fsi%3Dx".into(),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FOUND);
    assert_eq!(
        res.headers()["location"],
        "https://i1.sndcdn.com/artworks-abc-t500x500.jpg"
    );
    // The cleaned link was asked about, and only once.
    app.clone()
        .oneshot(get(
            "/api/search/cover?url=https%3A%2F%2Fsoundcloud.com%2Fkennymason%2Fhit".into(),
        ))
        .await
        .unwrap();
    assert_eq!(
        calls.count("web https://soundcloud.com/oembed"),
        1,
        "{:?}",
        calls.all()
    );

    let res = app
        .clone()
        .oneshot(get(
            "/api/search/cover?url=https%3A%2F%2Fsoundcloud.com%2Fkennymason%2Fgone-song".into(),
        ))
        .await
        .unwrap();
    // A song that has no art of its own shows its uploader's picture.
    assert_eq!(res.status(), StatusCode::FOUND);
    for bad in [
        "https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3DdQw4w9WgXcQ",
        "https%3A%2F%2Fexample.com%2Fa.jpg",
        "https%3A%2F%2Fsoundcloud.com%2Fkennymason",
    ] {
        let res = app
            .clone()
            .oneshot(get(format!("/api/search/cover?url={bad}")))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{bad}");
    }
}

#[tokio::test]
async fn albums_from_both_sites() {
    let (s, calls, _) = setup();
    let yt = s
        .search_albums(Site::Youtube, "kenny mason", 0)
        .await
        .unwrap();
    assert_eq!(yt.results.len(), 3);
    assert_eq!(yt.results[0].artist.as_deref(), Some("Kenny Mason"));
    let sc = s
        .search_albums(Site::Soundcloud, "kenny mason", 0)
        .await
        .unwrap();
    assert_eq!(sc.results.len(), 1);
    let a = &sc.results[0];
    assert_eq!(a.id, "kennymason/sets/bulldawg-graveyard-shift");
    assert!(a.cover_url.is_some(), "from the set's own page");
    assert!(calls
        .all()
        .iter()
        .any(|c| c == "web https://soundcloud.com/search/sets?q=kenny+mason"));
    // Asked again: from the cache.
    let before = calls.all().len();
    s.search_albums(Site::Soundcloud, "Kenny Mason", 0)
        .await
        .unwrap();
    assert_eq!(calls.all().len(), before);
}

#[tokio::test]
async fn song_years_come_from_each_album_page_once() {
    let (s, calls, _db) = setup();
    let ids = vec![
        "MPREb_E7NpKw54NIT".to_string(),
        "MPREb_E7NpKw54NIT".to_string(),
        "MPREb_i9VZdpk3p8K".to_string(),
        "not an id".to_string(),
    ];
    let years = s.release_years(&ids).await;
    let album = s.release(Site::Youtube, "MPREb_E7NpKw54NIT").await.unwrap();
    assert!(album.year.is_some());
    assert_eq!(years["MPREb_E7NpKw54NIT"], album.year);
    assert!(years.contains_key("MPREb_i9VZdpk3p8K"));
    assert_eq!(years["not an id"], None);
    // Each page was read once; the release page after came from memory.
    assert_eq!(calls.count("browse MPREb_E7NpKw54NIT"), 1);
}

/// Makes an album's first song one that's listed by its music video.
fn mark_first_row_as_video(v: &mut Value) -> bool {
    match v {
        Value::Object(o) => {
            if let Some(Value::Object(row)) = o.get_mut("musicResponsiveListItemRenderer") {
                row.insert("videoType".into(), "MUSIC_VIDEO_TYPE_OMV".into());
                return true;
            }
            o.values_mut().any(mark_first_row_as_video)
        }
        Value::Array(a) => a.iter_mut().any(mark_first_row_as_video),
        _ => false,
    }
}

#[tokio::test]
async fn a_quick_album_searches_nothing_and_a_refusal_is_not_repeated() {
    let (s, calls, _db) = setup();
    let id = "MPREb_aaaaaaaaaaa";
    let quick = s.release_quick(Site::Youtube, id).await.unwrap();
    assert!(quick.videos_pending);
    assert_eq!(calls.count("ytmusic Songs"), 0);

    // The search is refused: the video stays, to be tried another time,
    // and YouTube Music isn't asked again for now.
    let full = s.release(Site::Youtube, id).await.unwrap();
    assert!(full.videos_pending);
    assert_eq!(full.tracks[0].source_id, quick.tracks[0].source_id);
    assert_eq!(calls.count("ytmusic Songs"), 1);
    s.release(Site::Youtube, id).await.unwrap();
    assert_eq!(calls.count("ytmusic Songs"), 1);
}

#[tokio::test]
async fn an_album_reopens_from_disk_after_a_restart() {
    let (s, _calls, db) = setup();
    let first = s.release(Site::Youtube, "MPREb_E7NpKw54NIT").await.unwrap();

    let calls = Arc::new(Calls::default());
    let again = Search::with_backend(
        db,
        &SearchConfig::default(),
        Box::new(Fake {
            calls: calls.clone(),
        }),
    );
    let r = again
        .release(Site::Youtube, "MPREb_E7NpKw54NIT")
        .await
        .unwrap();
    assert_eq!(r.title, first.title);
    assert_eq!(r.tracks.len(), first.tracks.len());
    assert!(calls.all().is_empty());
}

#[tokio::test]
async fn an_opened_albums_song_count_is_known_after_a_restart() {
    let (s, _calls, db) = setup();
    let (id, _) = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "youtube".into(),
            source_id: Some("d9zk2j3JPK4".into()),
            title: "Everything In Its Right Place".into(),
            ..Default::default()
        },
    )
    .map(|t| (t.0.id, t.1))
    .unwrap();
    db.conn()
        .execute(
            "INSERT INTO track_releases (track_id, site, release_id) VALUES (?1, 'youtube', ?2)",
            (id, "MPREb_E7NpKw54NIT"),
        )
        .unwrap();
    assert!(s.release_counts().unwrap().is_empty());
    let r = s.release(Site::Youtube, "MPREb_E7NpKw54NIT").await.unwrap();

    let again = Search::with_backend(
        db,
        &SearchConfig::default(),
        Box::new(Fake {
            calls: Arc::new(Calls::default()),
        }),
    );
    let counts = again.release_counts().unwrap();
    assert_eq!(counts.get(&id), Some(&(r.track_count as i64)));
}

#[tokio::test]
async fn library_songs_get_their_number_from_the_release_list() {
    let (s, calls, db) = setup();
    let song = |id: &str, title: &str, link: &str| {
        let (t, _) = tracks::insert_or_get(
            &db.conn(),
            &NewTrack {
                source: "youtube".into(),
                source_id: Some(id.into()),
                source_url: Some(link.into()),
                title: title.into(),
                ..Default::default()
            },
        )
        .unwrap();
        db.conn()
            .execute(
                "INSERT INTO track_releases (track_id, site, release_id) VALUES (?1, 'youtube', ?2)",
                (t.id, "MPREb_E7NpKw54NIT"),
            )
            .unwrap();
        t.id
    };
    let linked = song(
        "d9zk2j3JPK4",
        "Renamed here",
        "https://www.youtube.com/watch?v=d9zk2j3JPK4",
    );
    let stranger = song(
        "aaaaaaaaaaa",
        "Not on this list",
        "https://www.youtube.com/watch?v=aaaaaaaaaaa",
    );
    let place = |id: i64| -> (Option<i64>, Option<i64>) {
        db.conn()
            .query_row(
                "SELECT track_number, track_count FROM track_releases WHERE track_id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    };
    let mut failed = std::collections::HashMap::new();
    let n = s
        .look_up_places(&mut failed, std::time::Duration::ZERO)
        .await;
    assert_eq!(n, 2);
    assert_eq!(calls.count("browse MPREb_E7NpKw54NIT"), 1);
    let (number, count) = place(linked);
    assert_eq!(number, Some(1));
    assert!(count.is_some_and(|c| c > 1));
    assert_eq!(place(stranger), (None, count));
    // Read once: nothing is left to ask for.
    let n = s
        .look_up_places(&mut failed, std::time::Duration::ZERO)
        .await;
    assert_eq!(n, 0);
}
