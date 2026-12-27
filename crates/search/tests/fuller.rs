//! Fuller search against a fake backend fed with real saved answers: more
//! results as you scroll, playlist search and playlist pages.

use std::ffi::OsString;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur_core::module::BoxFuture;
use murmur_core::{Database, Module};
use murmur_search::pages::Site;
use murmur_search::ytmusic::Filter;
use murmur_search::{Backend, Search, SearchConfig, Source};
use serde_json::{json, Value};
use tower::ServiceExt;

fn text(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn fixture(name: &str) -> Value {
    serde_json::from_str(&text(name)).unwrap()
}

#[derive(Default)]
struct Calls {
    log: Mutex<Vec<String>>,
    more: AtomicUsize,
}

impl Calls {
    fn count(&self, part: &str) -> usize {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.contains(part))
            .count()
    }
}

struct Fake {
    calls: Arc<Calls>,
    /// How many next pages YouTube Music has before it runs out.
    pages: usize,
}

impl Backend for Fake {
    fn ytmusic(&self, q: &str, filter: Filter) -> BoxFuture<'_, anyhow::Result<Value>> {
        self.calls
            .log
            .lock()
            .unwrap()
            .push(format!("ytmusic {filter:?} {q}"));
        Box::pin(async move {
            Ok(fixture(match filter {
                Filter::Songs => "ytm_songs_page1.json",
                Filter::CommunityPlaylists => "ytm_search_playlists.json",
                Filter::FeaturedPlaylists => "ytm_search_featured.json",
                Filter::Artists => "ytm_search_artists.json",
                Filter::Albums => "ytm_search_albums.json",
                Filter::Videos => "ytmusic_videos.json",
            }))
        })
    }

    fn ytmusic_more(&self, token: &str) -> BoxFuture<'_, anyhow::Result<Value>> {
        self.calls.log.lock().unwrap().push(format!("more {token}"));
        let n = self.calls.more.fetch_add(1, Ordering::SeqCst);
        let token = token.to_string();
        let pages = self.pages;
        Box::pin(async move {
            if n >= pages {
                // YouTube Music's answer past the end: no rows, no token.
                return Ok(
                    json!({"continuationContents": {"musicShelfContinuation": {"contents": []}}}),
                );
            }
            Ok(fixture(
                if token.starts_with("EpkHEghkaWdpY29yZ") || token.starts_with("Ev0GEghkaWdpY29yZ")
                {
                    "ytm_search_playlists_next.json"
                } else if token.starts_with("EvUFEgRsdWN5") || token.contains("lucy") {
                    "ytm_search_artists_next.json"
                } else {
                    "ytm_songs_page2.json"
                },
            ))
        })
    }

    fn ytmusic_browse(&self, body: Value) -> BoxFuture<'_, anyhow::Result<Value>> {
        let id = body["browseId"].as_str().unwrap_or("").to_string();
        self.calls.log.lock().unwrap().push(format!("browse {id}"));
        Box::pin(async move {
            match id.as_str() {
                "VLPL6W8_Tj9ix7zLi-zY19nprluehUAZVtV9" => Ok(fixture("ytm_playlist.json")),
                "VLPLtJCksbabIPyfutcI3Kx9mg6h87p2DXzE" => Ok(fixture("ytm_playlist_big.json")),
                _ => anyhow::bail!("YouTube Music answered 404"),
            }
        })
    }

    fn ytmusic_browse_more(&self, token: &str) -> BoxFuture<'_, anyhow::Result<Value>> {
        self.calls
            .log
            .lock()
            .unwrap()
            .push(format!("browse-more {token}"));
        let n = self.calls.more.fetch_add(1, Ordering::SeqCst);
        let pages = self.pages;
        Box::pin(async move {
            if n >= pages {
                return Ok(
                    json!({"onResponseReceivedActions": [{"appendContinuationItemsAction": {"continuationItems": []}}]}),
                );
            }
            Ok(fixture("ytm_playlist_next.json"))
        })
    }

    fn web_page(&self, url: String) -> BoxFuture<'_, anyhow::Result<String>> {
        self.calls.log.lock().unwrap().push(format!("web {url}"));
        Box::pin(async move {
            if url.starts_with("https://soundcloud.com/search/sets?") {
                Ok(text("sc_search_sets.html"))
            } else if url == "https://soundcloud.com/ieieieie17/sets/digicore" {
                Ok(text("sc_playlist.html"))
            } else if url.contains("/sets/") {
                // Every other set in the search is an album.
                Ok(text("sc_set.html"))
            } else {
                anyhow::bail!("the site answered 404 Not Found")
            }
        })
    }

    fn yt_dlp(&self, args: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Value>> {
        let all: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        self.calls
            .log
            .lock()
            .unwrap()
            .push(format!("yt-dlp {}", all.join(" ")));
        Box::pin(async move {
            if all.iter().any(|a| a == "--dump-json") {
                // One line per song; the first asked is gone from SoundCloud.
                let ids: Vec<String> = all
                    .iter()
                    .filter_map(|a| a.strip_prefix("https://api-v2.soundcloud.com/tracks/"))
                    .map(str::to_string)
                    .collect();
                let mut out: Vec<Value> = ids
                    .iter()
                    .skip(1)
                    .map(|id| {
                        let mut v = fixture("sc_details_line.json");
                        v["id"] = json!(id);
                        v["title"] = json!(format!("Song {id}"));
                        v["webpage_url"] =
                            json!(format!("https://soundcloud.com/someone/song-{id}"));
                        v
                    })
                    .collect();
                out.reverse(); // yt-dlp's order doesn't matter: the playlist's does.
                return Ok(Value::Array(out));
            }
            let n: usize = all
                .last()
                .and_then(|t| t.strip_prefix("scsearch"))
                .and_then(|t| t.split(':').next())
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            // A SoundCloud search with 45 songs in all.
            let entries: Vec<Value> = (0..n.min(45))
                .map(|i| {
                    json!({
                        "id": 1000 + i,
                        "title": format!("Track {i}"),
                        "webpage_url": format!("https://soundcloud.com/artist/track-{i}"),
                        "uploader": "Artist",
                        "uploader_url": "https://soundcloud.com/artist",
                        "duration": 120.0,
                    })
                })
                .collect();
            Ok(json!({ "entries": entries }))
        })
    }

    fn yt_dlp_problem(&self) -> Option<String> {
        None
    }
}

