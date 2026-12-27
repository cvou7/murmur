//! Mixes (seeded playlists): the user picks artists or songs and Murmur
//! fills a list of about thirty songs that go with them.
//!
//! Where songs come from: the sites' radio for each picked song; for a picked
//! artist, a few of their own songs, their radios, and the top songs of the
//! artists beside them. A slider says how much of the mix is the user's own
//! library (none by default). Pinned songs stay through a refresh. Songs
//! taken out, skipped or rated low don't come back, and an artist turned down
//! twice stops turning up.
//!
//! - `GET /mixes`, `POST /mixes` `{seed}`
//! - `GET`, `PUT` `{name?, mix_in?}` and `DELETE /mixes/{id}`
//! - `POST /mixes/{id}/seeds` `{seed}`, `DELETE /mixes/{id}/seeds/{seed}`
//! - `POST /mixes/{id}/refresh`
//! - `POST /mixes/{id}/remove` `{key, removed}`, `POST /mixes/{id}/pin` `{key, pinned}`

use std::collections::{HashMap, HashSet};

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use murmur_core::catalog::CatalogArtist;
use murmur_core::http::error;
use murmur_core::names::{artist_keys, compact, MatchKey};
use murmur_core::related::Seed as RadioSeed;
use murmur_core::source_url;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::auto;
use crate::cache::{Run, DAY};
use crate::routes::{db_fail, Page, Song};
use crate::taste::lead;
use crate::{store, Discovery};

/// Songs in a mix.
const SIZE: usize = 30;
/// Seeds in a mix at most.
const MAX_SEEDS: usize = 12;
/// Songs by one artist in a mix, and by a picked artist.
const PER_ARTIST: usize = 3;
const PER_PICKED_ARTIST: usize = 5;
/// Songs longer than this are sets and full albums.
const LONGEST: f64 = 20.0 * 60.0;
/// Ratings (tenths) that steer a mix towards a song, or away from it.
const LOVED: i64 = 75;
const DISLIKED: i64 = 50;

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum NewSeed {
    Artist {
        name: String,
        site: Option<String>,
        id: Option<String>,
        cover_url: Option<String>,
    },
    Song {
        track_id: Option<i64>,
        url: Option<String>,
        title: Option<String>,
        artist: Option<String>,
        cover_url: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Seed {
    id: i64,
    kind: String,
    name: String,
    artist: Option<String>,
    url: Option<String>,
    site: Option<String>,
    page_id: Option<String>,
    cover_url: Option<String>,
    track_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct MixSong {
    key: String,
    url: Option<String>,
    track_id: Option<i64>,
    title: String,
    artist: Option<String>,
    duration: Option<f64>,
    cover_url: Option<String>,
    reason: String,
    pinned: bool,
    /// The artist's page on the site the song came from, when it said.
    artist_page: Option<Page>,
    /// A library song whose file is there.
    downloaded: bool,
}

pub(crate) fn routes() -> Router<Discovery> {
    Router::new()
        .route("/mixes", get(list).post(create))
        .route("/mixes/auto", put(auto::switch))
        .route("/recommend", post(crate::recommend::recommend))
        .route("/recommend/dismiss", post(crate::recommend::dismiss))
        .route("/mixes/{id}", get(one).put(change).delete(remove))
        .route("/mixes/{id}/seeds", post(add_seed))
        .route("/mixes/{id}/seeds/{seed}", delete(remove_seed))
        .route("/mixes/{id}/refresh", post(refresh))
        .route("/mixes/{id}/remove", post(remove_song))
        .route("/mixes/{id}/pin", post(pin_song))
}

// ----- Seeds -------------------------------------------------------------

fn https(url: Option<String>) -> Option<String> {
    url.filter(|u| u.starts_with("https://"))
}

fn text(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().chars().take(300).collect::<String>())
        .filter(|s| !s.is_empty())
}

/// A seed as it'll be kept, or why it can't be one.
fn checked(conn: &Connection, new: NewSeed) -> Result<Seed, &'static str> {
    let mut seed = Seed {
        id: 0,
        kind: String::new(),
        name: String::new(),
        artist: None,
        url: None,
        site: None,
        page_id: None,
        cover_url: None,
        track_id: None,
    };
    match new {
        NewSeed::Artist {
            name,
            site,
            id,
            cover_url,
        } => {
            seed.kind = "artist".into();
            seed.name = text(Some(name)).ok_or("an artist needs a name")?;
            // Search checks the site and the ID before anything is asked.
            seed.site = site.filter(|s| s == "youtube" || s == "soundcloud");
            seed.page_id = text(id).filter(|_| seed.site.is_some());
            seed.cover_url = https(cover_url);
        }
        NewSeed::Song {
            track_id: Some(id), ..
        } => {
            let t = murmur_core::tracks::get(conn, id)
                .ok()
                .flatten()
                .ok_or("that song isn't in the library")?;
            seed.kind = "song".into();
            seed.name = t.title;
            seed.artist = t.artist;
            seed.url = t.source_url;
            seed.cover_url = t.cover_url;
            seed.track_id = Some(id);
        }
        NewSeed::Song {
            url,
            title,
            artist,
            cover_url,
            ..
        } => {
            let clean = source_url::clean(url.as_deref().unwrap_or(""))
                .map_err(|_| "that isn't a song link Murmur knows")?;
            seed.kind = "song".into();
            seed.name = text(title).ok_or("a song needs a title")?;
            seed.artist = text(artist);
            seed.url = Some(clean.url);
            seed.cover_url = https(cover_url);
        }
    }
    Ok(seed)
}

fn insert_seed(conn: &Connection, mix: i64, s: &Seed) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO discovery_seeds (mix_id, kind, name, artist, url, site, page_id, cover_url, track_id)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9
          WHERE NOT EXISTS (SELECT 1 FROM discovery_seeds
                             WHERE mix_id = ?1 AND kind = ?2 AND name = ?3 AND artist IS ?4)",
        params![mix, s.kind, s.name, s.artist, s.url, s.site, s.page_id, s.cover_url, s.track_id],
    )?;
    Ok(())
}

