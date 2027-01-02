//! Several copies of a playlist kept the same, without a network.

mod common;

use common::*;
use murmur_core::tracks;
use murmur_playlists::store as playlists;
use murmur_shared::lists::now;
use murmur_shared::ops::{self, Body, Role};
use murmur_shared::store::Status;

#[test]
fn a_friend_gets_the_playlist_and_both_can_change_it() {
    let (ana, ben) = (Pc::new("Ana"), Pc::new("Ben"));
    let p = ana.playlist("Road trip", &["a", "b", "c"]);
    let id = ana.lists.share(p).unwrap();
    join(&ana, &ana, &ben, &id, Role::Edit);
    let q = ben.copy(&id);
    assert_eq!(ben.titles(q), ["a", "b", "c"]);
    assert_eq!(
        playlists::summary(&ben.db.conn(), q).unwrap().name,
        "Road trip"
    );

    ben.add(q, "d");
    ben.move_song(q, 3, 0);
    ana.take_out(p, 1);
    swap(&ben, &ana, &id);
    assert_eq!(ana.titles(p), ["d", "a", "c"]);
    assert_eq!(ben.titles(q), ["d", "a", "c"]);

    // Nothing left to say.
    assert_eq!(ana.view(&id).state.root(), ben.view(&id).state.root());
    assert!(!ana.lists.catch_up().unwrap());
    assert!(!ben.lists.catch_up().unwrap());

    playlists::rename(&ana.db.conn(), p, "Coast").unwrap();
    send(&ana, &ben, &id);
    assert_eq!(playlists::summary(&ben.db.conn(), q).unwrap().name, "Coast");
    let names: Vec<String> = ben
        .view(&id)
        .state
        .members()
        .into_iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(names, ["Ana", "Ben"]);
}

/// Four people change it at random while offline and meet in random pairs.
#[test]
fn copies_end_up_equal_whatever_the_order() {
    for seed in 1..=25u64 {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut rnd = move |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n as u64) as usize
        };
        let pcs: Vec<Pc> = ["Ana", "Ben", "Cam", "Dee"].map(Pc::new).into();
        let p = pcs[0].playlist("Mix", &["1", "2", "3", "4", "5", "6"]);
        let id = pcs[0].lists.share(p).unwrap();
        for i in 1..4 {
            // The third and fourth come in through somebody else.
            join(&pcs[0], &pcs[i - 1], &pcs[i], &id, Role::Edit);
        }
        for _ in 0..60 {
            let pc = &pcs[rnd(4)];
            let q = pc.copy(&id);
            let n = pc.entries(q).len();
            match rnd(5) {
                0 | 1 => pc.add(q, &(10 + rnd(30)).to_string()),
                2 if n > 2 => pc.take_out(q, rnd(n)),
                3 if n > 2 => pc.move_song(q, rnd(n), rnd(n)),
                _ => {
                    let (a, b) = (rnd(4), rnd(4));
                    if a != b {
                        swap(&pcs[a], &pcs[b], &id);
                    }
                }
            }
        }
        for _ in 0..3 {
            for i in 0..4 {
                swap(&pcs[i], &pcs[(i + 1) % 4], &id);
            }
        }
        let want = pcs[0].titles(p);
        assert!(!want.is_empty());
        for pc in &pcs {
            assert_eq!(pc.titles(pc.copy(&id)), want, "seed {seed}");
            assert_eq!(pc.view(&id).state.root(), pcs[0].view(&id).state.root());
        }
    }
}

#[test]
fn somebody_who_only_listens_cant_change_it() {
    let (ana, ben) = (Pc::new("Ana"), Pc::new("Ben"));
    let p = ana.playlist("Mix", &["a", "b"]);
    let id = ana.lists.share(p).unwrap();
    join(&ana, &ana, &ben, &id, Role::Listen);
    let q = ben.copy(&id);
    assert!(ben.lists.slot().limits(q).songs.unwrap().contains("Ana"));
    assert!(ana.lists.slot().limits(p).songs.is_none());

    // Even around the app, his copy goes back and hers never moves.
    ben.take_out(q, 0);
    ben.add(q, "x");
    ben.lists.catch_up().unwrap();
    assert_eq!(ben.titles(q), ["a", "b"]);

    // A Murmur changed to sign one anyway is ignored.
    let key = ben.lists.me().unwrap().unwrap().0;
    let place = ana.view(&id).state.songs()[0].clone();
    let forged = [
        Body::Song {
            key: place.key.clone(),
            on: false,
            at: place.at.clone(),
            song: None,
            by: place.by,
        },
        Body::Title {
            name: "Mine now".into(),
            description: None,
        },
        Body::Member {
            who: ops::id_text(&ben.person()),
            role: Role::Edit,
        },
        Body::Closed,
    ];
    let forged = forged
        .map(|b| ops::make(&id, &key, now() + 1000, b).op)
        .to_vec();
    assert!(!ana.lists.receive(&id, forged).unwrap().changed);
    assert_eq!(ana.titles(p), ["a", "b"]);

    ana.lists.set_role(&id, &ben.person(), Role::Edit).unwrap();
    send(&ana, &ben, &id);
    assert!(ben.lists.slot().limits(q).songs.is_none());
    ben.add(q, "c");
    send(&ben, &ana, &id);
    assert_eq!(ana.titles(p), ["a", "b", "c"]);
}

