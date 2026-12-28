//! Highlights, played through mpv with a silent audio output (skipped
//! where mpv isn't installed). The marks come from a stand-in here: playback
//! doesn't know the module that keeps them.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use murmur_core::parts::{Highlights, PartsSlot, Plan};
use murmur_core::sound::Sound;
use murmur_core::tracks::{self, NewTrack};
use murmur_core::Database;
use murmur_playback::engine::ItemSpec;
use murmur_playback::queue::Repeat;
use murmur_playback::{Playback, PlaybackConfig};

#[derive(Default)]
struct Marks(Mutex<HashMap<i64, Plan>>);

impl Highlights for Marks {
    fn plan(&self, track_id: Option<i64>, _url: Option<&str>, only: bool) -> Option<Plan> {
        let mut plan = self.0.lock().unwrap().get(&track_id?).cloned()?;
        plan.keep_playing &= !only;
        Some(plan)
    }
}

struct Rig {
    p: Playback,
    marks: Arc<Marks>,
    slot: PartsSlot,
    ids: Vec<i64>,
    _dir: tempfile::TempDir,
}

fn with_mpv() -> Option<PlaybackConfig> {
    murmur_core::process::find_program("mpv")?;
    Some(PlaybackConfig {
        audio_output: Some("null".into()),
        ..Default::default()
    })
}

