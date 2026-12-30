//! Checking one song: read its credits, ask the sites, decide, and save.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use murmur_core::files::{self, Backup};
use murmur_core::names::{self, compact, SourceNames, ARTIST_JOIN, FILE_ARTIST_JOIN};
use murmur_core::{song_edits, tags, tracks, Database};
use serde_json::Value;

use crate::lookup::{self, Song};
use crate::parse::{self, Choice, SiteCredits};
use crate::store::{self, Check};

/// What a song's own site said about it.
struct Info {
    src: SourceNames,
    description: Option<String>,
}

fn info(track: &tracks::Track, raw: Option<&str>) -> Info {
    let raw: Option<Value> = raw.and_then(|r| serde_json::from_str(r).ok());
    let Some(v) = raw else {
        // A streaming entry: only what search gave it.
        return Info {
            src: SourceNames {
                title: track.title.clone(),
                track: None,
                artists: Vec::new(),
                uploader: track.artist.clone(),
            },
            description: None,
        };
    };
    let s = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|s| !s.trim().is_empty())
    };
    let mut artists: Vec<String> = v
        .get("artists")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if artists.is_empty() {
        artists.extend(s("artist").or_else(|| s("creator")));
    }
    Info {
        src: SourceNames {
            title: s("title").unwrap_or_else(|| track.title.clone()),
            track: s("track"),
            artists,
            uploader: s("uploader"),
        },
        description: s("description"),
    }
}

/// Letters and digits only, with "&" dropped: "A, B & C" and "A B C" agree.
fn loose(s: &str) -> String {
    compact(&s.replace('&', " "))
}

/// The song's artists as a list. The app keeps them as one line joined with
/// ", ", which can't be split safely ("Tyler, the Creator"), so the list is
/// recovered from the site's data when that gives the same line.
fn current_artists(track: &tracks::Track, info: &Info, sites: &[SiteCredits]) -> Vec<String> {
    let Some(line) = track.artist.clone().filter(|a| !a.trim().is_empty()) else {
        return Vec::new();
    };
    for s in sites {
        if loose(&line) == loose(&s.artists.join(" ")) {
            return s.artists.clone();
        }
    }
    let cleaned = names::clean(&info.src).names;
    if cleaned.artist().as_deref() == Some(line.as_str()) {
        return cleaned.artists;
    }
    vec![line]
}

/// Saves the artists in the app and, for Murmur's own downloads, in the file.
/// Returns the file's artist tag from before, when a file was changed.
pub fn set_artists(
    db: &Database,
    track_id: i64,
    artists: &[String],
) -> anyhow::Result<Option<String>> {
    let conn = db.conn();
    let Some(t) = tracks::get(&conn, track_id)? else {
        anyhow::bail!("song {track_id} isn't in the library");
    };
    let line = (!artists.is_empty()).then(|| artists.join(ARTIST_JOIN));
    tracks::rename(&conn, track_id, &t.title, line.as_deref())?;
    let downloaded: bool = conn.query_row(
        "SELECT raw_metadata IS NOT NULL FROM tracks WHERE id = ?1",
        [track_id],
        |r| r.get(0),
    )?;
    drop(conn);
    if let (Some(file), true) = (t.file_path.as_deref(), downloaded) {
        return Ok(write_file_artists(db, Path::new(file), &t.title, artists));
    }
    Ok(None)
}

/// Notes artists the user picked, for auto-organize. `before` is the line
/// from before the pick.
pub fn note_pick(
    db: &Database,
    track_id: i64,
    before: Option<&str>,
    artists: &[String],
) -> anyhow::Result<()> {
    let line = artists.join(ARTIST_JOIN);
    let Some(first) = artists.first().filter(|_| before != Some(line.as_str())) else {
        return Ok(());
    };
    let conn = db.conn();
    let over = tracks::get(&conn, track_id)?
        .and_then(|t| t.file_path)
        .and_then(|p| tags::read(Path::new(&p)).ok())
        .and_then(|i| i.album_artist);
    song_edits::edited(&conn, track_id)?;
    song_edits::pick_artists(&conn, track_id, &line, first, over.as_deref())?;
    Ok(())
}

