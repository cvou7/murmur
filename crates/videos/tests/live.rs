//! Against the real YouTube Music. Run by hand:
//! `cargo test -p murmur-videos --test live -- --ignored --nocapture`
//! Only a few public songs: asked too much, the site stops answering.

use std::sync::Arc;

use murmur_core::module::BoxFuture;
use murmur_core::ytmusic::Live;
use murmur_core::{Database, Tools};
use murmur_videos::about::OEmbed;
use murmur_videos::resolve::{Resolver, Streams};
use murmur_videos::{Videos, Wanted};

struct None_;
impl Resolver for None_ {
    fn streams(&self, _: String) -> BoxFuture<'_, anyhow::Result<Streams>> {
        Box::pin(async { anyhow::bail!("not here") })
    }
}

#[tokio::test]
#[ignore = "asks the real YouTube Music"]
async fn real_songs() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let v = Videos::with(
        db,
        Tools::path_only(),
        Arc::new(Live::new().unwrap()),
        Arc::new(OEmbed::new().unwrap()),
        Arc::new(None_),
    )
    .unwrap();
    for (artist, title, duration, url) in [
        ("Rick Astley", "Never Gonna Give You Up", 214.0, None),
        ("The Weeknd", "Blinding Lights", 200.0, None),
        (
            "Kendrick Lamar",
            "HUMBLE.",
            177.0,
            Some("https://music.youtube.com/watch?v=H4RELGc9su8"),
        ),
        (
            "MGMT",
            "Kids",
            303.0,
            Some("https://music.youtube.com/watch?v=VHb_XIql_gU"),
        ),
        ("Childish Gambino", "Redbone", 327.0, None),
        ("Kendrick Lamar", "FEAR.", 461.0, None),
    ] {
        let found = v
            .find(Wanted {
                title: title.into(),
                artist: Some(artist.into()),
                duration: Some(duration),
                url: url.map(str::to_string),
                file: None,
            })
            .await
            .unwrap();
        println!("{artist} - {title}: {found:?}");
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
}