fn setup(pages: usize) -> (Search, Arc<Calls>) {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let calls = Arc::new(Calls::default());
    let s = Search::with_backend(
        db,
        &SearchConfig::default(),
        Box::new(Fake {
            calls: calls.clone(),
            pages,
        }),
    );
    (s, calls)
}

#[tokio::test]
async fn youtube_music_songs_keep_coming_as_you_scroll() {
    let (s, calls) = setup(1);
    let first = s.search(Source::Songs, "lucy bedroque", 0).await.unwrap();
    // Fewer than a page came and the site gave a token: more are asked for
    // right away to fill the page, until the site runs out.
    assert_eq!(first.results.len(), 8);
    assert_eq!(calls.count("more EqoDEg"), 2);
    assert!(!first.more);
    let again = s.search(Source::Songs, "lucy bedroque", 0).await.unwrap();
    assert_eq!(again.results.len(), 8, "from memory");
    let past = s.search(Source::Songs, "lucy bedroque", 8).await.unwrap();
    assert!(past.results.is_empty() && !past.more);
    assert_eq!(calls.count("ytmusic Songs"), 1);
    assert_eq!(calls.count("more "), 2);
}

#[tokio::test]
async fn real_continuation_pages_are_read() {
    let v = fixture("ytm_songs_page2.json");
    let rows = murmur_search::ytmusic::parse(&v, usize::MAX);
    assert_eq!(rows.len(), 4);
    assert!(rows
        .iter()
        .all(|r| r.url.starts_with("https://music.youtube.com/watch?v=")));
    assert!(matches!(
        murmur_search::paging::continuation(&v),
        murmur_search::paging::Next::Token(_)
    ));
}

