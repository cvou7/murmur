//! Related songs for Autoplay, against a fake backend: no network.

use std::ffi::OsString;
use std::sync::{Arc, Mutex};

use murmur_core::module::BoxFuture;
use murmur_core::related::{Related, RelatedSong, Seed};
use murmur_core::Database;
use murmur_search::related::{parse_radio, Kind};
use murmur_search::ytmusic::Filter;
use murmur_search::{Backend, Search, SearchConfig};
use serde_json::Value;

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

#[derive(Clone, Default)]
struct Fake {
    asked: Arc<Mutex<Vec<String>>>,
    offline: bool,
}

impl Fake {
    fn answer<T: Send + 'static>(&self, what: String, v: T) -> BoxFuture<'_, anyhow::Result<T>> {
        self.asked.lock().unwrap().push(what);
        let offline = self.offline;
        Box::pin(async move {
            if offline {
                anyhow::bail!("no connection");
            }
            Ok(v)
        })
    }
}

impl Backend for Fake {
    fn ytmusic(&self, q: &str, _: Filter) -> BoxFuture<'_, anyhow::Result<Value>> {
        self.answer(format!("search {q}"), json("ytmusic_songs.json"))
    }
    fn ytmusic_next(&self, body: Value) -> BoxFuture<'_, anyhow::Result<Value>> {
        let what = format!("radio {}", body["playlistId"].as_str().unwrap());
        self.answer(what, json("ytm_radio.json"))
    }
    fn web_page(&self, url: String) -> BoxFuture<'_, anyhow::Result<String>> {
        self.answer(format!("page {url}"), text("sc_recommended.html"))
    }
    fn yt_dlp(&self, _: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { anyhow::bail!("not used") })
    }
    fn yt_dlp_problem(&self) -> Option<String> {
        None
    }
}

fn search(fake: &Fake) -> Search {
    let db = Arc::new(Database::open_in_memory().unwrap());
    Search::with_backend(db, &SearchConfig::default(), Box::new(fake.clone()))
}

async fn ask(fake: &Fake, seed: Seed) -> anyhow::Result<Vec<RelatedSong>> {
    Related::related(&search(fake), &seed).await
}

fn seed(url: Option<&str>, title: &str, artist: &str) -> Seed {
    Seed {
        title: Some(title.into()),
        artist: Some(artist.into()),
        url: url.map(str::to_string),
        duration: None,
    }
}

#[test]
fn a_radio_answer_reads_as_songs_with_their_pages() {
    let songs = parse_radio(&json("ytm_radio.json"));
    assert_eq!(songs.len(), 9);
    let (kind, s) = &songs[1];
    assert_eq!(*kind, Kind::Song);
    assert_eq!(s.title, "All I Need");
    assert_eq!(s.artist.as_deref(), Some("Radiohead"));
    assert_eq!(s.duration, Some(229.0));
    assert_eq!(s.url, "https://music.youtube.com/watch?v=FM7ALFsOH4g");
    assert!(s.artist_page.is_some() && s.release_page.is_some());
    assert!(s
        .cover_url
        .as_deref()
        .unwrap()
        .ends_with("=w544-h544-l90-rj"));
}

#[tokio::test]
async fn a_youtube_song_gets_its_radio_without_itself() {
    let fake = Fake::default();
    let found = ask(
        &fake,
        seed(
            Some("https://music.youtube.com/watch?v=LUjGtyYEi90"),
            "Weird Fishes / Arpeggi",
            "Radiohead",
        ),
    )
    .await
    .unwrap();
    assert_eq!(found.len(), 8);
    assert!(found.iter().all(|s| !s.url.ends_with("LUjGtyYEi90")));
    // The fixture is short, so it was asked for again.
    assert_eq!(*fake.asked.lock().unwrap(), ["radio RDAMVMLUjGtyYEi90"; 3]);
}

#[tokio::test]
async fn a_file_is_found_by_its_names_first() {
    let fake = Fake::default();
    let found = ask(&fake, seed(None, "Weird Fishes / Arpeggi", "Radiohead"))
        .await
        .unwrap();
    assert!(!found.is_empty());
    let asked = fake.asked.lock().unwrap().clone();
    assert!(asked[0].starts_with("search Radiohead Weird Fishes"));
    assert_eq!(asked[1], "radio RDAMVMLUjGtyYEi90");

    // Nobody by that name: nothing is guessed.
    let fake = Fake::default();
    let found = ask(&fake, seed(None, "my beat 7", "nobody at all"))
        .await
        .unwrap();
    assert!(found.is_empty());
}