/// Puts back the artists saved before Murmur changed them: the app's line,
/// and the file's own tag for Murmur's downloads.
pub fn restore(
    db: &Database,
    track_id: i64,
    line: Option<&str>,
    file_line: Option<&str>,
) -> anyhow::Result<()> {
    let conn = db.conn();
    let Some(t) = tracks::get(&conn, track_id)? else {
        anyhow::bail!("song {track_id} isn't in the library");
    };
    tracks::rename(&conn, track_id, &t.title, line)?;
    let downloaded: bool = conn.query_row(
        "SELECT raw_metadata IS NOT NULL FROM tracks WHERE id = ?1",
        [track_id],
        |r| r.get(0),
    )?;
    drop(conn);
    if let (Some(file), true) = (t.file_path.as_deref(), downloaded) {
        let path = Path::new(file);
        let title = tags::read_names(path)
            .ok()
            .and_then(|(t, _)| t)
            .unwrap_or(t.title.clone());
        // The core gate refuses any file Murmur didn't make, or one changed since.
        if let Err(e) = files::write_names(&db.conn(), path, &title, file_line, Backup::Yes) {
            tracing::warn!(file = %path.display(), "artists not put back in the file: {e}");
        }
    }
    Ok(())
}

fn write_file_artists(
    db: &Database,
    path: &Path,
    title: &str,
    artists: &[String],
) -> Option<String> {
    // Keep the file's own title: only the artists change.
    let (file_title, before) = tags::read_names(path).unwrap_or((None, None));
    let title = file_title.as_deref().unwrap_or(title);
    let artist = (!artists.is_empty()).then(|| artists.join(FILE_ARTIST_JOIN));
    if before == artist {
        return before;
    }
    // The core gate refuses any file Murmur didn't make, or one changed since.
    if let Err(e) = files::write_names(&db.conn(), path, title, artist.as_deref(), Backup::Yes) {
        tracing::warn!(file = %path.display(), "artists not written to the file: {e}");
    }
    before
}

/// Spaces MusicBrainz requests at least a second apart, as it asks.
pub struct Pace {
    last: tokio::sync::Mutex<Option<tokio::time::Instant>>,
}

impl Pace {
    pub fn new() -> Pace {
        Pace {
            last: tokio::sync::Mutex::new(None),
        }
    }

    async fn wait(&self) {
        let mut last = self.last.lock().await;
        if let Some(t) = *last {
            let next = t + Duration::from_millis(1100);
            tokio::time::sleep_until(next).await;
        }
        *last = Some(tokio::time::Instant::now());
    }
}

impl Default for Pace {
    fn default() -> Self {
        Self::new()
    }
}

