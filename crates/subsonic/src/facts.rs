//! Reading what apps ask about a file: its genre, track number, bitrate and
//! loudness. Files are opened read-only, in the background, once each.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::UNIX_EPOCH;

use lofty::prelude::*;
use lofty::tag::{ItemKey, Tag};
use murmur_core::names;
use murmur_core::tracks::Track;

use crate::store::{self, Fact};
use crate::Subsonic;

/// Files read between saves.
const BATCH: usize = 50;

fn stamp(path: &str) -> Option<(i64, i64)> {
    let m = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let modified = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((
        i64::try_from(m.len()).ok()?,
        i64::try_from(modified.as_nanos()).ok()?,
    ))
}

/// Songs whose file hasn't been read, or changed since: `(id, path)`.
pub fn unread(tracks: &[Track], facts: &HashMap<i64, Fact>) -> Vec<(i64, String)> {
    tracks
        .iter()
        .filter(|t| !t.file_missing)
        .filter_map(|t| {
            let path = t.file_path.as_deref()?;
            let (size, modified_ns) = stamp(path)?;
            let known = facts
                .get(&t.id)
                .is_some_and(|f| f.path == path && f.size == size && f.modified_ns == modified_ns);
            (!known).then(|| (t.id, path.to_string()))
        })
        .collect()
}

/// Reads those files and builds the catalog again when done.
pub fn read_in_background(s: Subsonic, files: Vec<(i64, String)>) {
    s.inner.unread.store(files.len(), Ordering::SeqCst);
    tokio::spawn(async move {
        let me = s.clone();
        let done = tokio::task::spawn_blocking(move || {
            for batch in files.chunks(BATCH) {
                let read: Vec<(i64, Fact)> = batch
                    .iter()
                    .filter_map(|(id, path)| Some((*id, read(path)?)))
                    .collect();
                store::save_facts(&mut me.inner.ctx.db.conn(), &read)?;
                me.inner.unread.fetch_sub(batch.len(), Ordering::SeqCst);
            }
            Ok::<_, rusqlite::Error>(files.len())
        })
        .await;
        match done {
            Ok(Ok(n)) => tracing::info!("phone apps: read details of {n} files"),
            Ok(Err(e)) => tracing::warn!("phone apps: couldn't keep file details: {e}"),
            Err(e) => tracing::warn!("phone apps: reading files stopped: {e}"),
        }
        s.inner.unread.store(0, Ordering::SeqCst);
        s.forget_catalog().await;
        s.inner.reading.store(false, Ordering::SeqCst);
    });
}

/// A file with nothing readable in it still counts as read, by its size and
/// time, so it isn't tried again until it changes.
fn read(path: &str) -> Option<Fact> {
    let (size, modified_ns) = stamp(path)?;
    let mut f = Fact {
        path: path.to_string(),
        size,
        modified_ns,
        ..Default::default()
    };
    match open(Path::new(path)) {
        Ok(file) => fill(&mut f, &file),
        Err(e) => tracing::debug!("phone apps: no details in {path}: {e}"),
    }
    Some(f)
}

fn open(path: &Path) -> Result<lofty::file::TaggedFile, Box<dyn std::error::Error>> {
    // By its content, not its extension. Pictures are read when asked for.
    let opts = lofty::config::ParseOptions::new().read_cover_art(false);
    Ok(lofty::probe::Probe::open(path)?
        .options(opts)
        .guess_file_type()?
        .read()?)
}

fn fill(f: &mut Fact, file: &lofty::file::TaggedFile) {
    let p = file.properties();
    f.bitrate = p.audio_bitrate().or(p.overall_bitrate()).filter(|b| *b > 0);
    f.sample_rate = p.sample_rate();
    f.channels = p.channels();
    f.bit_depth = p.bit_depth();
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else {
        return;
    };
    f.album_artist = tag
        .get_string(ItemKey::AlbumArtist)
        .map(names::tidy)
        .filter(|s| !s.is_empty());
    f.track = tag.track().filter(|n| *n > 0);
    f.disc = tag.disk().filter(|n| *n > 0);
    for g in tag.get_strings(ItemKey::Genre).flat_map(|g| g.split(';')) {
        let g = names::tidy(g);
        if !g.is_empty() && !f.genres.iter().any(|x| x.eq_ignore_ascii_case(&g)) {
            f.genres.push(g);
        }
    }
    // The core's date, from the song's own page, wins over this one.
    f.released = [ItemKey::ReleaseDate, ItemKey::RecordingDate, ItemKey::Year]
        .into_iter()
        .find_map(|k| date(tag.get_string(k)?));
    f.track_gain = number(tag, ItemKey::ReplayGainTrackGain);
    f.track_peak = number(tag, ItemKey::ReplayGainTrackPeak);
    f.album_gain = number(tag, ItemKey::ReplayGainAlbumGain);
    f.album_peak = number(tag, ItemKey::ReplayGainAlbumPeak);
}

/// The part of a date tag that is one: `2021`, `2021-03` or `2021-03-09`.
fn date(s: &str) -> Option<String> {
    let s = s.trim();
    let year: i32 = s.get(..4)?.parse().ok().filter(|y| *y >= 1000)?;
    let mut out = year.to_string();
    for (at, most) in [(4, 12), (7, 31)] {
        let part = s.get(at..at + 3).and_then(|p| p.strip_prefix('-'));
        match part.and_then(|p| p.parse::<u8>().ok()) {
            Some(n) if (1..=most).contains(&n) => out.push_str(&format!("-{n:02}")),
            _ => break,
        }
    }
    Some(out)
}

/// "-7.03 dB" or "0.98".
fn number(tag: &Tag, key: ItemKey) -> Option<f64> {
    let n: f64 = tag
        .get_string(key)?
        .trim()
        .trim_end_matches(|c: char| c.is_ascii_alphabetic())
        .trim()
        .parse()
        .ok()?;
    n.is_finite().then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_from_tags() {
        assert_eq!(date("2021").as_deref(), Some("2021"));
        assert_eq!(date("2021-03-09T00:00:00Z").as_deref(), Some("2021-03-09"));
        assert_eq!(date("2021-13").as_deref(), Some("2021"));
        assert_eq!(date("20210309").as_deref(), Some("2021"));
        assert_eq!(date("0000"), None);
        assert_eq!(date("späť"), None);
    }
}
