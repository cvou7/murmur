//! Who the user listens to, worked out from the library and, where those
//! modules have kept any, plays and ratings. Read-only.

use std::collections::{HashMap, HashSet};

use murmur_core::names::{artist_keys, compact};
use rusqlite::Connection;

/// Ratings from here up (tenths) count an artist as one the user likes.
const LIKED: i64 = 70;

/// An artist the user has or plays.
#[derive(Debug, Clone, Default)]
pub struct Liked {
    /// As written most often.
    pub name: String,
    pub score: f64,
    /// Songs of theirs in the library.
    pub songs: u32,
    pub plays: u32,
    /// Where most of their songs are from: `youtube` or `soundcloud`.
    pub site: &'static str,
    /// One of those songs' links, to tell them from namesakes.
    pub url: Option<String>,
}

#[derive(Debug, Default)]
pub struct Taste {
    /// Most listened to first.
    pub artists: Vec<Liked>,
    /// Every artist in the library or played, credited any way at all.
    pub known: HashSet<String>,
}

/// The first artist an artist line names. Only used to look them up, and the
/// site's page must carry the same name, so a wrong cut finds nothing.
pub fn lead(artist: &str) -> String {
    let lower = artist.to_ascii_lowercase();
    let end = [
        ",",
        ";",
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        " featuring ",
        " x ",
        " × ",
    ]
    .iter()
    .filter_map(|sep| lower.find(sep))
    .min()
    .unwrap_or(artist.len());
    let name = artist[..end].trim();
    name.strip_suffix(" - Topic")
        .unwrap_or(name)
        .trim()
        .to_string()
}

fn has_table(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |r| r.get(0),
    )
    .unwrap_or(false)
}

#[derive(Default)]
struct Tally {
    spellings: HashMap<String, u32>,
    score: f64,
    songs: u32,
    plays: u32,
    soundcloud: u32,
    youtube: u32,
    soundcloud_url: Option<String>,
    youtube_url: Option<String>,
}

#[derive(Default)]
struct Tallies {
    by_key: HashMap<String, Tally>,
    known: HashSet<String>,
}

impl Tallies {
    fn of(&mut self, artist: &str) -> Option<&mut Tally> {
        self.known.extend(artist_keys(artist));
        let name = lead(artist);
        let key = compact(&name);
        if key.is_empty() || ["variousartists", "unknown", "unknownartist"].contains(&&*key) {
            return None;
        }
        self.known.insert(key.clone());
        let t = self.by_key.entry(key).or_default();
        *t.spellings.entry(name).or_default() += 1;
        Some(t)
    }
}

pub fn read(conn: &Connection) -> rusqlite::Result<Taste> {
    let mut t = Tallies::default();

    let mut st = conn.prepare(
        "SELECT artist, source_url FROM tracks
          WHERE hidden = 0 AND artist IS NOT NULL ORDER BY id",
    )?;
    let rows = st.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
    })?;
    for row in rows {
        let (artist, url) = row?;
        let Some(a) = t.of(&artist) else { continue };
        a.songs += 1;
        a.score += 1.0;
        match url {
            Some(u) if u.contains("soundcloud.com") => {
                a.soundcloud += 1;
                a.soundcloud_url = Some(u);
            }
            Some(u) => {
                a.youtube += 1;
                a.youtube_url = Some(u);
            }
            None => {}
        }
    }

    // Plays in the last half year say more about today than older ones.
    if has_table(conn, "playback_plays") {
        let mut st = conn.prepare(
            "SELECT artist, COUNT(*),
                    SUM(played_at >= strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-180 days'))
               FROM playback_plays
              WHERE kind = 'play' AND artist IS NOT NULL GROUP BY artist",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, u32>(1)?,
                r.get::<_, u32>(2)?,
            ))
        })?;
        for row in rows {
            let (artist, all, recent) = row?;
            let Some(a) = t.of(&artist) else { continue };
            a.plays += all;
            a.score += f64::from(recent) * 1.0 + f64::from(all - recent) * 0.25;
        }
    }
    if has_table(conn, "playback_imported_plays") {
        let mut st =
            conn.prepare("SELECT artist, COUNT(*) FROM playback_imported_plays GROUP BY artist")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))?;
        for row in rows {
            let (artist, n) = row?;
            let Some(a) = t.of(&artist) else { continue };
            a.plays += n;
            a.score += f64::from(n) * 0.1;
        }
    }
    if has_table(conn, "ratings") {
        let mut st = conn.prepare(
            "SELECT t.artist FROM ratings r JOIN tracks t ON t.id = r.track_id
              WHERE r.rating >= ?1 AND t.artist IS NOT NULL",
        )?;
        let rows = st.query_map([LIKED], |r| r.get::<_, String>(0))?;
        for artist in rows {
            if let Some(a) = t.of(&artist?) {
                a.score += 3.0;
            }
        }
    }

    let mut artists: Vec<Liked> = t
        .by_key
        .into_values()
        .filter_map(|a| {
            let name = a
                .spellings
                .into_iter()
                .max_by(|x, y| x.1.cmp(&y.1).then_with(|| y.0.cmp(&x.0)))?
                .0;
            let (site, url) = if a.soundcloud > a.youtube {
                ("soundcloud", a.soundcloud_url)
            } else {
                ("youtube", a.youtube_url)
            };
            Some(Liked {
                name,
                score: a.score,
                songs: a.songs,
                plays: a.plays,
                site,
                url,
            })
        })
        .collect();
    artists.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(Taste {
        artists,
        known: t.known,
    })
}