#[tokio::test]
async fn a_soundcloud_song_gets_the_recommended_page() {
    let fake = Fake::default();
    let found = ask(
        &fake,
        seed(
            Some("https://soundcloud.com/kennymason/hit"),
            "Hit",
            "Kenny Mason",
        ),
    )
    .await
    .unwrap();
    assert!(!found.is_empty());
    assert!(found
        .iter()
        .all(|s| s.url.starts_with("https://soundcloud.com/")));
    assert_eq!(
        *fake.asked.lock().unwrap(),
        ["page https://soundcloud.com/kennymason/hit/recommended"]
    );
}

#[tokio::test]
async fn offline_is_an_error_not_a_guess() {
    let fake = Fake {
        offline: true,
        ..Default::default()
    };
    let r = ask(&fake, seed(None, "Weird Fishes / Arpeggi", "Radiohead")).await;
    assert!(r.is_err());
}

/// A radio of nothing but videos: two of songs the search has, one it
/// hasn't, and one whose lengths are too far apart.
struct Videos(Vec<(String, String, String)>);

fn length(s: f64) -> String {
    format!("{}:{:02}", s as u64 / 60, s as u64 % 60)
}

impl Backend for Videos {
    fn ytmusic(&self, _: &str, _: Filter) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { Ok(json("ytmusic_songs.json")) })
    }
    fn ytmusic_next(&self, _: Value) -> BoxFuture<'_, anyhow::Result<Value>> {
        let seed = serde_json::json!({ "playlistPanelVideoRenderer": {
            "videoId": "aaaaaaaaaaa",
            "title": { "runs": [{ "text": "Anything" }] },
        } });
        let mut rows: Vec<Value> = self
            .0
            .iter()
            .enumerate()
            .map(|(i, (title, artist, length))| {
                serde_json::json!({ "playlistPanelVideoRenderer": {
                    "videoId": format!("video{i:06}"),
                    "title": { "runs": [{ "text": title }] },
                    "longBylineText": { "runs": [{ "text": artist }] },
                    "lengthText": { "runs": [{ "text": length }] },
                    "navigationEndpoint": { "watchEndpoint": {
                        "watchEndpointMusicSupportedConfigs": { "watchEndpointMusicConfig": {
                            "musicVideoType": "MUSIC_VIDEO_TYPE_OMV" } } } },
                } })
            })
            .collect();
        rows.push(seed);
        Box::pin(async { Ok(Value::Array(rows)) })
    }
    fn web_page(&self, _: String) -> BoxFuture<'_, anyhow::Result<String>> {
        Box::pin(async { anyhow::bail!("not used") })
    }
    fn yt_dlp(&self, _: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { anyhow::bail!("not used") })
    }
    fn yt_dlp_problem(&self) -> Option<String> {
        None
    }
}

#[tokio::test]
async fn a_video_is_swapped_for_its_song_or_left_out() {
    let songs = murmur_search::ytmusic::parse(&json("ytmusic_songs.json"), 10);
    let (a, b) = (&songs[0], &songs[1]);
    let video = |s: &murmur_search::SearchResult, longer: f64| {
        (
            format!("{} (Official Video)", s.title),
            s.artist.clone().unwrap(),
            length(s.duration.unwrap() + longer),
        )
    };
    let radio = Videos(vec![
        video(a, 1.0),
        ("Nobody Has This".into(), "Nobody".into(), "3:00".into()),
        video(b, 40.0),
    ]);
    let db = Arc::new(Database::open_in_memory().unwrap());
    let s = Search::with_backend(db, &SearchConfig::default(), Box::new(radio));
    let found = Related::related(
        &s,
        &seed(
            Some("https://music.youtube.com/watch?v=aaaaaaaaaaa"),
            "Anything",
            // Some of the radio is by the artist asked about, as in a real one.
            a.artist.as_deref().unwrap(),
        ),
    )
    .await
    .unwrap();
    let urls: Vec<&str> = found.iter().map(|s| s.url.as_str()).collect();
    assert_eq!(urls, [a.url.as_str()]);
}

/// A radio of uploads with the given artists, whatever is asked for; asked
/// for the other upload of the song, the real one.
struct Uploads {
    artists: &'static [&'static str],
}

