//! A MusicBee library file and playlists folder, previewed and imported.

use std::sync::Arc;

use murmur_core::tracks::{self, NewTrack};
use murmur_core::Database;
use murmur_musicbee::store::{self, DateChange, RatedSong, Record};
use murmur_musicbee::{preview, xml};

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple Computer//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Major Version</key><integer>1</integer>
  <key>Tracks</key>
  <dict>
    <key>1</key>
    <dict>
      <key>Track ID</key><integer>1</integer>
      <key>Name</key><string>Song A</string>
      <key>Artist</key><string>Artist</string>
      <key>Rating</key><integer>90</integer>
      <key>Play Count</key><integer>12</integer>
      <key>Skip Count</key><integer>2</integer>
      <key>Play Date UTC</key><date>2026-11-30T21:00:00Z</date>
      <key>Date Added</key><date>2021-03-04T05:06:07Z</date>
      <key>Location</key><string>file://localhost/D:/Music/Library/Rap/Song%20A.mp3</string>
    </dict>
    <key>2</key>
    <dict>
      <key>Track ID</key><integer>2</integer>
      <key>Name</key><string>Song B</string>
      <key>Rating</key><integer>40</integer>
      <key>Rating Computed</key><true/>
      <key>Location</key><string>file://localhost/D:/Music/Library/Rock/B.flac</string>
    </dict>
    <key>3</key>
    <dict>
      <key>Track ID</key><integer>3</integer>
      <key>Name</key><string>Gone</string>
      <key>Rating</key><integer>100</integer>
      <key>Location</key><string>file://localhost/D:/Music/Library/Gone.mp3</string>
    </dict>
  </dict>
  <key>Playlists</key>
  <array>
    <dict><key>Name</key><string>Library</string><key>Master</key><true/></dict>
    <dict>
      <key>Name</key><string>Gym</string>
      <key>Playlist Items</key>
      <array>
        <dict><key>Track ID</key><integer>2</integer></dict>
        <dict><key>Track ID</key><integer>1</integer></dict>
        <dict><key>Track ID</key><integer>3</integer></dict>
      </array>
    </dict>
    <dict><key>Name</key><string>Top rated</string><key>Smart Info</key><data>AA==</data></dict>
  </array>
</dict>
</plist>
"#;