/// Checks one song and saves the result.
pub async fn run(
    db: &Arc<Database>,
    client: &reqwest::Client,
    pace: &Pace,
    known: &std::collections::HashMap<String, u32>,
    track_id: i64,
) -> anyhow::Result<()> {
    let (track, raw, prev) = {
        let conn = db.conn();
        let Some(track) = tracks::get(&conn, track_id)? else {
            return Ok(());
        };
        let raw: Option<String> = conn.query_row(
            "SELECT raw_metadata FROM tracks WHERE id = ?1",
            [track_id],
            |r| r.get(0),
        )?;
        (track, raw, store::get(&conn, track_id)?)
    };

    // A song checked before whose file arrived since: what Murmur or the
    // user chose then still holds, so it's put back if the download's own
    // cleanup changed it.
    if let Some(p) = &prev {
        if p.seen_file != track.file_path {
            if let Some(chosen) = &p.chosen {
                let mut c = p.clone();
                let before_file = set_artists(db, track_id, chosen)?;
                if c.before_file.is_none() {
                    c.before_file = before_file;
                }
                c.seen_file = track.file_path.clone();
                store::save(&db.conn(), &c)?;
                return Ok(());
            }
        }
    }

    let info = info(&track, raw.as_deref());
    let uploader = info
        .src
        .uploader
        .as_deref()
        .map(|u| u.strip_suffix(" - Topic").unwrap_or(u).to_string());
    let mut title_credits = parse::from_title(&info.src.title, uploader.as_deref());
    for l in parse::from_title(&track.title, uploader.as_deref()) {
        if !title_credits
            .iter()
            .any(|x| compact(&x.whole) == compact(&l.whole))
        {
            title_credits.push(l);
        }
    }
    let described = info
        .description
        .as_deref()
        .map(parse::from_description)
        .unwrap_or_default();

    // Ask the sites, with the artists as the app has them for now.
    let rough = Song {
        title: track.title.clone(),
        artists: current_artists(&track, &info, &[]),
        duration: track.duration,
    };
    let mut matched = Vec::new();
    let mut failures = 0;
    match lookup::youtube_music(client, &rough).await {
        Ok(found) => matched.extend(lookup::pick("YouTube Music", &rough, &found)),
        Err(e) => {
            failures += 1;
            tracing::info!(track_id, "YouTube Music not reached for credits: {e}");
        }
    }
    pace.wait().await;
    match lookup::musicbrainz(client, &rough).await {
        Ok(found) => matched.extend(lookup::pick("MusicBrainz", &rough, &found)),
        Err(e) => {
            failures += 1;
            tracing::info!(track_id, "MusicBrainz not reached for credits: {e}");
        }
    }

    let mut check = Check {
        track_id,
        seen_file: track.file_path.clone(),
        ..prev.clone().unwrap_or_default()
    };
    check.track_id = track_id;
    if failures == 2 {
        check.state = "failed".into();
        check.attempts += 1;
        store::save(&db.conn(), &check)?;
        return Ok(());
    }

    // The same artist under another name (an old name or an alias) isn't a
    // different artist: the song keeps the name it has.
    let rough_sites: Vec<SiteCredits> = matched.iter().map(|m| m.credits.clone()).collect();
    let current = current_artists(&track, &info, &rough_sites);
    let mut sites = Vec::new();
    for mut m in matched {
        if m.credits.site == "MusicBrainz" {
            more_names(client, pace, &current, &mut m).await;
        }
        sites.push(same_names(&current, &m));
    }
    // Known from other songs: this song's own line doesn't vouch for itself.
    let own = track
        .artist
        .as_deref()
        .map(store::artist_line_keys)
        .unwrap_or_default();
    let is_known = |n: &str| {
        let k = compact(n);
        known.get(&k).copied().unwrap_or(0) > u32::from(own.contains(&k))
    };
    let d = parse::decide(&current, &title_credits, &described, &sites, &is_known);

    if let Some(artists) = &d.apply {
        if check.before.is_none() {
            check.before = track.artist.clone();
        }
        let before_file = set_artists(db, track_id, artists)?;
        if check.before_file.is_none() {
            check.before_file = before_file;
        }
        check.auto = true;
        check.chosen = Some(artists.clone());
    }
    let (state, choices): (&str, Vec<Choice>) = match (&d.found, &d.review) {
        (_, Some(r)) => ("review", r.clone()),
        // The artists as they are first, as for review, so the screen can
        // show what changes.
        (Some(f), None) => (
            "found",
            vec![
                Choice {
                    artists: d.apply.clone().unwrap_or_else(|| current.clone()),
                    from: vec!["now".into()],
                },
                f.clone(),
            ],
        ),
        (None, None) => ("clear", Vec::new()),
    };
    // The user already dismissed these same choices: don't ask again.
    let same_as_dismissed = prev
        .as_ref()
        .is_some_and(|p| p.state == "dismissed" && same_choices(&p.choices, &choices));
    check.state = if same_as_dismissed {
        "dismissed"
    } else {
        state
    }
    .into();
    check.choices = choices;
    store::save(&db.conn(), &check)?;
    Ok(())
}

