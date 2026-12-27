//! The Discord module against a stand-in for the Discord app: a socket in a
//! temp folder that answers the handshake and records every status it's sent.
#![cfg(unix)]

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use murmur_core::listens::{ListenBus, ListenEvent, ListenSong};
use murmur_core::{settings, Database};
use murmur_discord::{Discord, Pace};
use serde_json::{json, Value};

type Seen = Arc<Mutex<Vec<Value>>>;

fn frame(op: u32, v: &Value) -> Vec<u8> {
    let b = v.to_string().into_bytes();
    let mut out = op.to_le_bytes().to_vec();
    out.extend((b.len() as u32).to_le_bytes());
    out.extend(b);
    out
}

/// Answers like Discord: READY to the handshake, then an OK to each frame.
fn fake_discord(dir: &std::path::Path, client: &'static str) -> Seen {
    let seen: Seen = Default::default();
    let listener = UnixListener::bind(dir.join("discord-ipc-0")).unwrap();
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { return };
            let log = log.clone();
            std::thread::spawn(move || loop {
                let mut head = [0u8; 8];
                if s.read_exact(&mut head).is_err() {
                    return;
                }
                let op = u32::from_le_bytes(head[0..4].try_into().unwrap());
                let len = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
                let mut body = vec![0u8; len];
                if s.read_exact(&mut body).is_err() {
                    return;
                }
                let v: Value = serde_json::from_slice(&body).unwrap();
                let reply = if op == 0 {
                    assert_eq!(v["client_id"], client);
                    json!({ "cmd": "DISPATCH", "evt": "READY" })
                } else {
                    log.lock().unwrap().push(v["args"]["activity"].clone());
                    json!({ "cmd": "SET_ACTIVITY", "evt": null })
                };
                if s.write_all(&frame(1, &reply)).is_err() {
                    return;
                }
            });
        }
    });
    seen
}

fn song(title: &str, started: i64) -> ListenSong {
    ListenSong {
        track_id: None,
        source: "youtube".into(),
        title: Some(title.into()),
        artist: Some("Otuka".into()),
        album: Some("Lights".into()),
        duration: Some(200.0),
        started,
        ..Default::default()
    }
}

/// Short waits, with room for `burst` statuses at a time.
fn quick(burst: usize) -> Pace {
    Pace {
        settle: Duration::from_millis(30),
        burst,
        window: Duration::from_millis(600),
        refresh: Duration::from_secs(60),
        retry: Duration::from_millis(100),
    }
}

async fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test]
async fn shows_the_playing_song_and_clears_it_on_pause() {
    let dir = tempfile::tempdir().unwrap();
    let seen = fake_discord(dir.path(), "123456789012345678");
    let db = Arc::new(Database::open_in_memory().unwrap());
    let bus = ListenBus::default();
    let d = Discord::start_paced(
        db.clone(),
        bus.clone(),
        Some(dir.path().to_path_buf()),
        quick(100),
    )
    .unwrap();

    // Off by default: nothing is connected or shown.
    bus.publish(ListenEvent::NowPlaying(song("Ignored", 1000)));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(seen.lock().unwrap().is_empty());
    assert!(!d.status().connected);

    {
        let c = db.conn();
        settings::set(&c, "discord.client_id", &"123456789012345678").unwrap();
        settings::set(&c, "discord.on", &true).unwrap();
    }
    bus.publish(ListenEvent::NowPlaying(song("Shoegaze", 1000)));
    wait_for("the status", || !seen.lock().unwrap().is_empty()).await;
    let a = seen.lock().unwrap().last().cloned().unwrap();
    assert_eq!(a["details"], "Shoegaze");
    assert_eq!(a["state"], "Otuka");
    assert_eq!(a["type"], 2);
    assert_eq!(a["timestamps"]["start"], 1000);
    assert_eq!(a["timestamps"]["end"], 1200);
    // No link, so nothing to click.
    assert!(a.get("details_url").is_none());
    wait_for("connected", || {
        d.status().showing.as_deref() == Some("Shoegaze")
    })
    .await;

    // Paused: the status goes. Resumed: it comes back at the right place.
    bus.publish(ListenEvent::Paused);
    wait_for("a clear", || {
        seen.lock().unwrap().last() == Some(&Value::Null)
    })
    .await;
    bus.publish(ListenEvent::Resumed { position: 30.0 });
    wait_for("the status again", || {
        seen.lock().unwrap().last().is_some_and(|v| !v.is_null())
    })
    .await;
    let a = seen.lock().unwrap().last().cloned().unwrap();
    assert_eq!(a["details"], "Shoegaze");
    assert_eq!(
        a["timestamps"]["end"].as_i64().unwrap() - a["timestamps"]["start"].as_i64().unwrap(),
        200
    );

    // A song with a link can be clicked through to.
    let link = "https://soundcloud.com/otuka/lights";
    bus.publish(ListenEvent::NowPlaying(ListenSong {
        url: Some(link.into()),
        cover_url: Some("https://i1.sndcdn.com/a.jpg".into()),
        ..song("Linked", 1500)
    }));
    wait_for("the link and picture", || {
        seen.lock()
            .unwrap()
            .last()
            .is_some_and(|v| v["assets"]["large_url"] == link)
    })
    .await;
    let a = seen.lock().unwrap().last().cloned().unwrap();
    assert_eq!(a["details_url"], link);
    assert!(a.get("buttons").is_none());

    // A stopped player leaves nothing; turning it off disconnects.
    bus.publish(ListenEvent::Stopped);
    wait_for("a clear", || {
        seen.lock().unwrap().last() == Some(&Value::Null)
    })
    .await;
    settings::set(&db.conn(), "discord.on", &false).unwrap();
    bus.publish(ListenEvent::NowPlaying(song("Quiet", 2000)));
    wait_for("disconnect", || !d.status().connected).await;
}

