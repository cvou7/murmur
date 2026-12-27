//! Reads the play log and ratings into one report.
//!
//! A play counts once: imported plays (Last.fm, ListenBrainz) were already
//! checked against Murmur's own log and each other when they came in.
//! MusicBee's totals have no dates, so they only join "all time", and by the
//! same rule as the Plays column: the larger of MusicBee's total and the
//! dated imported plays, added to Murmur's own.

use std::collections::HashMap;

use rusqlite::{params, Connection};
use serde::Serialize;

/// A song the report mentions. Library songs show the library's names.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Song {
    pub track_id: Option<i64>,
    /// `local`, `youtube` or `soundcloud`; empty when only a service knows it.
    pub source: String,
    pub url: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Seconds, when known.
    pub duration: Option<f64>,
    /// 0.0 to 10.0.
    pub rating: Option<f64>,
    /// When it was rated (Unix seconds), if that falls in the period.
    pub rated_at: Option<i64>,
    /// Played before the period began.
    pub earlier: bool,
}

/// A play or a skip in the period.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Event {
    /// When the song started, Unix seconds.
    pub at: i64,
    /// Index into `songs`.
    pub song: usize,
    pub skip: bool,
    /// Seconds really heard; null when that wasn't measured.
    pub heard: Option<f64>,
    /// Where it played from: `local`, `youtube`, `soundcloud`, or the
    /// service an imported play came from.
    pub from: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Report {
    pub songs: Vec<Song>,
    /// Oldest first.
    pub events: Vec<Event>,
    /// All time only: plays known from another player with no date, per
    /// song index.
    pub undated: Vec<(usize, u64)>,
    /// Artist lines played before the period, with their library song.
    pub earlier_artists: Vec<(Option<i64>, String)>,
    /// The first dated play there is, in any period.
    pub first_play: Option<i64>,
}

struct Library {
    title: String,
    artist: Option<String>,
    album: Option<String>,
    duration: Option<f64>,
    source: String,
    url: Option<String>,
}

/// One row of a log, before it's tied to a song.
struct Row {
    at: i64,
    skip: bool,
    track_id: Option<i64>,
    source: String,
    url: Option<String>,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    duration: Option<f64>,
    heard: Option<f64>,
    from: String,
}

fn has_table(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |r| r.get(0),
    )
}

fn has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
        params![table, column],
        |r| r.get(0),
    )
}

fn library(conn: &Connection) -> rusqlite::Result<HashMap<i64, Library>> {
    let mut stmt =
        conn.prepare("SELECT id, title, artist, album, duration, source, source_url FROM tracks")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get(0)?,
            Library {
                title: r.get(1)?,
                artist: r.get(2)?,
                album: r.get(3)?,
                duration: r.get(4)?,
                source: r.get(5)?,
                url: r.get(6)?,
            },
        ))
    })?;
    rows.collect()
}

/// Which library song each link belongs to, so a song streamed before it was
/// added counts for it.
fn links(
    conn: &Connection,
    library: &HashMap<i64, Library>,
) -> rusqlite::Result<HashMap<String, i64>> {
    let mut out = HashMap::new();
    if has_table(conn, "track_links")? {
        let mut stmt = conn
            .prepare("SELECT source_url, track_id FROM track_links WHERE source_url IS NOT NULL")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (url, id) = row?;
            out.insert(url, id);
        }
    }
    for (id, t) in library {
        if let Some(url) = &t.url {
            out.insert(url.clone(), *id);
        }
    }
    Ok(out)
}

fn rows(conn: &Connection, to: i64) -> rusqlite::Result<Vec<Row>> {
    let mut out = Vec::new();
    if has_table(conn, "playback_plays")? {
        let heard = if has_column(conn, "playback_plays", "heard")? {
            "heard"
        } else {
            "NULL"
        };
        let mut stmt = conn.prepare(&format!(
            "SELECT CAST(strftime('%s', played_at) AS INTEGER) AS at, kind, track_id, source, url,
                    COALESCE(title, ''), artist, album, duration, {heard}
               FROM playback_plays WHERE at < ?1"
        ))?;
        let found = stmt.query_map([to], |r| {
            let source: String = r.get(3)?;
            Ok(Row {
                at: r.get(0)?,
                skip: r.get::<_, String>(1)? == "skip",
                track_id: r.get(2)?,
                from: source.clone(),
                source,
                url: r.get(4)?,
                title: r.get(5)?,
                artist: r.get(6)?,
                album: r.get(7)?,
                duration: r.get(8)?,
                heard: r.get(9)?,
            })
        })?;
        for row in found {
            out.push(row?);
        }
    }
    if has_table(conn, "playback_imported_plays")? {
        let mut stmt = conn.prepare(
            "SELECT CAST(strftime('%s', played_at) AS INTEGER) AS at, track_id, title, artist,
                    album, source
               FROM playback_imported_plays WHERE at < ?1",
        )?;
        let found = stmt.query_map([to], |r| {
            Ok(Row {
                at: r.get(0)?,
                skip: false,
                track_id: r.get(1)?,
                source: String::new(),
                url: None,
                title: r.get(2)?,
                artist: r.get(3)?,
                album: r.get(4)?,
                duration: None,
                heard: None,
                from: r.get(5)?,
            })
        })?;
        for row in found {
            out.push(row?);
        }
    }
    out.sort_by_key(|r| r.at);
    Ok(out)
}