#[test]
fn removing_somebody_keeps_their_songs_and_ends_their_say() {
    let (ana, ben, cam) = (Pc::new("Ana"), Pc::new("Ben"), Pc::new("Cam"));
    let p = ana.playlist("Mix", &["a"]);
    let id = ana.lists.share(p).unwrap();
    join(&ana, &ana, &ben, &id, Role::Edit);
    join(&ana, &ana, &cam, &id, Role::Edit);
    let code = ana.lists.invite(&id, Role::Edit).unwrap();
    let q = ben.copy(&id);
    ben.add(q, "b");
    swap(&ben, &ana, &id);
    // Cam has something of Ben's that Ana hasn't seen.
    ben.add(q, "late");
    swap(&ben, &cam, &id);
    assert_eq!(cam.titles(cam.copy(&id)), ["a", "b", "late"]);

    ana.lists
        .set_role(&id, &ben.person(), Role::Removed)
        .unwrap();
    swap(&ana, &cam, &id);
    swap(&cam, &ana, &id);
    assert_eq!(ana.titles(p), ["a", "b"]);
    assert_eq!(cam.titles(cam.copy(&id)), ["a", "b"]);

    // He is told with the owner's own word, and keeps an ordinary playlist.
    let word = cam.view(&id).state.proof(&ben.person()).unwrap();
    ben.lists.receive(&id, vec![word]).unwrap();
    assert_eq!(ben.status(&id), Status::Removed);
    assert_eq!(ben.titles(q).len(), 3);
    assert!(ben.lists.slot().limits(q).details.is_none());

    // Nothing he signs counts any more, not even dated before it happened.
    let key = ben.lists.me().unwrap().unwrap().0;
    let song = ana.view(&id).state.songs()[0].clone();
    for at in [1, now() - 60_000, now() + 60_000] {
        let b = Body::Song {
            key: song.key.clone(),
            on: false,
            at: song.at.clone(),
            song: None,
            by: song.by.clone(),
        };
        for pc in [&ana, &cam] {
            assert!(
                !pc.lists
                    .receive(&id, vec![ops::make(&id, &key, at, b.clone()).op])
                    .unwrap()
                    .changed
            );
        }
    }

    // The code he may still have is over; a new one brings him back.
    ben.lists.join(&code).unwrap();
    let ask = ben.view(&id).list.request.unwrap().ops;
    ana.lists.receive(&id, ask).unwrap();
    assert!(!ana.view(&id).state.is_in(&ben.person()));
    ben.lists.forget(&id).unwrap();
    join(&ana, &ana, &ben, &id, Role::Listen);
    assert_eq!(ben.titles(ben.copy(&id)), ["a", "b"]);
    assert_ne!(ben.copy(&id), q);
}

#[test]
fn leaving_and_stopping_keep_everybodys_copy() {
    let (ana, ben, cam) = (Pc::new("Ana"), Pc::new("Ben"), Pc::new("Cam"));
    let p = ana.playlist("Mix", &["a", "b"]);
    let id = ana.lists.share(p).unwrap();
    join(&ana, &ana, &ben, &id, Role::Edit);
    join(&ana, &ana, &cam, &id, Role::Edit);
    let q = ben.copy(&id);
    ben.lists.leave(&id).unwrap();
    assert_eq!(ben.status(&id), Status::Left);
    send(&ben, &ana, &id);
    assert!(ana
        .view(&id)
        .state
        .members()
        .iter()
        .any(|m| m.name == "Ben" && m.left));
    ana.add(p, "c");
    send(&ana, &ben, &id);
    assert_eq!(ben.titles(q), ["a", "b"]);

    // Deleting the playlist is leaving too; for the owner it's stopping.
    playlists::delete(&ana.db.conn(), p).unwrap();
    ana.lists.catch_up().unwrap();
    assert_eq!(ana.status(&id), Status::Closed);
    send(&ana, &cam, &id);
    assert_eq!(cam.status(&id), Status::Closed);
    assert_eq!(cam.titles(cam.copy(&id)), ["a", "b", "c"]);
    // An ended one can be shared again, as somebody's own.
    let again = cam.lists.share(cam.copy(&id)).unwrap();
    assert_ne!(again, id);
}

