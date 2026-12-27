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
    let l = c.find(&song).await.unwrap().expect("LRCLIB has this song");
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
