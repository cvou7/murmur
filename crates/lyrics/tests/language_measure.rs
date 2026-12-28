//! How often the language of real lyrics is recognized, and how often wrongly.
//! Needs a file of labelled lyrics, so it's run by hand:
//!
//!   LYRICS_SAMPLE=lyrics.json cargo test -p murmur-lyrics --release \
//!     --test language_measure -- --ignored --nocapture
//!
//! The file is a list of `[language code, title, [lines]]`.

use std::collections::BTreeMap;

use murmur_lyrics::language::source;
use murmur_lyrics::translate::language;

#[test]
#[ignore = "needs a file of labelled lyrics"]
fn recognizes_real_lyrics() {
    let path = std::env::var("LYRICS_SAMPLE").expect("LYRICS_SAMPLE");
    let text = std::fs::read_to_string(path).unwrap();
    let songs: Vec<(String, String, Vec<String>)> = serde_json::from_str(&text).unwrap();
    // Any target but the song's own says what it was taken for.
    let guess = |lines: &[&str]| {
        ["en", "ru"]
            .iter()
            .find_map(|into| source(lines, language(into).unwrap()))
            .map(|s| s.language.code)
    };
    // Songs, recognized, taken for another.
    let mut seen: BTreeMap<&str, [usize; 3]> = BTreeMap::new();
    for (label, title, lines) in &songs {
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let row = seen.entry(label).or_default();
        row[0] += 1;
        match guess(&lines) {
            Some(code) if code == label => row[1] += 1,
            Some(code) => {
                row[2] += 1;
                println!("{label} taken for {code}: {title}");
            }
            None => {}
        }
    }
    for (label, [songs, right, wrong]) in seen {
        println!("{label}: {songs} songs, {right} right, {wrong} wrong");
    }
}