#[test]
fn taking_a_song_out_of_your_library_doesnt_take_it_from_your_friends() {
    let (ana, ben) = (Pc::new("Ana"), Pc::new("Ben"));
    let p = ana.playlist("Mix", &["a", "b", "c"]);
    let id = ana.lists.share(p).unwrap();
    join(&ana, &ana, &ben, &id, Role::Edit);
    let q = ben.copy(&id);
    let b = ben.song("b");
    let gone = tracks::remove(&ben.db.conn(), b, tracks::File::None, false).unwrap();
    swap(&ben, &ana, &id);
    assert_eq!(ana.titles(p), ["a", "b", "c"]);
    assert_eq!(ben.titles(q), ["a", "c"]);
    // Moving things around it doesn't lose it either.
    ben.move_song(q, 1, 0);
    swap(&ben, &ana, &id);
    assert_eq!(ana.titles(p).len(), 3);
    // Undo brings it back.
    murmur_core::trash::restore(&ben.db.conn(), gone.undo).unwrap();
    swap(&ben, &ana, &id);
    assert_eq!(ben.titles(q).len(), 3);
    assert_eq!(ana.titles(p).len(), 3);
}

#[test]
fn files_and_private_links_are_never_sent() {
    let (ana, ben) = (Pc::new("Ana"), Pc::new("Ben"));
    let p = ana.playlist("Mix", &["a"]);
    let f = ana.file("C:/Users/ana/Music/secret folder/demo.flac", "Demo");
    let own = {
        let c = ana.db.conn();
        tracks::insert_or_get(
            &c,
            &tracks::NewTrack {
                source: "soundcloud".into(),
                source_url: Some("https://soundcloud.com/ana/sketch/s-SECRET".into()),
                title: "Sketch".into(),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id
    };
    playlists::add(&mut ana.db.conn(), p, &[f, own]).unwrap();
    // Ben happens to have the same file under his own name.
    let his = ben.file("/home/ben/demo.mp3", "Demo");
    let id = ana.lists.share(p).unwrap();
    let sent: String = ana
        .view(&id)
        .state
        .ops()
        .map(|o| o.op.body.clone())
        .collect();
    for word in ["secret folder", "flac", "Users", "SECRET", "soundcloud"] {
        assert!(!sent.contains(word), "{word}");
    }
    join(&ana, &ana, &ben, &id, Role::Edit);
    let q = ben.copy(&id);
    let l = playlists::get(&ben.db.conn(), q).unwrap();
    assert_eq!(l.entries.len(), 3);
    assert_eq!(l.entries[1].track.id, his);
    assert_eq!(l.entries[2].track.source, tracks::UNAVAILABLE);
    // Seeing them again changes nothing.
    swap(&ben, &ana, &id);
    assert_eq!(ben.view(&id).state.root(), ana.view(&id).state.root());
    assert_eq!(ana.titles(p).len(), 3);
}

/// What a hostile Murmur could send. It has a valid place in the playlist,
/// so everything here is properly signed.
#[test]
fn bad_changes_from_a_member_touch_nothing_else() {
    let (ana, eve) = (Pc::new("Ana"), Pc::new("Eve"));
    let other = ana.playlist("Private", &["x", "y"]);
    let p = ana.playlist("Mix", &["a"]);
    let id = ana.lists.share(p).unwrap();
    join(&ana, &ana, &eve, &id, Role::Edit);
    let key = eve.lists.me().unwrap().unwrap().0;
    let who = ops::id_text(&eve.person());
    let before = ana.view(&id).state.root();
    let song = |k: &str, link: Option<&str>, at: &str, title: &str| {
        serde_json::json!({ "t": "song", "key": k, "on": true, "at": at, "by": who,
            "song": { "link": link, "title": title, "file_path": "C:/Windows/win.ini" } })
        .to_string()
    };
    let long = "x".repeat(501);
    let bodies = vec![
        song(
            "yt/00000000001",
            Some("file:///C:/Windows/win.ini"),
            "V1",
            "t",
        ),
        song(
            "yt/00000000001",
            Some("https://evil.example/watch?v=00000000001"),
            "V1",
            "t",
        ),
        song(
            "yt/00000000001",
            Some("https://www.youtube.com/watch?v=00000000002"),
            "V1",
            "t",
        ),
        song(
            "yt/00000000001",
            Some("https://www.youtube.com/watch?v=00000000001&x=--exec"),
            "V1",
            "t",
        ),
        song("yt/00000000001", None, "V1", "t"),
        song("own/../../x", None, "V1", "t"),
        song("own/00000000000000000000000000000001", None, "V0", "t"),
        song("own/00000000000000000000000000000001", None, "", "t"),
        song("own/00000000000000000000000000000001", None, "V1", &long),
        "{}".into(),
        "null".into(),
        "[".repeat(8000),
        r#"{"t":"run","cmd":"calc.exe"}"#.into(),
        r#"{"t":"closed"}"#.into(),
        r#"{"t":"title","name":"Hacked"}"#.into(),
        format!(r#"{{"t":"member","who":"{who}","role":"removed"}}"#),
        format!(
            r#"{{"t":"invite","id":"{who}","role":"edit","made":1,"until":99999999999999,"open":true}}"#
        ),
    ];
    for b in bodies {
        let op = ops::sign_text(&id, &key, now(), b.clone());
        let v = ana.lists.receive(&id, vec![op]).unwrap();
        assert_eq!(v.state.root(), before, "{b}");
    }
    // Someone else's name on it, or a changed body, fails the signature.
    let good = song("yt/00000000001", Some(&yt("1")), "V1", "Fine");
    let op = ops::sign_text(&id, &key, now(), good);
    let mut stolen = op.clone();
    stolen.by = ops::id_text(&ana.person());
    let mut edited = op.clone();
    edited.body = edited.body.replace("Fine", "Not!");
    let mut later = op.clone();
    later.at += 1;
    ana.lists.receive(&id, vec![stolen, edited, later]).unwrap();
    assert_eq!(ana.view(&id).state.root(), before);
    // One signed for another playlist doesn't count here.
    let q = eve.playlist("Hers", &["h"]);
    let hers = eve.lists.share(q).unwrap();
    let foreign = eve.view(&hers).state.missing_from(&Default::default());
    ana.lists.receive(&id, foreign).unwrap();
    assert_eq!(ana.view(&id).state.root(), before);
    // Dated far ahead to win for good: left out until then.
    let far = ops::sign_text(&id, &key, now() + 3 * 86_400_000, op.body.clone());
    let max = ops::sign_text(&id, &key, u64::MAX, op.body.clone());
    ana.lists.receive(&id, vec![far, max]).unwrap();
    assert_eq!(ana.view(&id).state.root(), before);

    // The one good change goes in, with nothing but its names and link.
    ana.lists.receive(&id, vec![op]).unwrap();
    assert!(ana.titles(p).contains(&"Fine".to_string()));
    let t = tracks::find_by_source_url(&ana.db.conn(), &yt("1"))
        .unwrap()
        .unwrap();
    assert_eq!((t.file_path, t.cover_url), (None, None));
    assert_eq!(ana.titles(other), ["x", "y"]);
}

#[test]
fn a_long_playlist_is_shared_whole_and_quickly() {
    let (ana, ben) = (Pc::new("Ana"), Pc::new("Ben"));
    let names: Vec<String> = (0..2000).map(|n| n.to_string()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let p = ana.playlist("Long", &names);
    let start = std::time::Instant::now();
    let id = ana.lists.share(p).unwrap();
    join(&ana, &ana, &ben, &id, Role::Edit);
    eprintln!("2000 songs shared and joined in {:?}", start.elapsed());
    assert_eq!(ben.titles(ben.copy(&id)), names);
    // One move is one change.
    let before = ben.view(&id).state.hashes();
    ben.move_song(ben.copy(&id), 1999, 0);
    ben.lists.catch_up().unwrap();
    let after = ben.view(&id).state.hashes();
    assert_eq!(after.iter().filter(|h| !before.contains(h)).count(), 1);
    // Reversing it all still works.
    let q = ben.copy(&id);
    let mut order = ben.entries(q);
    order.reverse();
    playlists::set_order(&mut ben.db.conn(), q, &order).unwrap();
    swap(&ben, &ana, &id);
    assert_eq!(ana.titles(p), ben.titles(ben.copy(&id)));
}
