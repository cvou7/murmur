use super::*;
use murmur_core::Database;
use serde_json::json;

const NOW: i64 = 1_800_000_000; // 2027-01-15

struct Lib {
    db: Database,
}

impl Lib {
    fn new() -> Lib {
        let db = Database::open_in_memory().unwrap();
        db.migrate("playlists", murmur_playlists::store::MIGRATIONS)
            .unwrap();
        db.migrate("ratings", murmur_ratings::store::MIGRATIONS)
            .unwrap();
        db.conn()
            .execute_batch(murmur_playback::plays::MIGRATION_SQL)
            .unwrap();
        Lib { db }
    }

    fn song(&self, title: &str, artist: &str, album: Option<&str>, secs: f64) -> i64 {
        let c = self.db.conn();
        c.execute(
            "INSERT INTO tracks (source, source_id, title, artist, album, duration)
             VALUES ('youtube', ?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![title, title, artist, album, secs],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn sql(&self, q: &str, p: impl rusqlite::Params) {
        self.db.conn().execute(q, p).unwrap();
    }

    fn playlist(&self, name: &str, folder: Option<i64>, songs: &[i64]) -> i64 {
        self.sql(
            "INSERT INTO playlists (name, folder_id) VALUES (?1, ?2)",
            rusqlite::params![name, folder],
        );
        let id = self.db.conn().last_insert_rowid();
        for (i, s) in songs.iter().enumerate() {
            self.sql(
                "INSERT INTO playlist_entries (playlist_id, track_id, position) VALUES (?1, ?2, ?3)",
                rusqlite::params![id, s, i as i64],
            );
        }
        id
    }

    fn folder(&self, name: &str, parent: Option<i64>) -> i64 {
        self.sql(
            "INSERT INTO playlist_folders (name, parent_id) VALUES (?1, ?2)",
            rusqlite::params![name, parent],
        );
        self.db.conn().last_insert_rowid()
    }

    fn run(&self, spec: Spec) -> Vec<String> {
        evaluate(&self.db.conn(), &spec, NOW)
            .unwrap()
            .into_iter()
            .map(|t| t.title)
            .collect()
    }
}

fn rule(v: serde_json::Value) -> Rule {
    serde_json::from_value(v).unwrap()
}

fn all(rules: Vec<Rule>) -> Spec {
    let rules = rules.into_iter().map(Node::Rule).collect();
    Spec {
        match_all: true,
        rules,
        sort: SortKey::Title,
        descending: false,
        limit: None,
    }
}

fn text(field: &str, op: &str, v: &str) -> Rule {
    rule(json!({"field": field, "op": op, "value": v}))
}

#[test]
fn no_rules_means_no_songs_until_a_limit_asks_for_some() {
    let l = Lib::new();
    l.song("b", "x", None, 100.0);
    l.song("a", "x", None, 100.0);
    assert!(l.run(all(vec![])).is_empty());
    let mut first = all(vec![]);
    first.limit = Some(1);
    assert_eq!(l.run(first), ["a"]);
}

#[test]
fn a_group_mixes_or_into_and() {
    let l = Lib::new();
    l.song("a1", "A", None, 100.0);
    l.song("a2", "A", None, 100.0);
    l.song("b1", "B", None, 100.0);
    l.song("c1", "C", None, 100.0);
    let either = Node::Group(Group {
        match_all: false,
        rules: vec![text("artist", "is", "a"), text("artist", "is", "b")],
    });
    // (A or B) and the title has a 1.
    let mut spec = all(vec![text("title", "contains", "1")]);
    spec.rules.push(either.clone());
    assert_eq!(l.run(spec), ["a1", "b1"]);
    // C, or both of a group.
    let both = Node::Group(Group {
        match_all: true,
        rules: vec![text("artist", "is", "a"), text("title", "contains", "2")],
    });
    let mut spec = all(vec![text("artist", "is", "c")]);
    spec.match_all = false;
    spec.rules.push(both);
    assert_eq!(l.run(spec), ["a2", "c1"]);
}

#[test]
fn rules_saved_before_groups_still_read_and_groups_are_checked() {
    let old: Spec = serde_json::from_value(json!({
        "match_all": false,
        "rules": [{"field": "title", "op": "is", "value": "x"}],
        "sort": "title",
    }))
    .unwrap();
    assert!(matches!(old.rules[0], Node::Rule(_)));
    let grouped = json!({"match_all": true, "sort": "title", "rules": [{"match_all": false, "rules": [{"field": "title", "op": "is", "value": "x"}]}]});
    let s: Spec = serde_json::from_value(grouped).unwrap();
    assert!(check(&s).is_ok());
    let mut empty = s.clone();
    empty.rules = vec![Node::Group(Group {
        match_all: true,
        rules: vec![],
    })];
    assert!(check(&empty).is_err());
    let mut many = s.clone();
    many.rules = vec![Node::Group(Group {
        match_all: true,
        rules: vec![text("title", "is", "x"); MAX_RULES + 1],
    })];
    assert!(check(&many).is_err());
    // A group inside a group isn't a thing.
    let deep = json!({"match_all": true, "sort": "title", "rules": [{"match_all": true, "rules": [{"match_all": true, "rules": []}]}]});
    assert!(serde_json::from_value::<Spec>(deep).is_err());
}

#[test]
fn text_rules_ignore_case_accents_and_punctuation() {
    let l = Lib::new();
    l.song("Don't Stop", "Beyoncé & Co", Some("Réunion"), 100.0);
    l.song("Other", "Someone", None, 100.0);
    assert_eq!(
        l.run(all(vec![text("title", "contains", "dont")])),
        ["Don't Stop"]
    );
    assert_eq!(
        l.run(all(vec![text("artist", "is", "beyonce and co")])),
        ["Don't Stop"]
    );
    assert_eq!(
        l.run(all(vec![text("album", "starts_with", "reunion")])),
        ["Don't Stop"]
    );
    assert_eq!(
        l.run(all(vec![text("title", "not_contains", "stop")])),
        ["Other"]
    );
    assert_eq!(
        l.run(all(vec![rule(json!({"field": "album", "op": "empty"}))])),
        ["Other"]
    );
    assert_eq!(
        l.run(all(vec![rule(
            json!({"field": "album", "op": "not_empty"})
        )])),
        ["Don't Stop"]
    );
}

#[test]
fn all_needs_every_rule_and_any_needs_one() {
    let l = Lib::new();
    l.song("a1", "A", None, 100.0);
    l.song("a2", "A", None, 100.0);
    l.song("b1", "B", None, 100.0);
    let rules = vec![text("artist", "is", "a"), text("title", "contains", "2")];
    assert_eq!(l.run(all(rules.clone())), ["a2"]);
    let mut any = all(rules);
    any.match_all = false;
    assert_eq!(l.run(any), ["a1", "a2"]);
}

#[test]
fn ratings_plays_and_lengths_compare_as_numbers() {
    let l = Lib::new();
    let a = l.song("a", "x", None, 180.0); // 3 min
    let b = l.song("b", "x", None, 300.0); // 5 min
    let _c = l.song("c", "x", None, 60.0);
    l.sql(
        "INSERT INTO ratings (track_id, rating) VALUES (?1, 85)",
        [a],
    );
    l.sql(
        "INSERT INTO ratings (track_id, rating) VALUES (?1, 40)",
        [b],
    );
    for _ in 0..3 {
        l.sql(
            "INSERT INTO playback_plays (played_at, kind, track_id, source, listened) VALUES ('2027-01-01T00:00:00Z', 'play', ?1, 'youtube', 100)",
            [a],
        );
    }
    l.sql(
        "INSERT INTO playback_plays (played_at, kind, track_id, source, listened) VALUES ('2027-01-01T00:00:00Z', 'skip', ?1, 'youtube', 10)",
        [b],
    );
    let n = |f: &str, op: &str, v: f64| rule(json!({"field": f, "op": op, "value": v}));
    assert_eq!(l.run(all(vec![n("rating", "ge", 8.5)])), ["a"]);
    assert_eq!(l.run(all(vec![n("rating", "lt", 5.0)])), ["b"]);
    assert_eq!(
        l.run(all(vec![rule(json!({"field": "rating", "op": "empty"}))])),
        ["c"]
    );
    assert_eq!(
        l.run(all(vec![n("plays", "is", 0.0)])),
        ["b", "c"],
        "skips are not plays"
    );
    assert_eq!(l.run(all(vec![n("plays", "ge", 3.0)])), ["a"]);
    assert_eq!(
        l.run(all(vec![rule(
            json!({"field": "length", "op": "between", "value": 5.0, "value2": 3.0})
        )])),
        ["a", "b"]
    );
    assert_eq!(l.run(all(vec![n("length", "lt", 2.0)])), ["c"]);
}

#[test]
fn imported_play_totals_count() {
    let l = Lib::new();
    let a = l.song("a", "x", None, 100.0);
    l.db.conn()
        .execute_batch(murmur_playback::plays::IMPORTED_SQL)
        .unwrap();
    l.sql("INSERT INTO playback_imported_counts (track_id, source, plays) VALUES (?1, 'musicbee', 12)", [a]);
    let r = rule(json!({"field": "plays", "op": "gt", "value": 10}));
    assert_eq!(l.run(all(vec![r])), ["a"]);
}

#[test]
fn year_comes_from_the_release_date_and_unknown_is_findable() {
    let l = Lib::new();
    let a = l.song("a", "x", None, 100.0);
    let _b = l.song("b", "x", None, 100.0);
    l.sql(
        "INSERT INTO track_dates (track_id, released) VALUES (?1, '2019-05-16')",
        [a],
    );
    let y = |op: &str, v: f64| rule(json!({"field": "year", "op": op, "value": v}));
    assert_eq!(l.run(all(vec![y("is", 2019.0)])), ["a"]);
    assert_eq!(l.run(all(vec![y("lt", 2020.0)])), ["a"]);
    assert!(l.run(all(vec![y("gt", 2020.0)])).is_empty());
    assert_eq!(
        l.run(all(vec![rule(json!({"field": "year", "op": "empty"}))])),
        ["b"]
    );
}

#[test]
fn date_added_rules() {
    let l = Lib::new();
    let old = l.song("old", "x", None, 100.0);
    let new = l.song("new", "x", None, 100.0);
    // NOW is 2027-01-15T08:00:00Z.
    l.sql(
        "UPDATE tracks SET added_at = '2026-06-01T10:00:00Z' WHERE id = ?1",
        [old],
    );
    l.sql(
        "UPDATE tracks SET added_at = '2027-01-10T10:00:00Z' WHERE id = ?1",
        [new],
    );
    let r = |op: &str, v: serde_json::Value| rule(json!({"field": "added", "op": op, "value": v}));
    assert_eq!(l.run(all(vec![r("in_last", json!(30))])), ["new"]);
    assert_eq!(l.run(all(vec![r("not_in_last", json!(30))])), ["old"]);
    assert_eq!(l.run(all(vec![r("before", json!("2026-12-31"))])), ["old"]);
    assert_eq!(l.run(all(vec![r("after", json!("2026-12-31"))])), ["new"]);
    assert_eq!(
        l.run(all(vec![r("before", json!("2026-06-01"))])),
        Vec::<String>::new()
    );
}

#[test]
fn source_and_stored() {
    let l = Lib::new();
    let a = l.song("a", "x", None, 100.0);
    let b = l.song("b", "x", None, 100.0);
    l.sql("UPDATE tracks SET source = 'soundcloud' WHERE id = ?1", [b]);
    // Any file that exists will do as "downloaded".
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    l.sql(
        "UPDATE tracks SET file_path = ?2 WHERE id = ?1",
        rusqlite::params![a, file],
    );
    assert_eq!(l.run(all(vec![text("source", "is", "SoundCloud")])), ["b"]);
    assert_eq!(
        l.run(all(vec![text("source", "is_not", "soundcloud")])),
        ["a"]
    );
    assert_eq!(l.run(all(vec![text("stored", "is", "downloaded")])), ["a"]);
    assert_eq!(l.run(all(vec![text("stored", "is", "streaming")])), ["b"]);
    // A file that's gone counts as streaming.
    l.sql(
        "UPDATE tracks SET file_path = '/no/such/file.mp3' WHERE id = ?1",
        [a],
    );
    assert_eq!(
        l.run(all(vec![text("stored", "is", "streaming")])),
        ["a", "b"]
    );
}

#[test]
fn playlist_counts_find_loose_songs_and_copies_in_a_folder() {
    let l = Lib::new();
    let loose = l.song("loose", "x", None, 100.0);
    let once = l.song("once", "x", None, 100.0);
    let twice = l.song("twice", "x", None, 100.0);
    let outside = l.song("outside", "x", None, 100.0);
    let rap = l.folder("internet", None);
    let sub = l.folder("sub", Some(rap));
    let other = l.folder("other", None);
    l.playlist("a", Some(rap), &[once, twice]);
    l.playlist("b", Some(sub), &[twice]); // in a subfolder of the folder
    l.playlist("c", Some(other), &[outside, twice]);
    let _ = loose;
    let n = |op: &str, v: i64, scope: serde_json::Value| {
        rule(json!({"field": "playlists", "op": op, "value": v, "scope": scope}))
    };
    let any = json!({"kind": "any"});
    assert_eq!(l.run(all(vec![n("is", 0, any.clone())])), ["loose"]);
    assert_eq!(l.run(all(vec![n("ge", 2, any.clone())])), ["twice"]);
    // Within the folder (subfolders included): twice is in a and b.
    let f = json!({"kind": "folder", "id": rap});
    assert_eq!(l.run(all(vec![n("ge", 2, f.clone())])), ["twice"]);
    assert_eq!(l.run(all(vec![n("is", 0, f)])), ["loose", "outside"]);
    // Only the subfolder, only one playlist.
    assert_eq!(
        l.run(all(vec![n("ge", 1, json!({"kind": "folder", "id": sub}))])),
        ["twice"]
    );
    let pl =
        l.db.conn()
            .query_row("SELECT id FROM playlists WHERE name = 'c'", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap();
    assert_eq!(
        l.run(all(vec![n("ge", 1, json!({"kind": "playlist", "id": pl}))])),
        ["outside", "twice"]
    );
    // A rule with no scope counts every playlist.
    let r = rule(json!({"field": "playlists", "op": "is", "value": 0}));
    assert_eq!(l.run(all(vec![r])), ["loose"]);
}

#[test]
fn sort_puts_unknowns_last_both_ways_and_limit_cuts() {
    let l = Lib::new();
    let a = l.song("a", "x", None, 100.0);
    let b = l.song("b", "x", None, 100.0);
    let _c = l.song("c", "x", None, 100.0);
    l.sql(
        "INSERT INTO ratings (track_id, rating) VALUES (?1, 30)",
        [a],
    );
    l.sql(
        "INSERT INTO ratings (track_id, rating) VALUES (?1, 90)",
        [b],
    );
    let mut s = all(vec![text("artist", "is", "x")]);
    s.sort = SortKey::Rating;
    assert_eq!(l.run(s.clone()), ["a", "b", "c"]);
    s.descending = true;
    assert_eq!(l.run(s.clone()), ["b", "a", "c"]);
    s.limit = Some(1);
    assert_eq!(l.run(s), ["b"]);
}

#[test]
fn rules_that_make_no_sense_are_refused() {
    let bad = |v: serde_json::Value| check(&all(vec![rule(v)])).unwrap_err();
    assert!(matches!(
        bad(json!({"field": "title", "op": "gt", "value": "x"})),
        Error::Invalid(_)
    ));
    assert!(matches!(
        bad(json!({"field": "title", "op": "contains"})),
        Error::Invalid(_)
    ));
    assert!(matches!(
        bad(json!({"field": "title", "op": "contains", "value": "!!!"})),
        Error::Invalid(_)
    ));
    assert!(matches!(
        bad(json!({"field": "rating", "op": "is", "value": 11})),
        Error::Invalid(_)
    ));
    assert!(matches!(
        bad(json!({"field": "rating", "op": "between", "value": 1})),
        Error::Invalid(_)
    ));
    assert!(matches!(
        bad(json!({"field": "plays", "op": "empty"})),
        Error::Invalid(_)
    ));
    assert!(matches!(
        bad(json!({"field": "added", "op": "before", "value": "yesterday"})),
        Error::Invalid(_)
    ));
    assert!(matches!(
        bad(json!({"field": "stored", "op": "is", "value": "maybe"})),
        Error::Invalid(_)
    ));
    assert!(matches!(
        bad(json!({"field": "playlists", "op": "is", "value": 1.5})),
        Error::Invalid(_)
    ));
    let mut s = all(vec![]);
    s.limit = Some(0);
    assert!(check(&s).is_err());
    s.limit = Some(MAX_LIMIT + 1);
    assert!(check(&s).is_err());
    assert!(serde_json::from_value::<Rule>(json!({"field": "nope", "op": "is"})).is_err());
}

#[test]
fn a_rule_about_a_module_that_is_off_is_unavailable() {
    let db = Database::open_in_memory().unwrap();
    let s = all(vec![rule(
        json!({"field": "rating", "op": "ge", "value": 5}),
    )]);
    assert!(matches!(
        evaluate(&db.conn(), &s, NOW),
        Err(Error::Unavailable(_))
    ));
    let s = all(vec![rule(
        json!({"field": "plays", "op": "ge", "value": 5}),
    )]);
    assert!(matches!(
        evaluate(&db.conn(), &s, NOW),
        Err(Error::Unavailable(_))
    ));
    let s = all(vec![rule(
        json!({"field": "playlists", "op": "is", "value": 0}),
    )]);
    assert!(matches!(
        evaluate(&db.conn(), &s, NOW),
        Err(Error::Unavailable(_))
    ));
    // Rules that need nothing else still work.
    assert!(evaluate(&db.conn(), &all(vec![text("title", "contains", "x")]), NOW).is_ok());
}

#[test]
fn sorting_by_artist_keeps_an_album_together_in_track_order() {
    let l = Lib::new();
    let two = l.song("two", "A, Guest", Some("tides"), 100.0);
    let one = l.song("one", "A", Some("tides"), 100.0);
    let other = l.song("other", "A", Some("zoo"), 100.0);
    let b = l.song("b", "B", None, 100.0);
    let order = ArtistOrderSlot::default();
    order.provide(move |_| {
        let at = |artist: &str, album: &str, at| Place {
            artist: artist.into(),
            album: album.into(),
            group: 0,
            at,
        };
        Ok(HashMap::from([
            (one, at("A", "tides", 0)),
            (two, at("A", "tides", 1)),
            (other, at("A", "zoo", 0)),
            (b, at("B", "b", 0)),
        ]))
    });
    let mut spec = all(vec![]);
    spec.sort = SortKey::Artist;
    spec.limit = Some(10);
    let run = |spec: &Spec| -> Vec<String> {
        let found = evaluate_in(&l.db.conn(), spec, NOW, &order).unwrap();
        found.into_iter().map(|t| t.title).collect()
    };
    assert_eq!(run(&spec), ["one", "two", "other", "b"]);
    // The artists turn round; each album still reads in order.
    spec.descending = true;
    assert_eq!(run(&spec), ["b", "one", "two", "other"]);
}

#[test]
fn producers_match_one_by_one() {
    let lib = Lib::new();
    let two = lib.song("two", "a", None, 100.0);
    let one = lib.song("one", "a", None, 100.0);
    lib.song("nobody", "a", None, 100.0);
    let is = |v: serde_json::Value| all(vec![rule(v)]);
    let spec = is(json!({"field": "producer", "op": "is", "value": "M8I"}));
    // Without the credits module there's nothing to go by.
    assert!(matches!(
        evaluate(&lib.db.conn(), &spec, NOW),
        Err(Error::Unavailable(_))
    ));
    lib.db
        .migrate("song_credits", murmur_song_credits::store::MIGRATIONS)
        .unwrap();
    for (id, name) in [(two, "m8i"), (two, "Jáne Doe"), (one, "m8i beats")] {
        lib.sql(
            "INSERT INTO song_producers (track_id, key, name) VALUES (?1, ?2, ?2)",
            rusqlite::params![id, name],
        );
    }
    assert_eq!(lib.run(spec), ["two"]);
    let run =
        |op: &str, value: &str| lib.run(is(json!({"field": "producer", "op": op, "value": value})));
    assert_eq!(run("contains", "m8i"), ["one", "two"]);
    assert_eq!(run("is", "jane doe"), ["two"]);
    assert_eq!(run("is_not", "m8i"), ["nobody", "one"]);
    assert_eq!(run("not_contains", "jane"), ["nobody", "one"]);
    assert_eq!(run("empty", ""), ["nobody"]);
    assert_eq!(run("not_empty", ""), ["one", "two"]);
}
