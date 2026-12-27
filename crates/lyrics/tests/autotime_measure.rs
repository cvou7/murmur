//! Measures auto-timing on real recordings. Not run by default:
//! it downloads the models (up to 0.7 GB for every language) and takes minutes per song.
//!
//! `MURMUR_AUTOTIME_FILES=<folder to keep the models>
//!  MURMUR_AUTOTIME_SONGS=<list.json: [{"file","lines":[],"truth":[]}]>
//!  cargo test --release -p murmur-lyrics --test autotime_measure -- --ignored --nocapture`

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use murmur_lyrics::autotime::{catalog, run, Files, Hearing};

#[derive(serde::Deserialize)]
struct Song {
    file: PathBuf,
    lines: Vec<String>,
    truth: Vec<f64>,
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads models and needs recordings"]
async fn measure() {
    let folder = std::env::var("MURMUR_AUTOTIME_FILES").expect("where to keep the models");
    let list = std::env::var("MURMUR_AUTOTIME_SONGS").expect("the list of songs");
    let songs: Vec<Song> = serde_json::from_slice(&std::fs::read(list).unwrap()).unwrap();
    let files = Files::new(Some(folder.into()), catalog());
    let (mut all, mut kept, mut good) = (0, 0, 0);
    for song in songs {
        let lines: Vec<&str> = song.lines.iter().map(String::as_str).collect();
        let hearing = Hearing::of(&lines);
        if !files.installed(hearing) {
            files.download(hearing).unwrap();
            while files.info(Some(hearing)).downloaded.is_some() {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            let error = files.info(Some(hearing)).error;
            assert!(files.installed(hearing), "{error:?}");
        }
        let stop = AtomicBool::new(false);
        let watch = run::Watch {
            stop: &stop,
            progress: &|_| {},
        };
        let began = Instant::now();
        let times = run::time_lines(&files, "ffmpeg".as_ref(), &song.file, &lines, &watch).unwrap();
        let timed: Vec<(f64, f64)> = times
            .iter()
            .zip(&song.truth)
            .filter_map(|(t, truth)| Some(((*t)?, *truth)))
            .collect();
        let right = timed
            .iter()
            .filter(|(t, truth)| (t - truth).abs() < 1.0)
            .count();
        println!(
            "{:>4.0}s  {right:>3}/{:<3} of {:<3} {}",
            began.elapsed().as_secs_f64(),
            timed.len(),
            lines.len(),
            song.file.file_name().unwrap_or_default().to_string_lossy(),
        );
        (all, kept, good) = (all + lines.len(), kept + timed.len(), good + right);
    }
    println!("total: {all} lines, {kept} timed, {good} within a second");
}