/// Fills in the other names of a site's artists that the song doesn't name,
/// from MusicBrainz, when the song has a name the site doesn't: they may be
/// the same artist.
async fn more_names(
    client: &reqwest::Client,
    pace: &Pace,
    current: &[String],
    m: &mut lookup::Matched,
) {
    let named = |n: &str| current.iter().any(|c| compact(c) == compact(n));
    let unmatched_here = current.iter().any(|c| {
        !m.credits
            .artists
            .iter()
            .chain(m.aka.iter().flatten())
            .any(|n| compact(n) == compact(c))
    });
    if !unmatched_here {
        return;
    }
    for i in 0..m.credits.artists.len() {
        let known = std::iter::once(&m.credits.artists[i])
            .chain(&m.aka[i])
            .any(|n| named(n));
        let Some(id) = m.ids[i].clone().filter(|_| !known) else {
            continue;
        };
        pace.wait().await;
        match lookup::musicbrainz_names(client, &id).await {
            Ok(names) => m.aka[i].extend(names),
            Err(e) => tracing::info!("MusicBrainz artist names not read: {e}"),
        }
    }
}

/// A site's credits with each artist the song already names under another
/// of their names spelled the way the song has it.
fn same_names(current: &[String], m: &lookup::Matched) -> SiteCredits {
    let mut c = m.credits.clone();
    for (i, a) in c.artists.iter_mut().enumerate() {
        let all: Vec<String> = std::iter::once(a.clone())
            .chain(m.aka.get(i).cloned().unwrap_or_default())
            .map(|n| compact(&n))
            .collect();
        if let Some(mine) = current.iter().find(|x| all.contains(&compact(x))) {
            *a = mine.clone();
        }
    }
    c
}

fn same_choices(a: &[Choice], b: &[Choice]) -> bool {
    let key = |c: &Choice| c.artists.iter().map(|x| compact(x)).collect::<Vec<_>>();
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| key(x) == key(y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(artist: Option<&str>) -> tracks::Track {
        tracks::Track {
            id: 1,
            source: "soundcloud".into(),
            source_id: Some("1".into()),
            source_url: None,
            title: "Song".into(),
            artist: artist.map(str::to_string),
            file_path: None,
            format: None,
            added_at: String::new(),
            album: None,
            duration: Some(200.0),
            cover_url: None,
            file_missing: false,
            release_kind: None,
            release_page: None,
            source_gone: false,
        }
    }

    #[test]
    fn another_name_of_the_same_artist_is_not_a_conflict() {
        let m = lookup::Matched {
            credits: SiteCredits {
                site: "MusicBrainz",
                artists: vec!["xaev".into(), "trustt".into()],
            },
            aka: vec![vec![], vec!["alyx trick".into()]],
            ids: vec![None, None],
        };
        let current = vec!["xaev".to_string(), "alyx trick".to_string()];
        let s = same_names(&current, &m);
        assert_eq!(s.artists, vec!["xaev", "alyx trick"]);
        let d = parse::decide(&current, &[], &[], &[s], &|_| false);
        assert_eq!(d, parse::Decision::default());
    }

    #[test]
    fn current_artists_come_back_as_a_list() {
        let raw = r#"{"title":"Song","artists":["Tyler, the Creator","B"],"uploader":"x"}"#;
        let t = track(Some("Tyler, the Creator, B"));
        let i = info(&t, Some(raw));
        assert_eq!(
            current_artists(&t, &i, &[]),
            vec!["Tyler, the Creator", "B"]
        );
        // A streaming entry whose line a site spells out.
        let t = track(Some("A, B & C"));
        let i = info(&t, None);
        let s = SiteCredits {
            site: "YouTube Music",
            artists: vec!["A".into(), "B".into(), "C".into()],
        };
        assert_eq!(current_artists(&t, &i, &[s]), vec!["A", "B", "C"]);
        // Otherwise the line stays whole.
        assert_eq!(current_artists(&t, &i, &[]), vec!["A, B & C"]);
    }
}
