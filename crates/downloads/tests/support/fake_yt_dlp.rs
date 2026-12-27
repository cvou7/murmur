//! A stand-in for yt-dlp (and ffmpeg, ffprobe and node) used by the
//! integration tests. It answers the same commands the backend sends, prints
//! the same machine-readable lines, and writes a small file instead of
//! downloading anything.

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-version") {
        println!("2099.01.01");
        return;
    }
    let value_of = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };

    if args.iter().any(|a| a == "--dump-single-json") {
        let url = args.last().cloned().unwrap_or_default();
        if url.contains("v=agegated") {
            eprintln!("ERROR: [youtube] agegated001: Sign in to confirm your age. This video may be inappropriate for some users.");
            std::process::exit(1);
        }
        if url.contains("fail") {
            eprintln!("WARNING: [youtube] a warning first");
            eprintln!("ERROR: [youtube] failfailfai: Video unavailable");
            std::process::exit(1);
        }
        let info = if let Some(id) = url
            .split("v=")
            .nth(1)
            .filter(|id| id.starts_with("cleanme"))
        {
            // A music video uploaded by the artist's channel.
            serde_json::json!({
                "extractor_key": "Youtube", "id": id,
                "title": "The Artist - Clean Me (Official Video) [HD]",
                "uploader": "TheArtistVEVO",
                "webpage_url": format!("https://www.youtube.com/watch?v={id}"),
            })
        } else if let Some(id) = url.split("v=").nth(1).filter(|id| id.starts_with("repost")) {
            // Someone else's song on another account.
            serde_json::json!({
                "extractor_key": "Youtube", "id": id,
                "title": "Somebody - Their Song (prod. x)",
                "uploader": "Reposter",
                "webpage_url": format!("https://www.youtube.com/watch?v={id}"),
            })
        } else if let Some(id) = url.split("v=").nth(1) {
            serde_json::json!({
                "extractor_key": "Youtube", "id": id, "title": format!("Song {id}"),
                "uploader": "Uploader", "artist": "Artist",
                "webpage_url": format!("https://www.youtube.com/watch?v={id}"),
                "thumbnail": format!("https://i.ytimg.com/vi/{id}/maxresdefault.jpg"),
                "formats": [{"format_id": "251"}],
            })
        } else {
            // Every SoundCloud link in the tests, short or long, is the same track.
            serde_json::json!({
                "extractor_key": "Soundcloud", "id": "1001", "title": "SC Song",
                "uploader": "sc artist",
                "webpage_url": "https://soundcloud.com/artist/song",
            })
        };
        println!("{info}");
        return;
    }

    if let Some(info_path) = value_of("--load-info-json") {
        let info: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(info_path).unwrap()).unwrap();
        let dir = PathBuf::from(value_of("--paths").unwrap());
        let name = format!(
            "{} - {} [{}].opus",
            info["artist"]
                .as_str()
                .or(info["uploader"].as_str())
                .unwrap(),
            info["title"].as_str().unwrap(),
            info["id"].as_str().unwrap()
        );
        let path = dir.join(name);
        println!(
            r#"murmur-progress {{"downloaded":0,"total":NA,"estimate":NA,"speed":NA,"eta":NA}}"#
        );
        println!(
            r#"murmur-progress {{"downloaded":512,"total":1024,"estimate":NA,"speed":1000.5,"eta":1}}"#
        );
        println!(
            r#"murmur-progress {{"downloaded":1024,"total":1024,"estimate":NA,"speed":1000.5,"eta":0}}"#
        );
        eprintln!(r#"murmur-pp {{"status":"started","pp":"ExtractAudio"}}"#);
        std::fs::write(&path, b"not really audio").unwrap();
        println!(
            "murmur-file {}",
            serde_json::to_string(&path.display().to_string()).unwrap()
        );
        return;
    }
    eprintln!("ERROR: fake yt-dlp got an unexpected command: {args:?}");
    std::process::exit(2);
}
