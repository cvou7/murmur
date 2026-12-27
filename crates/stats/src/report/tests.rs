use std::sync::Arc;

use murmur_core::Database;

use super::*;

/// 2026-01-01T00:00:00Z.
const JAN: i64 = 1_767_225_600;
const DAY: i64 = 86_400;

/// A database with the playback and ratings tables, as the app makes them.
fn db() -> Arc<Database> {
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.migrate("playback", murmur_playback::store::MIGRATIONS)
        .unwrap();
    db.migrate("ratings", murmur_ratings::store::MIGRATIONS)
        .unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO tracks (id, source, source_url, title, artist, album, duration) VALUES
               (1, 'local', NULL, 'Lights', 'Otuka', 'Night', 200),
               (2, 'soundcloud', 'https://soundcloud.com/a/b', 'B', 'Lucy & m8i', NULL, 100);",
        )
        .unwrap();
    db
}

struct Play<'a> {
    at: i64,
    kind: &'a str,
    track: Option<i64>,
    url: Option<&'a str>,
    title: &'a str,
    heard: Option<f64>,
}

impl Default for Play<'_> {
    fn default() -> Self {
        Play {
            at: JAN,
            kind: "play",
            track: None,
            url: None,
            title: "",
            heard: None,
        }
    }
}

fn play(db: &Database, p: Play) {
    db.conn()
        .execute(
            "INSERT INTO playback_plays (played_at, kind, track_id, source, url, title, listened, heard)
             VALUES (strftime('%Y-%m-%dT%H:%M:%SZ', ?1, 'unixepoch'), ?2, ?3, 'local', ?4, ?5, 50, ?6)",
            params![p.at, p.kind, p.track, p.url, p.title, p.heard],
        )
        .unwrap();
}

fn imported(db: &Database, at: i64, track: Option<i64>, title: &str) {
    db.conn()
        .execute(
            "INSERT INTO playback_imported_plays (source, played_at, track_id, artist, title)
             VALUES ('lastfm', strftime('%Y-%m-%dT%H:%M:%SZ', ?1, 'unixepoch'), ?2, 'Someone', ?3)",
            params![at, track, title],
        )
        .unwrap();
}

#[test]
fn an_empty_database_gives_an_empty_report() {
    let none = Database::open_in_memory().unwrap();
    assert_eq!(
        report(&none.conn(), None, None).unwrap(),
        Report::default(),
        "no play log at all"
    );
    assert_eq!(report(&db().conn(), None, None).unwrap(), Report::default());
}

#[test]
fn a_period_holds_its_own_plays_and_knows_what_came_before() {
    let db = db();
    let lights = |at| Play {
        at,
        track: Some(1),
        title: "old name",
        heard: Some(180.0),
        ..Default::default()
    };
    play(&db, lights(JAN - DAY));
    play(&db, lights(JAN));
    play(&db, lights(JAN + 40 * DAY));
    // Streamed before it was added: it counts for the song with that link.
    play(
        &db,
        Play {
            at: JAN + DAY,
            url: Some("https://soundcloud.com/a/b"),
            title: "B",
            ..Default::default()
        },
    );
    let r = report(&db.conn(), Some(JAN), Some(JAN + 30 * DAY)).unwrap();
    assert_eq!(r.events.len(), 2, "not the one before, nor the one after");
    assert_eq!(r.events[0].at, JAN);
    assert_eq!(r.events[0].heard, Some(180.0));
    assert_eq!(r.events[1].heard, None);
    assert_eq!(r.songs[0].title, "Lights", "the library's names");
    assert!(r.songs[0].earlier);
    assert_eq!(r.songs[1].track_id, Some(2));
    assert!(!r.songs[1].earlier);
    assert_eq!(r.earlier_artists, vec![(Some(1), "Otuka".to_string())]);
    assert_eq!(r.first_play, Some(JAN - DAY));
}