#[tokio::test]
async fn soundcloud_asks_yt_dlp_for_more_and_stops_at_the_end() {
    let (s, calls) = setup(0);
    let p1 = s.search(Source::Soundcloud, "x", 0).await.unwrap();
    assert_eq!(p1.results.len(), 20);
    assert!(p1.more);
    let p2 = s.search(Source::Soundcloud, "x", 20).await.unwrap();
    assert_eq!(p2.results[0].title, "Track 20");
    assert!(p2.more);
    let p3 = s.search(Source::Soundcloud, "x", 40).await.unwrap();
    assert_eq!(p3.results.len(), 5);
    assert!(!p3.more);
    assert_eq!(calls.count("scsearch20:"), 1);
    assert_eq!(calls.count("scsearch40:"), 1);
    assert_eq!(calls.count("scsearch60:"), 1);
}

#[tokio::test]
async fn youtube_music_playlists_own_first_then_people_s_with_more() {
    let (s, calls) = setup(1);
    let r = s
        .search_playlists(Site::Youtube, "digicore", 0)
        .await
        .unwrap();
    // 3 of YouTube Music's own, then 5 + 3 people's to fill the page.
    assert_eq!(r.results.len(), 11);
    assert!(r.results[0].featured);
    assert_eq!(r.results[0].owner.as_deref(), Some("YouTube Music"));
    assert_eq!(r.results[0].subtitle.as_deref(), Some("104 songs"));
    assert!(r.results[0].id.starts_with("RDCLAK5uy_"));
    let people = &r.results[3];
    assert!(!people.featured);
    assert_eq!(people.id, "PL6zvYr8tc4VQPnOMPaBmnGDurBNGWR52N");
    assert_eq!(people.title, "Digicore x hyperpop Japanese");
    assert_eq!(people.owner.as_deref(), Some("A Channel"));
    assert_eq!(people.subtitle.as_deref(), Some("2.6K views"));
    assert!(people.cover_url.as_deref().unwrap().starts_with("https://"));
    assert!(!r.more);
    assert_eq!(calls.count("more Ev0GEgh"), 1);
}

#[tokio::test]
async fn soundcloud_playlist_search_keeps_playlists_and_album_search_keeps_albums() {
    let (s, _) = setup(0);
    let p = s
        .search_playlists(Site::Soundcloud, "digicore", 0)
        .await
        .unwrap();
    assert_eq!(p.results.len(), 1);
    assert_eq!(p.results[0].id, "ieieieie17/sets/digicore");
    assert_eq!(p.results[0].owner.as_deref(), Some("Milly Jacow."));
    assert_eq!(p.results[0].subtitle.as_deref(), Some("20 songs"));
    let a = s
        .search_albums(Site::Soundcloud, "digicore", 0)
        .await
        .unwrap();
    assert_eq!(a.results.len(), 9, "the other sets are albums in this fake");
    assert!(a.results.iter().all(|r| r.id != "ieieieie17/sets/digicore"));
}

#[tokio::test]
async fn youtube_music_playlist_page_reads_its_songs_page_by_page() {
    let (s, calls) = setup(1);
    let p = s
        .playlist(Site::Youtube, "PL6W8_Tj9ix7zLi-zY19nprluehUAZVtV9", 0)
        .await
        .unwrap();
    assert_eq!(p.title, "hyperpop + digicore beats!!!");
    assert_eq!(p.owner.as_deref(), Some("szvmek"));
    assert_eq!(p.track_count, Some(96));
    assert_eq!(p.tracks.len(), 5);
    assert!(!p.more, "the token under it is for suggestions, not songs");
    assert!(p.tracks.iter().all(|t| t.duration.is_some()));
    assert!(p.tracks[0].artist.is_some());
    assert_eq!(calls.count("browse-more"), 0);

    let big = s
        .playlist(Site::Youtube, "VLPLtJCksbabIPyfutcI3Kx9mg6h87p2DXzE", 0)
        .await
        .unwrap();
    assert_eq!(big.track_count, Some(499));
    assert_eq!(big.tracks.len(), 6, "its first page, then the next one");
    assert_eq!(big.tracks[0].title, "Shape of You");
    assert_eq!(calls.count("browse-more 4qmFsgKHAR"), 1);
    assert_eq!(
        big.link,
        "https://music.youtube.com/playlist?list=PLtJCksbabIPyfutcI3Kx9mg6h87p2DXzE"
    );
}