/// What makes two log rows the same song: the library entry, else the names,
/// else the link.
#[derive(Hash, PartialEq, Eq, Clone)]
enum Key {
    Track(i64),
    Names(String, String),
    Url(String),
}

fn key(track_id: Option<i64>, artist: Option<&str>, title: &str, url: Option<&str>) -> Key {
    match (track_id, url) {
        (Some(id), _) => Key::Track(id),
        (None, Some(url)) if title.is_empty() => Key::Url(url.to_string()),
        _ => Key::Names(
            artist.unwrap_or_default().trim().to_lowercase(),
            title.trim().to_lowercase(),
        ),
    }
}

#[derive(Default)]
struct Songs {
    list: Vec<Song>,
    by_key: HashMap<Key, usize>,
}

impl Songs {
    /// The song's place in the list, filling in what an earlier row didn't know.
    fn add(&mut self, key: Key, song: Song) -> usize {
        match self.by_key.get(&key) {
            Some(&i) => {
                let had = &mut self.list[i];
                if had.source.is_empty() {
                    had.source = song.source;
                }
                had.url = had.url.take().or(song.url);
                had.album = had.album.take().or(song.album);
                had.duration = had.duration.or(song.duration);
                i
            }
            None => {
                self.list.push(song);
                self.by_key.insert(key, self.list.len() - 1);
                self.list.len() - 1
            }
        }
    }
}

fn library_song(id: i64, t: &Library) -> Song {
    Song {
        track_id: Some(id),
        source: t.source.clone(),
        url: t.url.clone(),
        title: t.title.clone(),
        artist: t.artist.clone(),
        album: t.album.clone(),
        duration: t.duration,
        ..Default::default()
    }
}

/// The report for `from..to` (Unix seconds); no `from` is all time.
pub fn report(conn: &Connection, from: Option<i64>, to: Option<i64>) -> rusqlite::Result<Report> {
    let library = library(conn)?;
    let links = links(conn, &library)?;
    let to = to.unwrap_or(i64::MAX);
    let start = from.unwrap_or(i64::MIN);
    let mut songs = Songs::default();
    let mut report = Report::default();
    let mut earlier: HashMap<Key, (Option<i64>, Option<String>)> = HashMap::new();
    // Dated imported plays per song, to set against another player's totals.
    let mut imported: HashMap<i64, u64> = HashMap::new();

    for row in rows(conn, to)? {
        let track_id = row
            .track_id
            .or_else(|| row.url.as_ref().and_then(|u| links.get(u).copied()))
            .filter(|id| library.contains_key(id));
        let k = key(
            track_id,
            row.artist.as_deref(),
            &row.title,
            row.url.as_deref(),
        );
        if !row.skip {
            report.first_play.get_or_insert(row.at);
        }
        if row.at < start {
            if !row.skip {
                let artist = match track_id {
                    Some(id) => library[&id].artist.clone(),
                    None => row.artist,
                };
                earlier.insert(k, (track_id, artist));
            }
            continue;
        }
        if let (Some(id), false) = (track_id, row.from == row.source) {
            *imported.entry(id).or_default() += 1;
        }
        let song = match track_id {
            Some(id) => library_song(id, &library[&id]),
            None => Song {
                source: row.source,
                url: row.url,
                title: row.title,
                artist: row.artist,
                album: row.album,
                duration: row.duration,
                ..Default::default()
            },
        };
        let song = songs.add(k, song);
        report.events.push(Event {
            at: row.at,
            song,
            skip: row.skip,
            heard: row.heard,
            from: row.from,
        });
    }

    // Another player's totals: no dates, so they're part of all time, and
    // for a period they only say the song was known before.
    if has_table(conn, "playback_imported_counts")? {
        let mut stmt = conn.prepare(
            "SELECT track_id, plays FROM playback_imported_counts WHERE plays > 0 ORDER BY track_id",
        )?;
        let totals = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? as u64))
        })?;
        for row in totals {
            let (id, plays) = row?;
            let Some(t) = library.get(&id) else { continue };
            match from {
                None => {
                    let extra = plays.saturating_sub(imported.get(&id).copied().unwrap_or(0));
                    if extra > 0 {
                        let i = songs.add(Key::Track(id), library_song(id, t));
                        report.undated.push((i, extra));
                    }
                }
                Some(_) => {
                    earlier.insert(Key::Track(id), (Some(id), t.artist.clone()));
                }
            }
        }
    }

    if has_table(conn, "ratings")? {
        let mut stmt = conn.prepare(
            "SELECT track_id, rating, CAST(strftime('%s', rated_at) AS INTEGER)
               FROM ratings WHERE rating IS NOT NULL ORDER BY track_id",
        )?;
        let ratings = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<i64>>(2)?,
            ))
        })?;
        for row in ratings {
            let (id, tenths, at) = row?;
            let rated_at = at.filter(|at| *at >= start && *at < to);
            // A song with no plays here is listed only if it was rated now.
            let i = match songs.by_key.get(&Key::Track(id)) {
                Some(&i) => i,
                None => match (library.get(&id), rated_at) {
                    (Some(t), Some(_)) => songs.add(Key::Track(id), library_song(id, t)),
                    _ => continue,
                },
            };
            songs.list[i].rating = Some(tenths as f64 / 10.0);
            songs.list[i].rated_at = rated_at;
        }
    }

    for (k, &i) in &songs.by_key {
        songs.list[i].earlier = earlier.contains_key(k);
    }
    let mut lines: Vec<(Option<i64>, String)> = earlier
        .into_values()
        .filter_map(|(id, artist)| artist.map(|a| (id, a)))
        .collect();
    lines.sort();
    lines.dedup();
    report.earlier_artists = lines;
    report.songs = songs.list;
    Ok(report)
}