fn library() -> (Arc<Database>, i64, i64) {
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.migrate("musicbee", store::MIGRATIONS).unwrap();
    let add = |path: &str, title: &str| {
        tracks::insert_or_get(
            &db.conn(),
            &NewTrack {
                source: "local".into(),
                title: title.into(),
                file_path: Some(path.into()),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id
    };
    // Stored with other case: Windows paths match whatever the case.
    let a = add(r"d:\music\library\rap\song a.mp3", "Song A");
    let b = add(r"D:\Music\Library\Rock\B.flac", "Song B");
    (db, a, b)
}

#[test]
fn the_library_file_is_read_as_musicbee_writes_it() {
    let dir = tempfile::tempdir().unwrap();
    let x = dir.path().join("iTunes Music Library.xml");
    std::fs::write(&x, XML).unwrap();
    let lib = xml::read(&x).unwrap();
    assert_eq!(lib.songs.len(), 3);
    let a = lib
        .songs
        .iter()
        .find(|s| s.title.as_deref() == Some("Song A"))
        .unwrap();
    assert_eq!(a.path, r"D:\Music\Library\Rap\Song A.mp3");
    assert_eq!(a.rating, Some(9.0), "four and a half stars");
    assert_eq!((a.plays, a.skips), (12, 2));
    assert_eq!(a.last_played.as_deref(), Some("2026-11-30T21:00:00Z"));
    let b = lib
        .songs
        .iter()
        .find(|s| s.title.as_deref() == Some("Song B"))
        .unwrap();
    assert_eq!(
        b.rating, None,
        "an album's computed rating isn't the song's"
    );
    assert_eq!(lib.playlists.len(), 2);
    assert!(lib
        .playlists
        .iter()
        .any(|p| p.name == "Top rated" && p.auto));
}

#[test]
fn preview_matches_by_file_and_saves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let x = dir.path().join("lib.xml");
    std::fs::write(&x, XML).unwrap();
    let (db, a, b) = library();
    let before = tracks::list(&db.conn(), 100).unwrap();
    let p = preview::build(&db.conn(), Some(&x), None).unwrap();
    assert_eq!(tracks::list(&db.conn(), 100).unwrap(), before);
    assert_eq!((p.songs, p.matched, p.not_found_count), (3, 2, 1));
    assert_eq!(p.ratings.len(), 1);
    assert_eq!((p.ratings[0].track_id, p.ratings[0].rating), (a, 9.0));
    assert_eq!(p.counts.len(), 1);
    assert_eq!(p.dates.len(), 1, "only earlier dates");
    // No playlists folder: the file's own, in order, auto ones only listed.
    assert_eq!(p.playlists.len(), 1);
    assert_eq!(p.playlists[0].track_ids, vec![b, a]);
    assert_eq!(p.playlists[0].missing, 1);
    assert_eq!(p.auto_playlists, vec!["Top rated".to_string()]);
}

#[test]
fn the_playlists_folder_wins_and_keeps_one_level_of_folders() {
    let dir = tempfile::tempdir().unwrap();
    let lists = dir.path().join("Playlists");
    std::fs::create_dir_all(lists.join("Moods")).unwrap();
    std::fs::write(
        lists.join("Gym.m3u"),
        "#EXTM3U\r\nD:\\Music\\Library\\Rap\\Song A.mp3\r\nD:\\nope.mp3\r\n",
    )
    .unwrap();
    std::fs::write(
        lists.join("Moods").join("Chill.m3u8"),
        "\u{feff}D:/Music/Library/Rock/B.flac\n",
    )
    .unwrap();
    std::fs::write(lists.join("Top.xautopf"), "<x/>").unwrap();
    let (db, a, b) = library();
    let p = preview::build(&db.conn(), None, Some(&lists)).unwrap();
    assert_eq!(p.playlists.len(), 2, "{:?}", p.playlists);
    let chill = p.playlists.iter().find(|l| l.name == "Chill").unwrap();
    assert_eq!(chill.folder.as_deref(), Some("Moods"));
    assert_eq!(chill.track_ids, vec![b]);
    let gym = p.playlists.iter().find(|l| l.name == "Gym").unwrap();
    assert_eq!((gym.track_ids.clone(), gym.missing), (vec![a], 1));
    assert_eq!(p.auto_playlists, vec!["Top.xautopf".to_string()]);
}

#[test]
fn an_import_is_recorded_and_undone_exactly() {
    let (db, a, _) = library();
    let added = |id: i64| tracks::get(&db.conn(), id).unwrap().unwrap().added_at;
    let was = added(a);
    let imp = store::save(
        &mut db.conn(),
        Record {
            ratings: vec![RatedSong {
                track_id: a,
                rating: 9.0,
            }],
            playlist_ids: vec![7],
            counts: true,
            dates: vec![
                DateChange {
                    track_id: a,
                    date_added: "2021-03-04T05:06:07Z".into(),
                    before: None,
                },
                // Later than Murmur's: left alone.
                DateChange {
                    track_id: a,
                    date_added: "2999-01-01T00:00:00Z".into(),
                    before: None,
                },
            ],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(added(a), "2021-03-04T05:06:07Z");
    assert_eq!(imp.record.dates.len(), 1);
    assert_eq!(store::last(&db.conn()).unwrap().unwrap().id, imp.id);

    let undone = store::undo(&mut db.conn(), imp.id).unwrap().unwrap();
    assert!(undone.undone_at.is_some());
    assert_eq!(undone.record.playlist_ids, vec![7]);
    assert_eq!(added(a), was);
    assert!(store::last(&db.conn()).unwrap().is_none());
}

/// MusicBee writes U+FFFD for characters it can't put in the XML; the file is
/// found by the rest of its name and its size.
#[cfg(windows)]
#[test]
fn a_name_musicbee_mangled_is_found_by_the_rest_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("Artist - deep end \u{2606} stay.flac");
    std::fs::write(&real, b"0123456789").unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let id = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "local".into(),
            title: "deep end".into(),
            file_path: Some(real.display().to_string()),
            ..Default::default()
        },
    )
    .unwrap()
    .0
    .id;
    let mangled = format!(
        "{}\\Artist - deep end %EF%BF%BD stay.flac",
        dir.path().display().to_string().replace('\\', "/")
    );
    let xml = XML
        .replace(
            "file://localhost/D:/Music/Library/Rap/Song%20A.mp3",
            &format!(
                "file://localhost/{}",
                mangled.replace('\\', "/").replace(' ', "%20")
            ),
        )
        .replace(
            "<key>Name</key><string>Song A</string>",
            "<key>Name</key><string>Song A</string><key>Size</key><integer>10</integer>",
        );
    let x = dir.path().join("lib.xml");
    std::fs::write(&x, xml).unwrap();
    let p = preview::build(&db.conn(), Some(&x), None).unwrap();
    assert!(
        p.ratings.iter().any(|r| r.track_id == id),
        "{:?}",
        p.not_found
    );
}