#[tokio::test]
async fn soundcloud_playlist_page_looks_up_unnamed_songs_in_order() {
    let (s, calls) = setup(0);
    let p = s
        .playlist(Site::Soundcloud, "ieieieie17/sets/digicore", 0)
        .await
        .unwrap();
    assert_eq!(p.title, "Digicore");
    assert_eq!(p.track_count, Some(20));
    // The 5 named on the page come at once, without waiting for yt-dlp.
    assert_eq!(p.tracks.len(), 5);
    assert_eq!(p.tracks[0].source_id, "1810893408");
    assert!(p.more);
    assert_eq!(calls.count("--dump-json"), 0);
    // Then 15 looked up; the first of those is gone.
    let p = s
        .playlist(Site::Soundcloud, "ieieieie17/sets/digicore", 5)
        .await
        .unwrap();
    assert_eq!(p.tracks.len(), 14);
    assert_eq!(p.tracks[0].source_id, "1746423813");
    assert_eq!(p.tracks[0].title, "Song 1746423813");
    assert!(!p.more);
    assert_eq!(calls.count("--dump-json"), 1);
    assert_eq!(calls.count("soundcloud:formats=none"), 1);
    assert_eq!(calls.count("tracks/1716508710"), 1);
}

#[tokio::test]
async fn ids_and_routes_are_checked() {
    let (s, _) = setup(0);
    for bad in ["OLAK5uy_abcdefghijklmnop", "x", "PL<script>aaaaaaaaaa"] {
        assert!(s.playlist(Site::Youtube, bad, 0).await.is_err(), "{bad}");
    }
    let app = axum::Router::new().nest("/api/search", s.router());
    for (uri, want) in [
        (
            "/api/search/playlists?q=digicore&site=youtube&offset=0",
            StatusCode::OK,
        ),
        (
            "/api/search/playlists?site=youtube",
            StatusCode::BAD_REQUEST,
        ),
        (
            "/api/search/playlist?site=youtube&id=OLAK5uy_abcdefghijk",
            StatusCode::BAD_REQUEST,
        ),
        (
            "/api/search?q=x&source=soundcloud&offset=20",
            StatusCode::OK,
        ),
        (
            "/api/search/albums?q=x&site=youtube&offset=0",
            StatusCode::OK,
        ),
    ] {
        let res = app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), want, "{uri}");
    }
}

#[test]
fn soundcloud_details_lines_are_read() {
    let r = murmur_search::ytdlp::parse_sc_details(&fixture("sc_details_line.json")).unwrap();
    assert_eq!(r.source_id, "1810893408");
    assert_eq!(r.duration, Some(128.524));
    assert!(r.url.starts_with("https://soundcloud.com/qqdiee/"));
    let args: Vec<String> = murmur_search::ytdlp::sc_details_args(&["123".into(), "1;rm".into()])
        .iter()
        .map(|a| a.to_string_lossy().to_string())
        .collect();
    assert_eq!(
        args.last().unwrap(),
        "https://api-v2.soundcloud.com/tracks/123"
    );
    assert_eq!(args.iter().filter(|a| a.contains("api-v2")).count(), 1);
}

#[test]
fn soundcloud_songs_say_their_year() {
    let line = |extra: serde_json::Value| {
        let mut v = fixture("sc_details_line.json");
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        murmur_search::ytdlp::parse_sc_details(&v).unwrap().year
    };
    // The release date the uploader set wins over the upload date.
    assert_eq!(
        line(serde_json::json!({"timestamp": 1742881802, "release_timestamp": 1704067200})),
        Some(2024)
    );
    assert_eq!(
        line(serde_json::json!({"timestamp": 1742881802})),
        Some(2025)
    );
    assert_eq!(line(serde_json::json!({})), None);
    // And the day, as precisely as SoundCloud says.
    let mut v = fixture("sc_details_line.json");
    v["release_timestamp"] = serde_json::json!(1704067200);
    assert_eq!(
        murmur_search::ytdlp::parse_sc_details(&v)
            .unwrap()
            .released
            .as_deref(),
        Some("2024-01-01")
    );
}
