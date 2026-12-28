//! Latin letters under the lyrics, switched by the setting.

use std::sync::Arc;
use std::time::Duration;

use murmur_core::Database;
use murmur_lyrics::own::OwnLine;
use murmur_lyrics::translate::{model, Models};
use murmur_lyrics::{Lyrics, LyricsSettings, SongRef};

#[test]
fn answers_carry_latin_letters_only_when_switched_on() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let nowhere = "http://127.0.0.1:9";
    let lyrics = Lyrics::start_with(db, nowhere, nowhere, nowhere, Duration::ZERO).unwrap();
    let song = SongRef {
        url: Some("https://music.youtube.com/watch?v=abcdefghijk".into()),
        title: Some("Song".into()),
        ..Default::default()
    };
    let lines: Vec<OwnLine> =
        serde_json::from_value(serde_json::json!([{"text": "Мы"}, {"text": "oh"}])).unwrap();

    let (off, _) = lyrics.set_own(&song, Some(lines.clone()), false).unwrap();
    let off = off.romanized.expect("says what it could write");
    assert_eq!(off.kind, "cyrillic");
    assert!(off.lines.is_empty());

    let mut settings: LyricsSettings = lyrics.settings().unwrap();
    assert!(!settings.romanize, "off by default");
    settings.romanize = true;
    lyrics.set_settings(settings).unwrap();
    let (on, _) = lyrics.set_own(&song, Some(lines), false).unwrap();
    assert_eq!(on.romanized.unwrap().lines, ["My", ""]);
}

#[test]
fn a_translation_in_the_lyrics_comes_before_a_machine_one() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let nowhere = "http://127.0.0.1:9";
    let lyrics = Lyrics::start_with(db, nowhere, nowhere, nowhere, Duration::ZERO).unwrap();
    let song = SongRef {
        url: Some("https://music.youtube.com/watch?v=abcdefghijk".into()),
        title: Some("Song".into()),
        ..Default::default()
    };
    let lines: Vec<OwnLine> = serde_json::from_value(serde_json::json!([
        {"text": "Я жду", "time": 1.0}, {"text": "I am waiting for you", "time": 1.0},
        {"text": "Мой город", "time": 5.0}, {"text": "The city of mine", "time": 5.0},
    ]))
    .unwrap();
    let mut settings = lyrics.settings().unwrap();
    assert!(!settings.translate, "off by default");
    let (off, _) = lyrics.set_own(&song, Some(lines.clone()), false).unwrap();
    let off = off.translation.unwrap();
    assert_eq!(
        (off.source, off.lines.len(), off.hide.len()),
        ("lyrics", 0, 0)
    );

    settings.translate = true;
    lyrics.set_settings(settings).unwrap();
    let (on, _) = lyrics.set_own(&song, Some(lines), false).unwrap();
    let on = on.translation.unwrap();
    assert_eq!(
        on.lines,
        ["I am waiting for you", "", "The city of mine", ""]
    );
    assert_eq!(on.hide, [1, 3]);
}

#[tokio::test]
async fn a_machine_translation_asks_for_its_model_first() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let nowhere = "http://127.0.0.1:9";
    let folder = tempfile::tempdir().unwrap();
    let lyrics = Lyrics::start_with(db, nowhere, nowhere, nowhere, Duration::ZERO)
        .unwrap()
        .with_models(Models::new(Some(folder.path().into()), nowhere));
    let song = SongRef {
        url: Some("https://music.youtube.com/watch?v=abcdefghijk".into()),
        title: Some("Song".into()),
        ..Default::default()
    };
    let lines: Vec<OwnLine> =
        serde_json::from_value(serde_json::json!([{"text": "Я жду"}])).unwrap();
    lyrics.set_own(&song, Some(lines), false).unwrap();

    let t = lyrics.translated(&song).await.unwrap();
    assert_eq!((t.state, t.needs.len()), ("needs_model", 1));
    assert_eq!(t.needs[0].name, "Russian to English");
    assert!(t.needs[0].size > 20_000_000 && !t.needs[0].installed);

    // A download that fails says so and leaves nothing behind.
    let ru = model("ru").unwrap();
    lyrics.models().download(ru).unwrap();
    for _ in 0..100 {
        if lyrics.models().info(ru).downloaded.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let info = lyrics.models().info(ru);
    assert!(info.error.is_some() && !info.installed);
}

#[tokio::test]
async fn into_the_owners_language() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let nowhere = "http://127.0.0.1:9";
    let lyrics = Lyrics::start_with(db, nowhere, nowhere, nowhere, Duration::ZERO).unwrap();
    let song = SongRef {
        url: Some("https://music.youtube.com/watch?v=abcdefghijk".into()),
        title: Some("Song".into()),
        ..Default::default()
    };
    let set = |text: &[&str]| {
        let lines: Vec<OwnLine> = text
            .iter()
            .map(|t| OwnLine {
                text: t.to_string(),
                time: None,
            })
            .collect();
        lyrics.set_own(&song, Some(lines), false).unwrap().0
    };
    let mut settings = lyrics.settings().unwrap();
    assert_eq!(settings.translate_into, "en", "English unless picked");
    settings.translate = true;
    settings.translate_into = "ru".into();
    lyrics.set_settings(settings).unwrap();

    // Already in it: nothing to show.
    assert!(set(&["Город засыпает", "Я жду"]).translation.is_none());
    // Two steps, through English.
    let offer = set(&["君の声", "夜の空"]).translation.unwrap();
    assert_eq!((offer.source, offer.into.code), ("machine", "ru"));
    let t = lyrics.translated(&song).await.unwrap();
    assert_eq!((t.from.code, t.into.code), ("ja", "ru"));
    let ids: Vec<&str> = t.needs.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["ja", "en-ru"]);
}