impl Backend for Uploads {
    fn ytmusic(&self, _: &str, _: Filter) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { Ok(json("ytmusic_songs.json")) })
    }
    fn ytmusic_next(&self, body: Value) -> BoxFuture<'_, anyhow::Result<Value>> {
        let real = body["videoId"] != "aaaaaaaaaaa";
        let mut rows: Vec<Value> = self
            .artists
            .iter()
            .enumerate()
            .map(|(i, artist)| {
                serde_json::json!({ "playlistPanelVideoRenderer": {
                    "videoId": format!("upload{i:05}"),
                    "title": { "runs": [{ "text": format!("Upload {i}") }] },
                    "longBylineText": { "runs": [{ "text": artist }] },
                } })
            })
            .collect();
        rows.push(serde_json::json!({ "playlistPanelVideoRenderer": {
            "videoId": "aaaaaaaaaaa",
            "title": { "runs": [{ "text": "Weird Fishes / Arpeggi" }] },
        } }));
        Box::pin(async move {
            if real {
                Ok(json("ytm_radio.json"))
            } else {
                Ok(Value::Array(rows))
            }
        })
    }
    fn web_page(&self, _: String) -> BoxFuture<'_, anyhow::Result<String>> {
        Box::pin(async { anyhow::bail!("not used") })
    }
    fn yt_dlp(&self, _: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { anyhow::bail!("not used") })
    }
    fn yt_dlp_problem(&self) -> Option<String> {
        None
    }
}

async fn from_uploads(by: &str, artists: &'static [&'static str]) -> Vec<RelatedSong> {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let s = Search::with_backend(db, &SearchConfig::default(), Box::new(Uploads { artists }));
    let link = Some("https://music.youtube.com/watch?v=aaaaaaaaaaa");
    Related::related(&s, &seed(link, "Weird Fishes / Arpeggi", by))
        .await
        .unwrap()
}

#[tokio::test]
async fn strangers_uploads_are_dropped_but_an_artists_own_are_kept() {
    // Nothing to do with the song: another upload of it is asked instead.
    let found = from_uploads("Radiohead", &["Somebody", "Another", "Cocomelon"]).await;
    assert!(found.len() > 3);
    assert!(found.iter().all(|s| !s.title.starts_with("Upload")));
    // A small artist's radio is uploads too, but theirs are among them.
    let found = from_uploads("Tiny Rapper", &["Somebody", "Tiny Rapper", "Another"]).await;
    assert_eq!(found.len(), 3);
}

/// Catalog songs by strangers, as YouTube Music answers for some uploads,
/// with or without the song asked about. Another upload has the real radio.
struct Strangers {
    with_seed: bool,
}

impl Backend for Strangers {
    fn ytmusic(&self, _: &str, _: Filter) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { Ok(json("ytmusic_songs.json")) })
    }
    fn ytmusic_next(&self, body: Value) -> BoxFuture<'_, anyhow::Result<Value>> {
        let real = body["videoId"] != "aaaaaaaaaaa";
        let row = |id: String, artist: &str| {
            serde_json::json!({ "playlistPanelVideoRenderer": {
                "videoId": id,
                "title": { "runs": [{ "text": format!("Song {id}") }] },
                "longBylineText": { "runs": [{ "text": artist }] },
                "navigationEndpoint": { "watchEndpoint": {
                    "watchEndpointMusicSupportedConfigs": { "watchEndpointMusicConfig": {
                        "musicVideoType": "MUSIC_VIDEO_TYPE_ATV" } } } },
            } })
        };
        let mut rows: Vec<Value> = (0..16)
            .map(|i| row(format!("random{i:05}"), "Stranger"))
            .collect();
        if self.with_seed {
            rows.insert(0, row("aaaaaaaaaaa".into(), "Radiohead"));
        }
        Box::pin(async move {
            if real {
                Ok(json("ytm_radio.json"))
            } else {
                Ok(Value::Array(rows))
            }
        })
    }
    fn web_page(&self, _: String) -> BoxFuture<'_, anyhow::Result<String>> {
        Box::pin(async { anyhow::bail!("not used") })
    }
    fn yt_dlp(&self, _: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async { anyhow::bail!("not used") })
    }
    fn yt_dlp_problem(&self) -> Option<String> {
        None
    }
}

#[tokio::test]
async fn random_catalog_songs_are_not_taken_for_a_radio() {
    for with_seed in [false, true] {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let fake = Box::new(Strangers { with_seed });
        let s = Search::with_backend(db, &SearchConfig::default(), fake);
        let link = Some("https://music.youtube.com/watch?v=aaaaaaaaaaa");
        let seed = seed(link, "Weird Fishes / Arpeggi", "Radiohead");
        let found = Related::related(&s, &seed).await.unwrap();
        assert!(!found.is_empty());
        assert!(!found.iter().any(|s| s.title.starts_with("Song random")));
    }
}