/// Songs of `secs` seconds each, and a player that asks `Marks`.
async fn rig(secs: &[f64]) -> Option<Rig> {
    let Some(cfg) = with_mpv() else {
        eprintln!("mpv not installed; skipping");
        return None;
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let ids = secs
        .iter()
        .enumerate()
        .map(|(n, s)| add_track(&db, dir.path(), n, *s))
        .collect();
    let p = Playback::start_with(db, cfg).await.unwrap();
    let marks = Arc::new(Marks::default());
    let slot = PartsSlot::default();
    slot.provide(marks.clone());
    p.engine().follow_parts(&slot).await;
    Some(Rig {
        p,
        marks,
        slot,
        ids,
        _dir: dir,
    })
}

fn add_track(db: &Database, dir: &Path, n: usize, secs: f64) -> i64 {
    let path = dir.join(format!("{n}.wav"));
    murmur_playback::testing::write_wav(&path, secs, 0.1);
    let (t, _) = tracks::insert_or_get(
        &db.conn(),
        &NewTrack {
            source: "local".into(),
            title: format!("song {n}"),
            file_path: Some(path.display().to_string()),
            format: Some("wav".into()),
            ..Default::default()
        },
    )
    .unwrap();
    t.id
}

impl Rig {
    fn mark(&self, song: usize, parts: &[(f64, f64)], keep_playing: bool) {
        self.marks.0.lock().unwrap().insert(
            self.ids[song],
            Plan {
                parts: parts.to_vec(),
                keep_playing,
            },
        );
    }

    async fn play(&self, songs: &[usize]) {
        let items = songs
            .iter()
            .map(|&n| ItemSpec {
                track_id: Some(self.ids[n]),
                url: None,
                title: None,
                artist: None,
                duration: None,
                cover_url: None,
                pages: None,
                autoplay: false,
                suggested: false,
            })
            .collect();
        self.p.engine().play_items(items, 0).await.unwrap();
    }

    /// Waits until song `n` is at `from` or later, and says where it was.
    async fn reaches(&self, n: usize, from: f64) -> f64 {
        let title = format!("song {n}");
        let started = Instant::now();
        loop {
            let s = self.p.engine().state().await.player;
            let at = s.current.as_ref().and_then(|i| i.title.clone());
            if at.as_deref() == Some(title.as_str()) && !s.starting && s.position >= from {
                return s.position;
            }
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "waiting for {title} at {from}: {at:?} {}",
                s.position
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn position(&self) -> f64 {
        self.p.engine().state().await.player.position
    }
}

#[tokio::test]
async fn a_song_starts_at_its_part_and_the_next_comes_after_it() {
    let Some(r) = rig(&[30.0, 30.0, 30.0]).await else {
        return;
    };
    r.mark(0, &[(10.0, 13.0)], false);
    r.mark(1, &[(20.0, 23.0)], false);
    r.play(&[0, 1, 2]).await;
    let at = r.reaches(0, 9.9).await;
    assert!(at < 11.5, "started at {at}");
    // The next one comes in at its own part, then an unmarked one from 0.
    let at = r.reaches(1, 19.9).await;
    assert!(at < 21.5, "started at {at}");
    let at = r.reaches(2, 0.0).await;
    assert!(at < 2.0, "started at {at}");
    r.p.engine().shutdown().await;
}

#[tokio::test]
async fn what_lies_between_two_parts_is_skipped_and_the_song_can_play_on() {
    let Some(r) = rig(&[40.0]).await else { return };
    r.mark(0, &[(5.0, 7.0), (25.0, 27.0)], true);
    r.play(&[0]).await;
    r.reaches(0, 4.9).await;
    let at = r.reaches(0, 24.9).await;
    assert!(at < 26.5, "landed at {at}");
    // "Keep playing": past the last part it just carries on.
    let at = r.reaches(0, 28.0).await;
    assert!(at < 30.0, "{at}");
    r.p.engine().shutdown().await;
}

#[tokio::test]
async fn the_last_song_stops_after_its_part() {
    let Some(r) = rig(&[30.0]).await else { return };
    r.mark(0, &[(5.0, 7.5)], false);
    r.play(&[0]).await;
    r.reaches(0, 4.9).await;
    let started = Instant::now();
    while r.p.engine().state().await.player.playing {
        assert!(started.elapsed() < Duration::from_secs(10));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // Play again: from the part again, not from 0.
    r.p.engine().play().await.unwrap();
    let at = r.reaches(0, 4.9).await;
    assert!(at < 6.5, "started at {at}");
    r.p.engine().shutdown().await;
}

#[tokio::test]
async fn seeking_outside_the_parts_plays_the_whole_song() {
    let Some(r) = rig(&[30.0, 30.0]).await else {
        return;
    };
    r.mark(0, &[(10.0, 13.0)], false);
    r.play(&[0, 1]).await;
    r.reaches(0, 10.0).await;
    r.p.engine().seek(2.0).await.unwrap();
    // Straight through where the part ends.
    let at = r.reaches(0, 14.5).await;
    assert!(at < 16.0, "{at}");
    // Back into the part, and they're followed again.
    r.p.engine().seek(11.0).await.unwrap();
    r.reaches(1, 0.0).await;
    r.p.engine().shutdown().await;
}

#[tokio::test]
async fn previous_restarts_at_the_part_and_repeat_one_loops_it() {
    let Some(r) = rig(&[30.0]).await else { return };
    r.mark(0, &[(10.0, 15.0)], false);
    r.play(&[0]).await;
    r.p.engine().set_repeat(Repeat::One).await.unwrap();
    r.reaches(0, 13.5).await;
    r.p.engine().previous().await.unwrap();
    let at = r.position().await;
    assert!((10.0..11.0).contains(&at), "restarted at {at}");
    // Round again: the end of the part, then its start.
    r.reaches(0, 14.0).await;
    let started = Instant::now();
    while r.position().await > 12.0 {
        assert!(started.elapsed() < Duration::from_secs(10));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let at = r.reaches(0, 9.9).await;
    assert!(at < 12.0, "{at}");
    r.p.engine().shutdown().await;
}

#[tokio::test]
async fn marking_the_song_thats_playing_waits_for_next_time() {
    let Some(r) = rig(&[30.0, 30.0]).await else {
        return;
    };
    r.play(&[0, 1]).await;
    r.reaches(0, 1.0).await;
    // Marked while listening, ending just ahead; the next song too.
    r.mark(0, &[(0.0, 2.0)], false);
    r.mark(1, &[(20.0, 23.0)], false);
    r.slot.changed();
    r.reaches(0, 3.5).await;
    // The song waiting behind it was opened again at its new part.
    r.p.engine().next().await.unwrap();
    let at = r.reaches(1, 19.9).await;
    assert!(at < 21.5, "started at {at}");
    r.p.engine().shutdown().await;
}

#[tokio::test]
async fn a_part_fades_into_the_next_songs_part() {
    let Some(r) = rig(&[30.0, 30.0]).await else {
        return;
    };
    r.p.engine()
        .set_sound(Sound {
            crossfade: 2.0,
            ..Default::default()
        })
        .await;
    r.mark(0, &[(5.0, 14.0)], false);
    r.mark(1, &[(18.0, 28.0)], false);
    r.play(&[0, 1]).await;
    r.reaches(0, 4.9).await;
    let started = Instant::now();
    while !r.p.engine().is_crossfading().await {
        assert!(started.elapsed() < Duration::from_secs(15), "no fade");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let at = r.reaches(1, 17.9).await;
    assert!(at < 19.5, "came in at {at}");
    r.p.engine().shutdown().await;
}

#[tokio::test]
async fn only_highlights_moves_to_the_part_ahead_and_fades_into_the_next() {
    let Some(r) = rig(&[30.0, 30.0, 30.0]).await else {
        return;
    };
    // "Keep playing" is set, which only-highlights overrules.
    r.mark(0, &[(10.0, 17.0)], true);
    r.mark(2, &[(20.0, 27.0)], false);
    r.play(&[0, 1, 2]).await;
    r.reaches(0, 9.9).await;
    r.p.engine().seek(2.0).await.unwrap();
    r.reaches(0, 2.0).await;
    r.p.engine().set_highlights_only(true).await.unwrap();
    assert!(r.p.engine().state().await.player.highlights_only);
    let at = r.reaches(0, 9.9).await;
    assert!(at < 11.5, "went to {at}");
    // Crossfade itself is off: highlights still fade into the next song.
    let started = Instant::now();
    while !r.p.engine().is_crossfading().await {
        assert!(started.elapsed() < Duration::from_secs(15), "no fade");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // A song with none plays in full, from the top.
    let at = r.reaches(1, 0.0).await;
    assert!(at < 2.0, "came in at {at}");
    r.p.engine().next().await.unwrap();
    let at = r.reaches(2, 19.9).await;
    assert!(at < 21.5, "came in at {at}");
    // A new list starts with the switch off again.
    r.play(&[1]).await;
    assert!(!r.p.engine().state().await.player.highlights_only);
    r.p.engine().shutdown().await;
}