#[tokio::test]
async fn with_no_id_typed_in_the_built_in_one_is_used_and_discord_missing_is_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let bus = ListenBus::default();
    let d = Discord::start_with(db.clone(), bus.clone(), Some(dir.path().to_path_buf())).unwrap();
    settings::set(&db.conn(), "discord.on", &true).unwrap();
    bus.publish(ListenEvent::Stopped);
    wait_for("a message", || {
        d.status()
            .error
            .is_some_and(|e| e.contains("Discord isn't running"))
    })
    .await;
}

#[tokio::test]
async fn quick_skips_stay_under_discords_limit_and_end_on_the_last_song() {
    let dir = tempfile::tempdir().unwrap();
    let seen = fake_discord(dir.path(), "123456789012345678");
    let db = Arc::new(Database::open_in_memory().unwrap());
    settings::set(&db.conn(), "discord.client_id", &"123456789012345678").unwrap();
    settings::set(&db.conn(), "discord.on", &true).unwrap();
    let bus = ListenBus::default();
    let d =
        Discord::start_paced(db, bus.clone(), Some(dir.path().to_path_buf()), quick(2)).unwrap();

    let began = Instant::now();
    for n in 0..10 {
        bus.publish(ListenEvent::Stopped);
        bus.publish(ListenEvent::NowPlaying(song(&format!("Song {n}"), 1000)));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    wait_for("the last song", || {
        d.status().showing.as_deref() == Some("Song 9")
    })
    .await;
    let sent = seen.lock().unwrap().len();
    let windows = (began.elapsed().as_millis() / 600) as usize + 1;
    assert!(sent <= 2 * windows, "{sent} statuses in {windows} windows");
    assert_eq!(seen.lock().unwrap().last().unwrap()["details"], "Song 9");
}

#[tokio::test]
async fn the_status_is_sent_again_in_case_it_was_lost() {
    let dir = tempfile::tempdir().unwrap();
    let seen = fake_discord(dir.path(), "123456789012345678");
    let db = Arc::new(Database::open_in_memory().unwrap());
    settings::set(&db.conn(), "discord.client_id", &"123456789012345678").unwrap();
    settings::set(&db.conn(), "discord.on", &true).unwrap();
    let bus = ListenBus::default();
    let pace = Pace {
        refresh: Duration::from_millis(100),
        ..quick(100)
    };
    let _d = Discord::start_paced(db, bus.clone(), Some(dir.path().to_path_buf()), pace).unwrap();
    bus.publish(ListenEvent::NowPlaying(song("Again", 1000)));
    wait_for("three of the same", || {
        let seen = seen.lock().unwrap();
        seen.iter().filter(|a| a["details"] == "Again").count() >= 3
    })
    .await;
}
