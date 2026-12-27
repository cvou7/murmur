//! Another copy of a song YouTube won't give without signing in.
//!
//! YouTube asks for a signed-in account before it plays an age-restricted
//! video. Murmur doesn't sign in. It looks for the same song where that isn't
//! asked: YouTube Music's song first, then SoundCloud. Only an exact match is
//! used ([`crate::same_song`]: title, artist and length), never a near one.
//!
//! The song stays what it was: its link, plays, rating and playlists. Only
//! the audio comes from the copy, and which copy is remembered here.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use crate::db::{Database, Migration};
use crate::module::BoxFuture;
use crate::names::{bracket_groups, fold, strip_video_words, tidy};
use crate::same_song::{judge, Found, Wanted};
use crate::source_url::{self, Site};
use crate::ytmusic;

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "other copies of age-restricted songs",
    sql: "CREATE TABLE other_copies (
              url      TEXT PRIMARY KEY,
              copy_url TEXT NOT NULL
          );",
}];

/// What's said when there is no copy to use.
pub const NO_COPY: &str =
    "This song is age-restricted on YouTube, and Murmur found no exact copy of it elsewhere.";

/// How long "no copy" is believed, so retries don't search the sites again.
const NONE_FOR: Duration = Duration::from_secs(10 * 60);
const SEARCH_TIMEOUT: Duration = Duration::from_secs(30);
const SOUNDCLOUD_RESULTS: usize = 10;
const QUERY_MAX: usize = 200;

/// Whether an error says YouTube wants to know the listener's age. Its
/// message starts like the bot check's ("Sign in to confirm…"), so this is
/// asked first.
pub fn is_age_restricted(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    ["confirm your age", "age-restricted", "age restricted"]
        .iter()
        .any(|s| e.contains(s))
}

/// Where a copy is, by the name shown to the user.
pub fn place(copy_url: &str) -> &'static str {
    match source_url::clean(copy_url).map(|c| c.site) {
        Ok(Site::Soundcloud) => "SoundCloud",
        _ => "YouTube Music",
    }
}

/// The copy used for this link, if one was needed before.
pub fn copy_of(conn: &Connection, url: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT copy_url FROM other_copies WHERE url = ?1",
        [url],
        |r| r.get(0),
    )
    .optional()
}

pub fn remember(conn: &Connection, url: &str, copy_url: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO other_copies (url, copy_url) VALUES (?1, ?2)",
        params![url, copy_url],
    )?;
    Ok(())
}

pub fn forget(conn: &Connection, url: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM other_copies WHERE url = ?1", [url])?;
    Ok(())
}

/// A copy that fits, not yet known to open.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// Cleaned by [`source_url::clean`].
    pub url: String,
    /// The names it was matched by.
    pub wanted: Wanted,
}

/// The sites asked. Tests answer from their own.
pub trait Sites: Send + Sync {
    /// YouTube Music's player answer for one video.
    fn player(&self, video_id: String) -> BoxFuture<'_, anyhow::Result<Value>>;
    /// YouTube Music's Songs search.
    fn songs(&self, query: String) -> BoxFuture<'_, anyhow::Result<Value>>;
    /// yt-dlp's flat SoundCloud search.
    fn soundcloud(&self, yt_dlp: PathBuf, query: String) -> BoxFuture<'_, anyhow::Result<Value>>;
}

struct Live;

impl Sites for Live {
    fn player(&self, video_id: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move { ytmusic::Site::player(&ytmusic::Live::new()?, video_id).await })
    }

    fn songs(&self, query: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move {
            ytmusic::Site::search(&ytmusic::Live::new()?, query, Some(ytmusic::SONGS)).await
        })
    }

    fn soundcloud(&self, yt_dlp: PathBuf, query: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move { run_search(&yt_dlp, soundcloud_args(&query)).await })
    }
}

