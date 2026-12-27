//! Asks the real YouTube Music. Run by hand: `cargo test -p murmur-duplicates --test live -- --ignored --nocapture`.

use murmur_duplicates::video::{self, How};

#[tokio::test]
#[ignore = "needs the internet"]
async fn a_music_video_leads_to_its_song() {
    let site = video::Live::new().unwrap();
    let c = video::check(&site, "dQw4w9WgXcQ").await.unwrap();
    println!("{c:?}");
    assert!(c.is_video);
    let song = c.song.unwrap();
    assert_eq!(song.how, How::SameArtist);
    assert_eq!(song.title, "Never Gonna Give You Up");
    // The song itself has nothing to swap.
    let own = video::check(&site, &song.video_id).await.unwrap();
    println!("{own:?}");
    assert!(!own.is_video);
}

#[tokio::test]
#[ignore = "needs the internet"]
async fn several_known_videos_find_their_songs() {
    let site = video::Live::new().unwrap();
    // Despacito, Shape of You, Gangnam Style, Bohemian Rhapsody, Smells Like Teen Spirit.
    let ids = [
        "kJQP7kiw5Fk",
        "JGwWNGJdvx8",
        "9bZkp7q19f0",
        "fJ9rUzIMcZQ",
        "hTWKbfoikeg",
    ];
    let mut found = 0;
    for id in ids {
        let c = video::check(&site, id).await.unwrap();
        println!(
            "{id} video={} {:?}",
            c.is_video,
            c.song
                .as_ref()
                .map(|s| (&s.title, &s.artists, s.duration, s.how))
        );
        found += usize::from(c.song.is_some());
    }
    assert!(found >= 4, "{found} of {}", ids.len());
}