/// A song heard or added on one of the days asked about.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct DaySong {
    pub track_id: Option<i64>,
    pub source: String,
    pub url: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    /// Plays that day; 0 for a song in `added`.
    pub plays: u64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Day {
    /// The start of the day, as asked for.
    pub from: i64,
    /// Most played first.
    pub played: Vec<DaySong>,
    /// Songs added to the library that day, in the order they came.
    pub added: Vec<DaySong>,
}

/// What was played and added in each of `days` (`from..to`, Unix seconds),
/// for "On this day". Days with neither are left out. MusicBee's totals have
/// no dates, so they're never part of a day.
pub fn days(conn: &Connection, days: &[(i64, i64)]) -> rusqlite::Result<Vec<Day>> {
    let library = library(conn)?;
    let links = links(conn, &library)?;
    let last = days.iter().map(|d| d.1).max().unwrap_or(i64::MIN);
    let rows = rows(conn, last)?;
    let mut added = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, CAST(strftime('%s', added_at) AS INTEGER) AS at FROM tracks
              WHERE at IS NOT NULL ORDER BY at, id",
        )?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            added.push(row?);
        }
    }
    let song = |id: Option<i64>, row: Option<&Row>| match (id, row) {
        (Some(id), _) => {
            let t = &library[&id];
            DaySong {
                track_id: Some(id),
                source: t.source.clone(),
                url: t.url.clone(),
                title: t.title.clone(),
                artist: t.artist.clone(),
                duration: t.duration,
                plays: 0,
            }
        }
        (None, Some(r)) => DaySong {
            track_id: None,
            source: r.source.clone(),
            url: r.url.clone(),
            title: r.title.clone(),
            artist: r.artist.clone(),
            duration: r.duration,
            plays: 0,
        },
        (None, None) => DaySong::default(),
    };
    let mut out = Vec::new();
    for &(from, to) in days {
        let mut day = Day {
            from,
            ..Default::default()
        };
        let mut at: HashMap<Key, usize> = HashMap::new();
        let start = rows.partition_point(|r| r.at < from);
        for row in rows[start..].iter().take_while(|r| r.at < to) {
            if row.skip {
                continue;
            }
            let id = row
                .track_id
                .or_else(|| row.url.as_ref().and_then(|u| links.get(u).copied()))
                .filter(|id| library.contains_key(id));
            let k = key(id, row.artist.as_deref(), &row.title, row.url.as_deref());
            let i = *at.entry(k).or_insert_with(|| {
                day.played.push(song(id, Some(row)));
                day.played.len() - 1
            });
            day.played[i].plays += 1;
        }
        day.played.sort_by_key(|s| std::cmp::Reverse(s.plays));
        day.added = added
            .iter()
            .filter(|(_, at)| *at >= from && *at < to)
            .map(|(id, _)| song(Some(*id), None))
            .collect();
        if !day.played.is_empty() || !day.added.is_empty() {
            out.push(day);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