fn seeds(conn: &Connection, mix: i64) -> rusqlite::Result<Vec<Seed>> {
    conn.prepare(
        "SELECT id, kind, name, artist, url, site, page_id, cover_url, track_id
           FROM discovery_seeds WHERE mix_id = ?1 ORDER BY id",
    )?
    .query_map([mix], |r| {
        Ok(Seed {
            id: r.get(0)?,
            kind: r.get(1)?,
            name: r.get(2)?,
            artist: r.get(3)?,
            url: r.get(4)?,
            site: r.get(5)?,
            page_id: r.get(6)?,
            cover_url: r.get(7)?,
            track_id: r.get(8)?,
        })
    })?
    .collect()
}

/// The mix's songs in order, without the ones taken out.
fn songs(conn: &Connection, mix: i64) -> rusqlite::Result<Vec<MixSong>> {
    let mut songs: Vec<MixSong> = conn
        .prepare(
            "SELECT key, url,
                -- Added to the library since: it's the library's song now.
                COALESCE((SELECT id FROM tracks t WHERE t.id = s.track_id),
                         (SELECT id FROM tracks t WHERE t.source_url = s.url LIMIT 1)),
                title, artist, duration, cover_url, reason, pinned, artist_site, artist_id
           FROM discovery_songs s WHERE mix_id = ?1 AND removed = 0 ORDER BY position, key",
        )?
        .query_map([mix], |r| {
            Ok(MixSong {
                key: r.get(0)?,
                url: r.get(1)?,
                track_id: r.get(2)?,
                title: r.get(3)?,
                artist: r.get(4)?,
                duration: r.get(5)?,
                cover_url: r.get(6)?,
                reason: r.get(7)?,
                pinned: r.get(8)?,
                artist_page: match (r.get(9)?, r.get(10)?) {
                    (Some(site), Some(id)) => Some(Page { site, id }),
                    _ => None,
                },
                downloaded: false,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    for s in &mut songs {
        if let Some(t) = s
            .track_id
            .and_then(|id| murmur_core::tracks::get(conn, id).ok().flatten())
        {
            s.downloaded = t.file_path.is_some() && !t.file_missing;
        }
    }
    Ok(songs)
}

struct Mix {
    id: i64,
    name: String,
    mix_in: u8,
    made_at: Option<i64>,
    /// Made and renewed by Murmur.
    auto: bool,
}

fn mixes(conn: &Connection, only: Option<i64>) -> rusqlite::Result<Vec<Mix>> {
    conn.prepare(
        "SELECT id, name, mix_in, made_at, auto IS NOT NULL FROM discovery_mixes
          WHERE ?1 IS NULL OR id = ?1
          ORDER BY auto IS NULL, auto != 'weekly', auto, id DESC",
    )?
    .query_map([only], |r| {
        Ok(Mix {
            id: r.get(0)?,
            name: r.get(1)?,
            mix_in: r.get(2)?,
            made_at: r.get(3)?,
            auto: r.get(4)?,
        })
    })?
    .collect()
}

fn mix(conn: &Connection, id: i64) -> rusqlite::Result<Option<Mix>> {
    Ok(mixes(conn, Some(id))?.pop())
}

/// "Alpha mix", "Alpha and Beta mix".
fn name_for(seeds: &[Seed]) -> String {
    let names: Vec<&str> = seeds.iter().map(|s| s.name.as_str()).collect();
    match names[..] {
        [] => "Mix".into(),
        [a] => format!("{a} mix"),
        [a, b, ..] => format!("{a} and {b} mix"),
    }
}

// ----- Filling -----------------------------------------------------------

/// A song that might go into the mix.
#[derive(Debug, Clone)]
pub(crate) struct Candidate {
    pub(crate) song: Song,
    pub(crate) reason: String,
    /// What this reason alone was worth, so the best one is shown.
    best: f64,
    pub(crate) score: f64,
}

#[derive(Default)]
pub(crate) struct Pool {
    pub(crate) list: Vec<Candidate>,
    by_title: HashMap<String, Vec<usize>>,
}

impl Pool {
    /// Adds one source's songs, best first. A song found twice counts for
    /// more.
    pub(crate) fn add(&mut self, songs: Vec<Song>, weight: f64, reason: &str) {
        for (place, song) in songs.into_iter().enumerate() {
            if song.duration.is_some_and(|d| d > LONGEST) {
                continue;
            }
            let key = MatchKey::new(&song.title, song.artist.as_deref(), song.duration);
            if key.title.is_empty() {
                continue;
            }
            let worth = weight / (1.0 + place as f64 / 15.0);
            let at = self.by_title.entry(key.title.clone()).or_default();
            let same = at.iter().copied().find(|&i| {
                let s = &self.list[i].song;
                s.url == song.url
                    || key.same_song(&MatchKey::new(&s.title, s.artist.as_deref(), s.duration))
            });
            match same {
                Some(i) => {
                    let c = &mut self.list[i];
                    c.score += worth;
                    if worth > c.best {
                        c.best = worth;
                        c.reason = reason.to_string();
                    }
                }
                None => {
                    at.push(self.list.len());
                    self.list.push(Candidate {
                        song,
                        reason: reason.to_string(),
                        best: worth,
                        score: worth,
                    });
                }
            }
        }
    }
}

pub(crate) struct Owned {
    pub(crate) song: Song,
    /// It has a file or a link.
    playable: bool,
    pub(crate) key: MatchKey,
}

/// The library, to tell what the user already has.
pub(crate) fn library(conn: &Connection) -> rusqlite::Result<Vec<Owned>> {
    conn.prepare(
        "SELECT id, title, artist, duration, source_url, cover_url,
                file_path IS NOT NULL OR source_url IS NOT NULL
           FROM tracks WHERE hidden = 0",
    )?
    .query_map([], |r| {
        let title: String = r.get(1)?;
        let artist: Option<String> = r.get(2)?;
        let duration: Option<f64> = r.get(3)?;
        Ok(Owned {
            playable: r.get(6)?,
            key: MatchKey::new(&title, artist.as_deref(), duration),
            song: Song {
                track_id: Some(r.get(0)?),
                title,
                artist,
                duration,
                url: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                cover_url: r.get(5)?,
                ..Default::default()
            },
        })
    })?
    .collect()
}

pub(crate) fn song_key(s: &Song) -> String {
    match s.track_id {
        Some(id) if s.url.is_empty() => format!("track:{id}"),
        _ => s.url.clone(),
    }
}

fn has_table(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |r| r.get(0),
    )
    .unwrap_or(false)
}

/// Takes note of what the user did with the mix's songs since they were put
/// there: skipped ones and low ratings don't come back.
fn notice_feedback(conn: &Connection, mix: i64) -> rusqlite::Result<()> {
    if has_table(conn, "playback_plays") {
        conn.execute(
            "UPDATE discovery_songs AS s SET removed = 2
              WHERE mix_id = ?1 AND removed = 0 AND pinned = 0 AND EXISTS (
                    SELECT 1 FROM playback_plays p
                     WHERE p.kind = 'skip'
                       AND (p.url = s.url OR p.track_id = s.track_id)
                       AND CAST(strftime('%s', p.played_at) AS INTEGER) >= s.added_at)",
            [mix],
        )?;
    }
    if has_table(conn, "ratings") {
        conn.execute(
            "UPDATE discovery_songs SET removed = 2
              WHERE mix_id = ?1 AND removed = 0 AND pinned = 0 AND track_id IN
                    (SELECT track_id FROM ratings WHERE rating < ?2)",
            params![mix, DISLIKED],
        )?;
    }
    Ok(())
}

/// The mix's songs the user rated highly: more like them, please.
fn loved(conn: &Connection, mix: i64) -> rusqlite::Result<Vec<(Song, i64)>> {
    if !has_table(conn, "ratings") {
        return Ok(Vec::new());
    }
    conn.prepare(
        "SELECT t.id, t.title, t.artist, t.duration, t.source_url, r.rating
           FROM discovery_songs s
           JOIN tracks t ON t.id = s.track_id OR t.source_url = s.url
           JOIN ratings r ON r.track_id = t.id
          WHERE s.mix_id = ?1 AND r.rating >= ?2
          GROUP BY t.id ORDER BY r.rating DESC LIMIT 2",
    )?
    .query_map(params![mix, LOVED], |r| {
        Ok((
            Song {
                track_id: Some(r.get(0)?),
                title: r.get(1)?,
                artist: r.get(2)?,
                duration: r.get(3)?,
                url: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                ..Default::default()
            },
            r.get(5)?,
        ))
    })?
    .collect()
}

/// Links the user has already heard.
fn heard(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    if !has_table(conn, "playback_history") {
        return Ok(HashSet::new());
    }
    conn.prepare("SELECT DISTINCT url FROM playback_history WHERE url IS NOT NULL")?
        .query_map([], |r| r.get(0))?
        .collect()
}

impl Discovery {
    /// Songs the sites play after this one.
    pub(crate) async fn radio(&self, run: &mut Run, seed: &Song) -> Vec<Song> {
        let Ok(related) = self.related() else {
            return Vec::new();
        };
        let ask = RadioSeed {
            title: Some(seed.title.clone()),
            artist: seed.artist.clone(),
            url: Some(seed.url.clone()).filter(|u| !u.is_empty()),
            duration: seed.duration,
        };
        let key = match &ask.url {
            Some(u) => format!("radio:{u}"),
            None => format!(
                "radio:{}:{}",
                compact(seed.artist.as_deref().unwrap_or("")),
                compact(&seed.title)
            ),
        };
        self.cached(run, &key, 3 * DAY, || async {
            Ok(related
                .related(&ask)
                .await?
                .into_iter()
                .map(Song::from)
                .collect::<Vec<_>>())
        })
        .await
        .unwrap_or_default()
    }

    async fn gather(&self, run: &mut Run, mix: i64, seeds: &[Seed]) -> anyhow::Result<Pool> {
        let mut pool = Pool::default();
        for seed in seeds {
            if seed.kind == "song" {
                let song = Song {
                    url: seed.url.clone().unwrap_or_default(),
                    title: seed.name.clone(),
                    artist: seed.artist.clone(),
                    ..Default::default()
                };
                let found = self.radio(run, &song).await;
                pool.add(found, 1.0, &format!("Goes with “{}”", seed.name));
                continue;
            }
            let page = match (&seed.site, &seed.page_id) {
                (Some(site), Some(id)) => Some(CatalogArtist {
                    site: site.clone(),
                    id: id.clone(),
                    name: seed.name.clone(),
                    ..Default::default()
                }),
                _ => self.page_of(run, &seed.name, "youtube", None).await,
            };
            let Some(page) = page else { continue };
            let top = self.top_songs(run, &page.site, &page.id).await;
            let own = format!("By {}, your pick", seed.name);
            pool.add(top.iter().take(8).cloned().collect(), 0.95, &own);
            let radio = format!("Plays alongside {}", seed.name);
            for song in top.iter().take(2) {
                let found = self.radio(run, song).await;
                // Their own songs in their radio say so.
                let (theirs, others): (Vec<_>, Vec<_>) = found.into_iter().partition(|s| {
                    compact(&lead(s.artist.as_deref().unwrap_or(""))) == compact(&seed.name)
                });
                pool.add(theirs, 1.0, &own);
                pool.add(others, 1.0, &radio);
            }
            for near in self.related_to(run, &page).await.into_iter().take(4) {
                let songs = self.top_songs(run, &near.site, &near.id).await;
                let why = format!("{} is close to {}", near.name, seed.name);
                pool.add(songs.into_iter().take(3).collect(), 0.7, &why);
            }
        }
        let loved = loved(&self.db.conn(), mix)?;
        for (song, rating) in loved {
            let why = format!(
                "Because you rated “{}” {}.{}",
                song.title,
                rating / 10,
                rating % 10
            );
            let found = self.radio(run, &song).await;
            pool.add(found, 0.8, &why);
        }
        Ok(pool)
    }

    /// Fills the mix again, keeping pinned songs where they are.
    pub(crate) async fn fill(&self, id: i64) -> anyhow::Result<()> {
        let seeds = {
            let conn = self.db.conn();
            notice_feedback(&conn, id)?;
            seeds(&conn, id)?
        };
        let mut run = Run::default();
        let pool = self.gather(&mut run, id, &seeds).await?;
        if pool.list.is_empty() {
            if run.gave_up() || run.missed > 0 {
                anyhow::bail!("Couldn't reach the sites.");
            }
            if !seeds.is_empty() {
                anyhow::bail!("Nothing was found to go with these. Try another artist or song.");
            }
        }
        let mut conn = self.db.conn();
        let Some(m) = mix(&conn, id)? else {
            return Ok(());
        };
        let chosen = choose(&conn, &m, &seeds, pool)?;
        write(&mut conn, id, chosen)?;
        run.outcome()
    }

    pub(crate) fn start_fill(&self, id: i64) {
        self.spawn(&format!("mix:{id}"), move |d| async move {
            // A change made while this waited its turn is picked up: the
            // seeds and slider are read when it starts.
            d.fill(id).await
        });
    }
}

/// The songs to put in the mix, beside the pinned ones it has.
fn choose(
    conn: &Connection,
    m: &Mix,
    seeds: &[Seed],
    pool: Pool,
) -> rusqlite::Result<Vec<(Song, String)>> {
    let before = songs(conn, m.id)?;
    let pinned: Vec<&MixSong> = before.iter().filter(|s| s.pinned).collect();
    let had: HashSet<&str> = before.iter().map(|s| s.key.as_str()).collect();

    // What's out for good, and artists turned down more than once.
    let mut out_keys = HashSet::new();
    let mut out_names = Vec::new();
    let mut turned_down: HashMap<String, u32> = HashMap::new();
    let mut st = conn.prepare(
        "SELECT key, title, artist FROM discovery_songs WHERE mix_id = ?1 AND removed != 0",
    )?;
    let rows = st.query_map([m.id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })?;
    for row in rows {
        let (key, title, artist) = row?;
        out_keys.insert(key);
        out_names.push(MatchKey::new(&title, artist.as_deref(), None));
        if let Some(a) = &artist {
            *turned_down.entry(compact(&lead(a))).or_default() += 1;
        }
    }
    for (url, names) in store::unwanted(conn)? {
        out_keys.insert(url);
        out_names.push(names);
    }
    let picked_artists: HashSet<String> = seeds
        .iter()
        .filter(|s| s.kind == "artist")
        .map(|s| compact(&s.name))
        .collect();
    let picked_songs: Vec<MatchKey> = seeds
        .iter()
        .filter(|s| s.kind == "song")
        .map(|s| MatchKey::new(&s.name, s.artist.as_deref(), None))
        .collect();

    let library = library(conn)?;
    let mut by_url: HashMap<&str, usize> = HashMap::new();
    let mut by_title: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, o) in library.iter().enumerate() {
        if !o.song.url.is_empty() {
            by_url.insert(&o.song.url, i);
        }
        by_title.entry(&o.key.title).or_default().push(i);
    }
    let heard = heard(conn)?;

    let mut new = Vec::new();
    let mut mine = Vec::new();
    let mut taken: HashSet<usize> = HashSet::new();
    // Artists the sites play in this mix: their songs in the library fit too.
    let mut fitting: HashMap<String, (f64, String)> = HashMap::new();
    for mut c in pool.list {
        let key = MatchKey::new(&c.song.title, c.song.artist.as_deref(), c.song.duration);
        for a in c
            .song
            .artist
            .as_deref()
            .map(artist_keys)
            .unwrap_or_default()
        {
            let e = fitting.entry(a).or_insert((0.0, c.reason.clone()));
            e.0 += c.score;
        }
        let owned = by_url.get(c.song.url.as_str()).copied().or_else(|| {
            by_title
                .get(key.title.as_str())?
                .iter()
                .copied()
                .find(|&i| library[i].key.same_song(&key))
        });
        match owned {
            Some(i) => {
                if taken.insert(i) && library[i].playable {
                    c.song = library[i].song.clone();
                    mine.push(c);
                }
            }
            None => {
                if !heard.contains(&c.song.url) {
                    new.push(c);
                }
            }
        }
    }
    for (i, o) in library.iter().enumerate() {
        if taken.contains(&i) || !o.playable {
            continue;
        }
        let Some(artist) = &o.song.artist else {
            continue;
        };
        let name = compact(&lead(artist));
        let (score, reason) = if picked_artists.contains(&name) {
            (0.9, format!("By {}, from your library", lead(artist)))
        } else if let Some((s, why)) = fitting.get(&name) {
            (0.3 + s.min(3.0) / 10.0, format!("From your library. {why}"))
        } else {
            continue;
        };
        mine.push(Candidate {
            song: o.song.clone(),
            reason,
            best: score,
            score,
        });
    }

    let allowed = |c: &Candidate| {
        let key = song_key(&c.song);
        if out_keys.contains(&key) || pinned.iter().any(|p| p.key == key) {
            return false;
        }
        let names = MatchKey::new(&c.song.title, c.song.artist.as_deref(), None);
        let same = |o: &MatchKey| o.title == names.title && o.same_song(&names);
        if out_names.iter().any(same) || picked_songs.iter().any(same) {
            return false;
        }
        let artist = compact(&lead(c.song.artist.as_deref().unwrap_or("")));
        picked_artists.contains(&artist) || turned_down.get(&artist).copied().unwrap_or(0) < 2
    };
    for list in [&mut new, &mut mine] {
        list.retain(allowed);
        // A refresh brings other songs before it repeats the last ones.
        for c in list.iter_mut() {
            if had.contains(song_key(&c.song).as_str()) {
                c.score *= 0.3;
            }
        }
        list.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.song.url.cmp(&b.song.url))
        });
    }

    let mut per_artist: HashMap<String, usize> = HashMap::new();
    for p in &pinned {
        *per_artist
            .entry(compact(&lead(p.artist.as_deref().unwrap_or(""))))
            .or_default() += 1;
    }
    let room = SIZE.saturating_sub(pinned.len());
    let want_mine = (room * usize::from(m.mix_in) + 50) / 100;
    let mut take =
        |list: &mut std::vec::IntoIter<Candidate>, n: usize, out: &mut Vec<Candidate>| {
            let mut got = 0;
            while got < n {
                let Some(c) = list.next() else { break };
                let artist = compact(&lead(c.song.artist.as_deref().unwrap_or("")));
                let most = if picked_artists.contains(&artist) {
                    PER_PICKED_ARTIST
                } else {
                    PER_ARTIST
                };
                let have = per_artist.entry(artist).or_default();
                if *have < most {
                    *have += 1;
                    got += 1;
                    out.push(c);
                }
            }
        };
    let (mut new, mut mine) = (new.into_iter(), mine.into_iter());
    let (mut from_new, mut from_mine) = (Vec::new(), Vec::new());
    take(&mut mine, want_mine, &mut from_mine);
    take(&mut new, room - from_mine.len(), &mut from_new);
    // Short of new songs: more of the library, unless it's to stay out.
    if m.mix_in > 0 {
        let short = room - from_mine.len() - from_new.len();
        take(&mut mine, short, &mut from_mine);
    }

    // The library's songs spread evenly among the new ones.
    let total = from_new.len() + from_mine.len();
    let share = from_mine.len();
    let (mut new, mut mine) = (from_new.into_iter(), from_mine.into_iter());
    let mut out = Vec::with_capacity(total);
    for i in 0..total {
        let mine_due = (i + 1) * share / total > i * share / total;
        let next = if mine_due {
            mine.next().or_else(|| new.next())
        } else {
            new.next().or_else(|| mine.next())
        };
        if let Some(c) = next {
            out.push((c.song, c.reason));
        }
    }
    Ok(out)
}

