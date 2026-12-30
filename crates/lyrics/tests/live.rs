//! Checks against the real sites. Not run by default (they need the
//! internet): `cargo test -p murmur-lyrics --test live -- --ignored --nocapture`.

use murmur_lyrics::{lrclib, ytm};

#[tokio::test]
#[ignore]
async fn youtube_music_lyrics_for_a_video() {
    let c = ytm::Client::new(ytm::DEFAULT_BASE);
    let (l, note) = c
        .find("dQw4w9WgXcQ")
        .await
        .unwrap()
        .expect("YouTube Music has these lyrics");
    println!(
        "YouTube Music: synced={} lines={} note={note:?}\n{}",
        l.synced.is_some(),
        l.synced.as_ref().map(|s| s.len()).unwrap_or(0),
        l.plain.lines().take(4).collect::<Vec<_>>().join(" / ")
    );
    assert!(!l.plain.is_empty());
}

#[tokio::test]
#[ignore]
async fn lrclib_lyrics_by_name() {
    let c = lrclib::Client::new(lrclib::DEFAULT_BASE);
    let song = lrclib::Song {
        title: "Never Gonna Give You Up".into(),
        artist: Some("Rick Astley".into()),
        duration: Some(213.0),
    };
    let l = c
        .find(&song)
        .await
        .unwrap()
        .0
        .expect("LRCLIB has this song");
    println!(
        "LRCLIB: synced={} {}",
        l.synced.is_some(),
        l.plain.lines().next().unwrap_or("")
    );
    assert!(l.synced.is_some());
}

/// The songs that started the NetEase source:
/// none of the other sites has their words.
#[tokio::test]
#[ignore]
async fn netease_lyrics_for_underground_songs() {
    let c = murmur_lyrics::netease::Client::new(murmur_lyrics::netease::DEFAULT_BASE);
    for title in ["à la mode", "warning 1313", "syxx illusions"] {
        let song = lrclib::Song {
            title: title.into(),
            artist: Some("Lucy Bedroque".into()),
            duration: None,
        };
        let out = c.find(&song).await.unwrap();
        println!(
            "NetEase {title}: found={} synced={} possible={:?}\n  {}",
            out.lyrics.is_some(),
            out.lyrics.as_ref().is_some_and(|l| l.synced.is_some()),
            out.possible,
            out.lyrics
                .as_ref()
                .map(|l| l.plain.lines().take(3).collect::<Vec<_>>().join(" / "))
                .unwrap_or_default()
        );
    }
}

/// Songs with messy titles, from a JSON list of `{title, artist, duration,
/// url}` in `MURMUR_TITLES`: what each
/// gets. Writes the answers beside the list.
#[tokio::test]
#[ignore]
async fn lyrics_for_messy_titles() {
    use futures_util::stream::{self, StreamExt};
    use murmur_lyrics::{deezer, netease, search_name, Lyrics, SongRef};
    #[derive(serde::Deserialize)]
    struct Item {
        title: String,
        artist: Option<String>,
        duration: Option<f64>,
        url: String,
    }
    tracing_subscriber::fmt()
        .with_env_filter("murmur_lyrics=debug")
        .with_ansi(false)
        .init();
    let path = std::env::var("MURMUR_TITLES").expect("a list of songs");
    let list: Vec<Item> = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let db = std::sync::Arc::new(murmur_core::Database::open_in_memory().unwrap());
    let lyrics = Lyrics::start_with(
        db,
        lrclib::DEFAULT_BASE,
        ytm::DEFAULT_BASE,
        netease::DEFAULT_BASE,
        std::time::Duration::ZERO,
    )
    .unwrap()
    .with_deezer(deezer::DEFAULT_BASE);
    let lyrics = &lyrics;
    let out: Vec<serde_json::Value> = stream::iter(list)
        .map(|i| async move {
            let r = SongRef {
                url: Some(i.url.clone()),
                title: Some(i.title.clone()),
                artist: i.artist.clone(),
                duration: i.duration,
                ..Default::default()
            };
            let before = std::time::Instant::now();
            let found = lyrics.lyrics(&r, false).await.map(|a| a.lyrics);
            let took = before.elapsed().as_secs_f64();
            let (error, found) = match found {
                Ok(f) => (None, f),
                Err(e) => (Some(e.to_string()), None),
            };
            serde_json::json!({
                "title": i.title, "artist": i.artist, "duration": i.duration, "url": i.url,
                "clean": search_name::clean(&i.title), "seconds": took, "error": error,
                "source": found.as_ref().map(|f| &f.source),
                "timed": found.as_ref().is_some_and(|f| f.lyrics.synced.is_some()),
                "instrumental": found.as_ref().is_some_and(|f| f.lyrics.instrumental),
                "ends": found.as_ref().and_then(|f| f.lyrics.synced.as_ref()?.last().map(|l| l.time)),
                "words": found.map(|f| f.lyrics.plain.lines().take(3).collect::<Vec<_>>().join(" / ")),
            })
        })
        .buffer_unordered(2)
        .collect()
        .await;
    std::fs::write(
        format!("{path}.out"),
        serde_json::to_string_pretty(&out).unwrap(),
    )
    .unwrap();
}