#[test]
fn imported_plays_join_and_skips_are_marked() {
    let db = db();
    play(
        &db,
        Play {
            track: Some(1),
            ..Default::default()
        },
    );
    play(
        &db,
        Play {
            at: JAN + 10,
            kind: "skip",
            track: Some(1),
            heard: Some(8.0),
            ..Default::default()
        },
    );
    imported(&db, JAN + DAY, Some(1), "Lights");
    imported(&db, JAN + DAY + 500, None, "Elsewhere");
    imported(&db, JAN + DAY + 900, None, "elsewhere ");
    let r = report(&db.conn(), None, None).unwrap();
    assert_eq!(r.events.len(), 5);
    assert_eq!(r.events.iter().filter(|e| e.skip).count(), 1);
    assert_eq!(r.events[2].from, "lastfm");
    assert_eq!(
        r.songs.len(),
        2,
        "an unmatched song is one song by its names"
    );
    assert_eq!(r.songs[1].source, "");
}

#[test]
fn another_players_totals_join_all_time_only_and_never_twice() {
    let db = db();
    db.conn()
        .execute(
            "INSERT INTO playback_imported_counts (track_id, source, plays) VALUES (1, 'musicbee', 10)",
            [],
        )
        .unwrap();
    // Three of those ten are also dated plays; Murmur's own play is on top.
    for i in 0..3 {
        imported(&db, JAN + i * DAY, Some(1), "Lights");
    }
    play(
        &db,
        Play {
            at: JAN + 5 * DAY,
            track: Some(1),
            ..Default::default()
        },
    );
    let all = report(&db.conn(), None, None).unwrap();
    assert_eq!(all.undated, vec![(0, 7)]);
    assert_eq!(all.events.len(), 4);
    let total = all.events.len() as u64 + all.undated[0].1;
    assert_eq!(
        total,
        murmur_playback::plays::counts_by_track(&db.conn()).unwrap()[&1],
        "the same number the Plays column shows"
    );
    let month = report(&db.conn(), Some(JAN), Some(JAN + 30 * DAY)).unwrap();
    assert!(month.undated.is_empty());
    assert!(month.songs[0].earlier, "MusicBee knew it already");
}

#[test]
fn ratings_go_with_their_songs() {
    let db = db();
    db.conn()
        .execute_batch(
            "INSERT INTO ratings (track_id, rating, rated_at) VALUES
               (1, 74, '2025-06-01T00:00:00Z'), (2, 90, '2026-01-02T00:00:00Z');",
        )
        .unwrap();
    play(
        &db,
        Play {
            track: Some(1),
            ..Default::default()
        },
    );
    let r = report(&db.conn(), Some(JAN), Some(JAN + 30 * DAY)).unwrap();
    assert_eq!(r.songs[0].rating, Some(7.4));
    assert_eq!(r.songs[0].rated_at, None, "rated before the period");
    assert_eq!(
        r.songs[1].rating,
        Some(9.0),
        "rated in it, though not played"
    );
    assert!(r.songs[1].rated_at.is_some());
}

#[test]
fn a_past_day_holds_what_was_played_and_added_on_it() {
    let db = db();
    db.conn()
        .execute_batch(
            "UPDATE tracks SET added_at = '2025-01-01T09:00:00Z' WHERE id = 2;
                        UPDATE tracks SET added_at = '2025-06-01T09:00:00Z' WHERE id = 1;",
        )
        .unwrap();
    for at in [JAN, JAN + 60, JAN + DAY] {
        play(
            &db,
            Play {
                at,
                track: Some(1),
                ..Default::default()
            },
        );
    }
    imported(&db, JAN + 120, None, "Elsewhere");
    let last_year = JAN - 365 * DAY;
    let got = days(
        &db.conn(),
        &[(JAN, JAN + DAY), (last_year, last_year + DAY), (0, DAY)],
    )
    .unwrap();
    assert_eq!(got.len(), 2, "an empty day is left out");
    let titles: Vec<_> = got[0]
        .played
        .iter()
        .map(|s| (s.title.as_str(), s.plays))
        .collect();
    assert_eq!(titles, [("Lights", 2), ("Elsewhere", 1)]);
    assert!(got[0].added.is_empty());
    assert_eq!(got[1].added[0].track_id, Some(2));
    assert!(got[1].played.is_empty());
}