/// Swaps the unpinned songs for the chosen ones.
fn write(conn: &mut Connection, mix: i64, chosen: Vec<(Song, String)>) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    // How long a song has been in the mix is what a skip is counted from.
    let since: HashMap<String, i64> = tx
        .prepare("SELECT key, added_at FROM discovery_songs WHERE mix_id = ?1")?
        .query_map([mix], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let pinned: HashSet<i64> = tx
        .prepare(
            "SELECT position FROM discovery_songs WHERE mix_id = ?1 AND pinned = 1 AND removed = 0",
        )?
        .query_map([mix], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    tx.execute(
        "DELETE FROM discovery_songs WHERE mix_id = ?1 AND pinned = 0 AND removed = 0",
        [mix],
    )?;
    let now = store::now();
    let mut position = 0;
    for (s, reason) in chosen {
        while pinned.contains(&position) {
            position += 1;
        }
        let key = song_key(&s);
        tx.execute(
            "INSERT OR IGNORE INTO discovery_songs
                (mix_id, key, position, url, track_id, title, artist, duration, cover_url, reason, added_at,
                 artist_site, artist_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                mix,
                key,
                position,
                Some(&s.url).filter(|u| !u.is_empty()),
                s.track_id,
                s.title,
                s.artist,
                s.duration,
                s.cover_url,
                reason,
                since.get(&key).copied().unwrap_or(now),
                s.artist_page.as_ref().map(|p| &p.site),
                s.artist_page.as_ref().map(|p| &p.id),
            ],
        )?;
        position += 1;
    }
    tx.execute(
        "UPDATE discovery_mixes SET made_at = ?2 WHERE id = ?1",
        params![mix, now],
    )?;
    tx.commit()
}

// ----- Routes ------------------------------------------------------------

async fn list(State(d): State<Discovery>) -> Response {
    if let Err(e) = auto::tend(&d) {
        return db_fail(e);
    }
    let on = auto::on(&d);
    let conn = d.db.conn();
    let all = (|| {
        mixes(&conn, None)?
            .into_iter()
            .filter(|m| on || !m.auto)
            .map(|m| {
                let mut songs = songs(&conn, m.id)?;
                let count = songs.len();
                // A mix around one artist is pictured by their song.
                if let Some(artist) = m.name.strip_suffix(" mix").filter(|_| m.auto) {
                    let artist = compact(artist);
                    // A song with a picture first: a library file may have none.
                    songs.sort_by_key(|s| {
                        let theirs = compact(&lead(s.artist.as_deref().unwrap_or(""))) == artist;
                        (!theirs, s.cover_url.is_none())
                    });
                }
                // Songs off one release share a picture: each is shown once.
                let mut pictures = HashSet::new();
                let covers: Vec<_> = songs
                    .iter()
                    .filter(|s| s.cover_url.is_some() || s.track_id.is_some())
                    .filter(|s| {
                        pictures.insert((&s.cover_url, s.cover_url.is_none().then_some(s.track_id)))
                    })
                    .take(4)
                    .map(|s| json!({"src": s.cover_url, "track_id": s.track_id}))
                    .collect();
                Ok(json!({
                    "id": m.id,
                    "name": m.name,
                    "count": count,
                    "covers": covers,
                    "auto": m.auto,
                }))
            })
            .collect::<rusqlite::Result<Vec<_>>>()
    })();
    match all {
        Ok(mixes) => {
            let filling = mixes.iter().any(|m| {
                m["id"]
                    .as_i64()
                    .is_some_and(|id| d.job(&format!("mix:{id}")).running)
            });
            Json(json!({ "mixes": mixes, "auto": on, "refreshing": filling })).into_response()
        }
        Err(e) => db_fail(e),
    }
}

async fn one(State(d): State<Discovery>, Path(id): Path<i64>) -> Response {
    let job = d.job(&format!("mix:{id}"));
    let found = {
        let conn = d.db.conn();
        mix(&conn, id).and_then(|m| {
            m.map(|m| Ok((m, seeds(&conn, id)?, songs(&conn, id)?)))
                .transpose()
        })
    };
    match found {
        Ok(Some((m, seeds, songs))) => {
            // Never filled, and nothing is at it (the app closed midway).
            let start = m.made_at.is_none() && !job.running && job.error.is_none();
            if start {
                d.start_fill(id);
            }
            Json(json!({
                "id": m.id,
                "name": m.name,
                "mix_in": m.mix_in,
                "made_at": m.made_at,
                "auto": m.auto,
                "seeds": seeds,
                "songs": songs,
                "refreshing": job.running || start,
                "error": job.error,
            }))
            .into_response()
        }
        Ok(None) => error(StatusCode::NOT_FOUND, "no such mix"),
        Err(e) => db_fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SeedBody {
    seed: NewSeed,
}

fn bad_seed() -> Response {
    error(StatusCode::BAD_REQUEST, "expected {seed: {kind, ...}}")
}

async fn create(
    State(d): State<Discovery>,
    body: Result<Json<SeedBody>, JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return bad_seed();
    };
    let made = {
        let conn = d.db.conn();
        let seed = match checked(&conn, b.seed) {
            Ok(s) => s,
            Err(why) => return error(StatusCode::BAD_REQUEST, why),
        };
        let name = name_for(std::slice::from_ref(&seed));
        conn.execute("INSERT INTO discovery_mixes (name) VALUES (?1)", [name])
            .and_then(|_| {
                let id = conn.last_insert_rowid();
                insert_seed(&conn, id, &seed)?;
                Ok(id)
            })
    };
    match made {
        Ok(id) => {
            d.start_fill(id);
            (StatusCode::CREATED, Json(json!({ "id": id }))).into_response()
        }
        Err(e) => db_fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    name: Option<String>,
    mix_in: Option<u8>,
}

fn done(r: rusqlite::Result<usize>) -> Response {
    match r {
        Ok(0) => error(StatusCode::NOT_FOUND, "no such mix or song"),
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => db_fail(e),
    }
}

async fn change(
    State(d): State<Discovery>,
    Path(id): Path<i64>,
    body: Result<Json<Change>, JsonRejection>,
) -> Response {
    let Ok(Json(c)) = body else {
        return error(StatusCode::BAD_REQUEST, "expected {name?, mix_in?}");
    };
    let mix_in = c.mix_in.map(|v| v.min(100));
    let changed = d.db.conn().execute(
        "UPDATE discovery_mixes SET name = COALESCE(?2, name), mix_in = COALESCE(?3, mix_in)
          WHERE id = ?1",
        params![id, text(c.name), mix_in],
    );
    if matches!(changed, Ok(n) if n > 0) && mix_in.is_some() {
        d.start_fill(id);
    }
    done(changed)
}

fn automatic(d: &Discovery, id: i64) -> bool {
    matches!(mix(&d.db.conn(), id), Ok(Some(m)) if m.auto)
}

const MANAGED: &str = "Murmur chooses the picks of this mix; it renews itself each week";

async fn remove(State(d): State<Discovery>, Path(id): Path<i64>) -> Response {
    if automatic(&d, id) {
        return error(StatusCode::BAD_REQUEST, MANAGED);
    }
    done(
        d.db.conn()
            .execute("DELETE FROM discovery_mixes WHERE id = ?1", [id]),
    )
}

async fn add_seed(
    State(d): State<Discovery>,
    Path(id): Path<i64>,
    body: Result<Json<SeedBody>, JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return bad_seed();
    };
    if automatic(&d, id) {
        return error(StatusCode::BAD_REQUEST, MANAGED);
    }
    {
        let conn = d.db.conn();
        let have = match mix(&conn, id).and_then(|m| m.map(|_| seeds(&conn, id)).transpose()) {
            Ok(Some(s)) => s,
            Ok(None) => return error(StatusCode::NOT_FOUND, "no such mix"),
            Err(e) => return db_fail(e),
        };
        if have.len() >= MAX_SEEDS {
            return error(
                StatusCode::BAD_REQUEST,
                "that's as many picks as a mix takes",
            );
        }
        let seed = match checked(&conn, b.seed) {
            Ok(s) => s,
            Err(why) => return error(StatusCode::BAD_REQUEST, why),
        };
        if let Err(e) = insert_seed(&conn, id, &seed) {
            return db_fail(e);
        }
    }
    d.start_fill(id);
    StatusCode::NO_CONTENT.into_response()
}

async fn remove_seed(State(d): State<Discovery>, Path((id, seed)): Path<(i64, i64)>) -> Response {
    if automatic(&d, id) {
        return error(StatusCode::BAD_REQUEST, MANAGED);
    }
    let gone = d.db.conn().execute(
        "DELETE FROM discovery_seeds WHERE mix_id = ?1 AND id = ?2
            AND (SELECT COUNT(*) FROM discovery_seeds WHERE mix_id = ?1) > 1",
        params![id, seed],
    );
    if matches!(gone, Ok(n) if n > 0) {
        d.start_fill(id);
    }
    done(gone)
}

async fn refresh(State(d): State<Discovery>, Path(id): Path<i64>) -> Response {
    let exists =
        d.db.conn()
            .query_row("SELECT 1 FROM discovery_mixes WHERE id = ?1", [id], |_| {
                Ok(())
            })
            .optional();
    match exists {
        Ok(Some(())) => {
            d.start_fill(id);
            StatusCode::ACCEPTED.into_response()
        }
        Ok(None) => error(StatusCode::NOT_FOUND, "no such mix"),
        Err(e) => db_fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Remove {
    key: String,
    removed: bool,
}

async fn remove_song(
    State(d): State<Discovery>,
    Path(id): Path<i64>,
    body: Result<Json<Remove>, JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return error(StatusCode::BAD_REQUEST, "expected {key, removed}");
    };
    done(d.db.conn().execute(
        "UPDATE discovery_songs SET removed = ?3, pinned = 0 WHERE mix_id = ?1 AND key = ?2",
        params![id, b.key, b.removed],
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    key: String,
    pinned: bool,
}

async fn pin_song(
    State(d): State<Discovery>,
    Path(id): Path<i64>,
    body: Result<Json<Pin>, JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return error(StatusCode::BAD_REQUEST, "expected {key, pinned}");
    };
    done(d.db.conn().execute(
        "UPDATE discovery_songs SET pinned = ?3 WHERE mix_id = ?1 AND key = ?2",
        params![id, b.key, b.pinned],
    ))
}