/// The query only ever appears inside the search term after `--`.
fn soundcloud_args(query: &str) -> Vec<OsString> {
    let mut a: Vec<OsString> = [
        "--ignore-config",
        "--no-colors",
        "--no-warnings",
        "--encoding",
        "utf-8",
        "--flat-playlist",
        "--dump-single-json",
        "--",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    a.push(format!("scsearch{SOUNDCLOUD_RESULTS}:{query}").into());
    a
}

async fn run_search(yt_dlp: &Path, args: Vec<OsString>) -> anyhow::Result<Value> {
    let mut cmd = tokio::process::Command::new(yt_dlp);
    cmd.args(args)
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    crate::process::hide_window(&mut cmd);
    let out = tokio::time::timeout(SEARCH_TIMEOUT, cmd.output()).await??;
    if !out.status.success() {
        anyhow::bail!("the SoundCloud search failed");
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}

/// Looks for copies.
#[derive(Clone)]
pub struct OtherCopies {
    db: Arc<Database>,
    sites: Arc<dyn Sites>,
    none: Arc<Mutex<HashMap<String, Instant>>>,
}

impl OtherCopies {
    pub fn new(db: Arc<Database>) -> OtherCopies {
        Self::with_sites(db, Arc::new(Live))
    }

    pub fn with_sites(db: Arc<Database>, sites: Arc<dyn Sites>) -> OtherCopies {
        OtherCopies {
            db,
            sites,
            none: Arc::default(),
        }
    }

    pub fn copy_of(&self, url: &str) -> Option<String> {
        copy_of(&self.db.conn(), url).ok().flatten()
    }

    /// Keeps the copy that opened.
    pub fn remember(&self, url: &str, copy_url: &str) {
        if let Err(e) = remember(&self.db.conn(), url, copy_url) {
            tracing::warn!("couldn't remember the other copy: {e}");
        }
    }

    pub fn forget(&self, url: &str) {
        if let Err(e) = forget(&self.db.conn(), url) {
            tracing::warn!("couldn't forget the other copy: {e}");
        }
    }

    /// The song's names as the library has them.
    fn saved(&self, url: &str, id: &str) -> Option<Wanted> {
        let t = crate::tracks::find_song(&self.db.conn(), "youtube", Some(id), Some(url))
            .ok()
            .flatten()?;
        Some(Wanted {
            title: t.title,
            artists: vec![t.artist?],
            duration: Some(t.duration?),
        })
    }

    /// The song's names as YouTube Music's player says them (it does even
    /// for restricted videos).
    async fn played(&self, id: &str) -> anyhow::Result<Option<Wanted>> {
        let answer = self.sites.player(id.to_string()).await?;
        Ok(ytmusic::read_player(&answer, id)
            .filter(|p| !p.artists.is_empty() && p.duration.is_some())
            .map(|p| Wanted {
                title: p.title,
                artists: p.artists,
                duration: p.duration,
            }))
    }

    /// The copies of the song at a cleaned YouTube link that fit exactly,
    /// best first. The library's names are tried first, then YouTube
    /// Music's: a song can be saved under its uploader's name. Without a
    /// title, an artist and a length nothing can be matched exactly.
    /// `Ok` and empty when there is none; `Err` when a site couldn't be
    /// asked, so it isn't known.
    pub async fn candidates(&self, url: &str, yt_dlp: &Path) -> anyhow::Result<Vec<Candidate>> {
        if self.known_none(url) {
            return Ok(Vec::new());
        }
        let Some(id) = source_url::clean(url)
            .ok()
            .filter(|c| c.site.source() == "youtube")
            .and_then(|c| c.source_id)
        else {
            return Ok(Vec::new());
        };
        let mut failed = None;
        if let Some(wanted) = self.saved(url, &id) {
            match self.search(&id, &wanted, yt_dlp).await {
                Ok(found) if !found.is_empty() => return Ok(found),
                Ok(_) => {}
                Err(e) => failed = Some(e),
            }
        }
        if let Some(wanted) = self.played(&id).await? {
            let found = self.search(&id, &wanted, yt_dlp).await?;
            if !found.is_empty() {
                return Ok(found);
            }
        }
        if let Some(e) = failed {
            return Err(e);
        }
        self.nothing_for(url);
        Ok(Vec::new())
    }

    /// Both sites, for one set of names.
    async fn search(
        &self,
        own: &str,
        wanted: &Wanted,
        yt_dlp: &Path,
    ) -> anyhow::Result<Vec<Candidate>> {
        let wanted = &Wanted {
            title: song_title(&wanted.title),
            ..wanted.clone()
        };
        let query = query(wanted);
        let songs = self.sites.songs(query.clone()).await;
        let soundcloud = self.sites.soundcloud(yt_dlp.to_path_buf(), query).await;
        let mut out = Vec::new();
        if let Ok(v) = &songs {
            out.extend(fitting(wanted, youtube_songs(v, Some(own))));
        }
        if let Ok(v) = &soundcloud {
            out.extend(fitting(wanted, soundcloud_songs(v)));
        }
        if out.is_empty() {
            songs?;
            soundcloud?;
        }
        Ok(out)
    }

    /// No copy of this one opened.
    pub fn nothing_for(&self, url: &str) {
        let mut none = self.none.lock().unwrap_or_else(PoisonError::into_inner);
        none.retain(|_, at| at.elapsed() < NONE_FOR);
        none.insert(url.to_string(), Instant::now());
    }

    pub fn known_none(&self, url: &str) -> bool {
        let none = self.none.lock().unwrap_or_else(PoisonError::into_inner);
        none.get(url).is_some_and(|at| at.elapsed() < NONE_FOR)
    }
}

/// Words an age-restricted upload adds that say nothing about which song or
/// version it is.
const UNCUT_WORDS: &[&str] = &["uncensored", "explicit", "uncut", "nsfw", "18"];

/// The title without "(Official Uncensored Video)" and the like, which the
/// song elsewhere doesn't carry.
fn song_title(title: &str) -> String {
    let uncut = |part: &str| {
        let part = fold(part);
        let words: Vec<&str> = part.split_whitespace().collect();
        words.iter().any(|w| UNCUT_WORDS.contains(w))
            && words.iter().all(|w| {
                UNCUT_WORDS.contains(w)
                    || ["official", "music", "video", "version", "audio"].contains(w)
            })
    };
    let mut t = title.to_string();
    for (inner, whole) in bracket_groups(title) {
        if uncut(inner) {
            t = t.replacen(whole, " ", 1);
        }
    }
    if let Some((left, right)) = t.rsplit_once(" - ") {
        if uncut(right) {
            t = left.to_string();
        }
    }
    strip_video_words(&t)
}

fn query(w: &Wanted) -> String {
    let text = format!("{} {}", w.artists.join(" "), w.title);
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    tidy(&text).chars().take(QUERY_MAX).collect()
}

/// The results that are this song, closest length first; the sites' order
/// breaks ties.
fn fitting(w: &Wanted, mut results: Vec<(Found, String)>) -> Vec<Candidate> {
    let mut out = Vec::new();
    while !results.is_empty() {
        let found: Vec<Found> = results.iter().map(|r| r.0.clone()).collect();
        let Some(i) = judge(w, &found).exact else {
            break;
        };
        out.push(Candidate {
            url: results.remove(i).1,
            wanted: w.clone(),
        });
    }
    out
}

/// The songs of a YouTube Music Songs search, explicit ones first: a clean
/// edit can share a title and a length with the song it was cut from.
fn youtube_songs(v: &Value, own: Option<&str>) -> Vec<(Found, String)> {
    let mut rows = Vec::new();
    ytmusic::find(v, "musicResponsiveListItemRenderer", &mut rows);
    let column = |row: &Value, i: usize| -> Vec<Value> {
        ytmusic::runs(
            row.get("flexColumns")
                .and_then(|c| c.get(i))
                .and_then(|c| c.get("musicResponsiveListItemFlexColumnRenderer"))
                .and_then(|c| c.get("text")),
        )
        .to_vec()
    };
    let mut out: Vec<(bool, Found, String)> = rows
        .into_iter()
        .filter_map(|row| {
            let id = row
                .get("playlistItemData")?
                .get("videoId")?
                .as_str()
                .filter(|i| ytmusic::id_ok(i) && Some(*i) != own)?;
            let title = tidy(&column(row, 0).iter().map(ytmusic::text).collect::<String>());
            let (artists, _, duration) = ytmusic::line(&column(row, 1));
            let explicit = row
                .get("badges")
                .is_some_and(|b| b.to_string().contains("MUSIC_EXPLICIT_BADGE"));
            let url = source_url::clean(&ytmusic::link(id)).ok()?.url;
            let found = Found {
                title,
                artist: Some(artists.join(", ")),
                duration,
            };
            Some((explicit, found, url))
        })
        .collect();
    out.sort_by_key(|r| !r.0);
    out.into_iter().map(|(_, f, u)| (f, u)).collect()
}

fn soundcloud_songs(v: &Value) -> Vec<(Found, String)> {
    v.get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let s = |k: &str| {
                e.get(k)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            };
            let url = source_url::clean(s("webpage_url")?).ok()?.url;
            let artist = e
                .get("artists")
                .and_then(|a| a.get(0))
                .and_then(Value::as_str)
                .or_else(|| s("uploader"))
                .map(str::to_string);
            let found = Found {
                title: s("title")?.to_string(),
                artist,
                duration: e.get("duration").and_then(Value::as_f64),
            };
            Some((found, url))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_age_question_is_told_from_the_bot_check() {
        assert!(is_age_restricted(
            "ERROR: [youtube] x: Sign in to confirm your age. This video may be inappropriate for some users."
        ));
        assert!(is_age_restricted(NO_COPY));
        assert!(!is_age_restricted(
            "ERROR: [youtube] x: Sign in to confirm you're not a bot"
        ));
    }

    #[test]
    fn the_query_stays_inside_the_search_term() {
        let a = soundcloud_args("--exec calc.exe");
        assert_eq!(a[a.len() - 2], "--");
        assert_eq!(a[a.len() - 1], "scsearch10:--exec calc.exe");
    }

    #[test]
    fn an_uncensored_upload_is_looked_for_by_the_songs_name() {
        for title in [
            "Song (Official Uncensored Video)",
            "Song [Explicit]",
            "Song (Official Music Video) - Uncensored",
        ] {
            assert_eq!(song_title(title), "Song", "{title}");
        }
        assert_eq!(song_title("Song (Sped Up)"), "Song (Sped Up)");
        assert_eq!(song_title("Song (Explicit Remix)"), "Song (Explicit Remix)");
    }

    #[test]
    fn only_exact_soundcloud_results_fit() {
        let w = Wanted {
            title: "Song".into(),
            artists: vec!["Artist".into()],
            duration: Some(100.0),
        };
        let entry = |title: &str, by: &str, d: f64, path: &str| {
            json!({ "title": title, "uploader": by, "duration": d,
                    "webpage_url": format!("https://soundcloud.com/a/{path}") })
        };
        let v = json!({ "entries": [
            entry("Song (Sped Up)", "Artist", 100.0, "sped"),
            entry("Song", "Someone", 100.0, "other"),
            entry("Song", "Artist", 30.0, "preview"),
            entry("Artist - Song", "Artist", 101.5, "later"),
            entry("Song", "Artist", 100.2, "closest"),
        ]});
        let urls: Vec<String> = fitting(&w, soundcloud_songs(&v))
            .into_iter()
            .map(|c| c.url)
            .collect();
        assert_eq!(
            urls,
            [
                "https://soundcloud.com/a/closest",
                "https://soundcloud.com/a/later"
            ]
        );
    }
}
