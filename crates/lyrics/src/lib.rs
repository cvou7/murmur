//! Lyrics module.
//!
//! A song's lyrics come from, in order: the file itself (tags or an `.lrc`
//! file next to it), YouTube Music's lyrics for the song's own video,
//! LRCLIB, and NetEase Cloud Music. A song with no video of its own can also get YouTube Music's
//! lyrics of the exact same song, found through search: the UI searches with
//! the search module and hands the results over (modules never call each
//! other). Synced lyrics win over plain ones. Anything found by name is only
//! used when it's the same song by the core's exact rule; otherwise nothing
//! is shown. A NetEase result that's close but not exact is offered as a
//! possible match, used only when the user picks it.
//!
//! The user can add their own lyrics to any song, streaming ones too
//! ([`own`]): those win over everything else, and no lookup changes them.
//!
//! What's found is cached, and library songs are looked up slowly in the
//! background (a setting) so lyric search can find them. Files are only read.
//! Depends only on `murmur-core`.

pub mod autotime;
pub mod local;
pub mod lrc;
pub mod lrclib;
pub mod netease;
pub mod own;
pub mod romanize;
mod routes;
pub mod search;
pub mod store;
pub mod translate;
pub mod ytm;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::names::MatchKey;
use murmur_core::{settings, source_url, tracks, CoreContext, Database, Module};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::store::{Entry, Found};

pub const NAME: &str = "lyrics";
const BACKGROUND_KEY: &str = "lyrics.background";
const KARAOKE_KEY: &str = "lyrics.karaoke";
const ROMANIZE_KEY: &str = "lyrics.romanize";
const TRANSLATE_KEY: &str = "lyrics.translate";
/// Marks a lookup that asked every site and kept each version:
/// older ones are asked once more when the song plays.
const ALL_SITES: &str = "all_sites";
/// A kept entry looked up since "instrumental" stopped beating words.
const WORDS_FIRST: &str = "words_first";
/// "Nothing found" is looked up again after this many days when a song plays.
pub const RETRY_DAYS: f64 = 7.0;
/// The background lookup asks again for songs with nothing after this long.
pub const BACKGROUND_RETRY_DAYS: f64 = 30.0;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct LyricsSettings {
    /// Look up library songs in the background, so lyric search finds them.
    #[serde(default = "yes")]
    pub background: bool,
    /// Show word-timed lyrics word by word (karaoke); off shows them line
    /// by line like any synced lyrics (karaoke can be too much;
    /// off by default, line by line reads better).
    #[serde(default)]
    pub karaoke: bool,
    /// Latin letters under Japanese, Russian, Korean and Chinese lines
    /// (off by default).
    #[serde(default)]
    pub romanize: bool,
    /// English under lines in another language (off by default).
    #[serde(default)]
    pub translate: bool,
}

fn yes() -> bool {
    true
}

#[derive(Clone)]
pub struct Lyrics {
    pub(crate) db: Arc<Database>,
    pub(crate) lrclib: lrclib::Client,
    pub(crate) ytm: ytm::Client,
    pub(crate) netease: netease::Client,
    /// Timing lyrics automatically, when asked.
    pub(crate) autotime: autotime::AutoTiming,
    /// The translation models on this PC.
    pub(crate) models: translate::Models,
    /// Wakes the background lookup (setting turned on, library changed).
    wake: Arc<Notify>,
    /// Pause between background lookups.
    gap: Duration,
}

/// The song to find lyrics for, as the UI sends it.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SongRef {
    pub track_id: Option<i64>,
    pub url: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub duration: Option<f64>,
}

/// A song resolved against the library: its key, names, file and video.
#[derive(Debug, Clone)]
pub(crate) struct Song {
    pub key: String,
    pub track_id: Option<i64>,
    pub url: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    pub file: Option<PathBuf>,
    pub video_id: Option<String>,
}

impl Song {
    fn entry(&self, found: Option<Found>, tried: &[&str]) -> Entry {
        Entry {
            key: self.key.clone(),
            track_id: self.track_id,
            url: self.url.clone(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            duration: self.duration,
            found,
            tried: tried.iter().map(|s| s.to_string()).collect(),
            possible: None,
            others: None,
            age_days: 0.0,
        }
    }

    fn lrclib(&self) -> lrclib::Song {
        lrclib::Song {
            title: romanize::without_reading(&self.title).to_string(),
            artist: self.artist.clone(),
            duration: self.duration,
        }
    }
}

/// What a lookup answers.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Answer {
    /// `found` or `none`.
    pub state: &'static str,
    pub lyrics: Option<Found>,
    /// Nothing yet, and the song has no video of its own: the UI may search
    /// YouTube Music for it and send the results.
    pub want_search: bool,
    /// Nothing found, but NetEase has close results: the user may say one
    /// is this song. Never used on its own.
    pub possible: Vec<netease::Possible>,
    /// Every version the sites had, the shown one marked: the user can
    /// switch between them. Empty when there's nothing to switch to.
    pub sources: Vec<SourceInfo>,
    /// The shown lyrics in Latin letters, when they're written in another
    /// script.
    pub romanized: Option<romanize::Romanized>,
    /// The shown lyrics can be had in English.
    pub translation: Option<translate::Offer>,
}

/// One site's version of a song's lyrics, as the source menu lists it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SourceInfo {
    pub source: String,
    /// `word` (karaoke), `line` (synced) or `plain`.
    pub kind: &'static str,
    pub note: Option<String>,
    pub current: bool,
}

/// The sites' order for lyrics: the song's own file, its own video, then
/// the name-matched sites.
fn site_rank(source: &str) -> usize {
    ["file", "lrc_file", "youtube_music", "lrclib", "netease"]
        .iter()
        .position(|s| *s == source)
        .unwrap_or(9)
}

/// The lines as shown: the synced ones, or the plain text's.
fn shown_lines(f: &Found) -> Vec<&str> {
    match &f.lyrics.synced {
        Some(l) => l.iter().map(|l| l.text.as_str()).collect(),
        None => f.lyrics.plain.split('\n').collect(),
    }
}

/// Lines translated at once.
const TRANSLATE_AT_ONCE: usize = 4;

/// A song's machine translation, or what's missing for one.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Translated {
    /// `ready` or `needs_model`.
    pub state: &'static str,
    /// One per shown line, empty where there's nothing to translate.
    pub lines: Vec<String>,
    pub model: translate::ModelInfo,
}

/// Every version found for a song, on the sites and in its file.
fn versions(e: Option<&Entry>) -> Vec<&Found> {
    e.into_iter()
        .flat_map(|e| e.found.iter().chain(e.others.iter().flatten()))
        .collect()
}

fn kind_of(f: &Found) -> &'static str {
    if has_words(f) {
        "word"
    } else if f.lyrics.synced.is_some() {
        "line"
    } else {
        "plain"
    }
}

#[derive(Debug)]
pub enum LookupError {
    NotFound(String),
    Invalid(String),
    /// The database failed, or every site did.
    Db(String),
}

impl std::fmt::Display for LookupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LookupError::NotFound(m) | LookupError::Invalid(m) | LookupError::Db(m) => {
                f.write_str(m)
            }
        }
    }
}

impl std::error::Error for LookupError {}

impl From<rusqlite::Error> for LookupError {
    fn from(e: rusqlite::Error) -> Self {
        LookupError::Db(e.to_string())
    }
}

/// Most songs one online lyric search looks up.
pub const MAX_ONLINE: usize = 10;
/// Lookups at once during an online lyric search.
const ONLINE_AT_ONCE: usize = 3;

/// A song a site's search offered for some lyric words.
#[derive(Debug, Clone, Deserialize)]
pub struct OnlineSong {
    pub url: String,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    pub cover_url: Option<String>,
}

/// A YouTube Music search result, as the UI hands it over.
#[derive(Debug, Clone, Deserialize)]
pub struct Candidate {
    pub url: String,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
}

/// What a lookup found: the version shown, the sites' other versions (to
/// switch to), and close results to offer when there's nothing.
#[derive(Default)]
struct Looked {
    best: Option<Found>,
    others: Vec<Found>,
    possible: Vec<netease::Possible>,
}

/// Which version to show: word-timed (karaoke) lyrics first (
/// karaoke wins wherever a site has it), then the first synced one, then the
/// first plain one, in the sites' order. "Instrumental" only when no site has
/// words: one wrong mark mustn't hide them.
fn best_of(all: &[Found]) -> Option<usize> {
    all.iter()
        .position(has_words)
        .or_else(|| all.iter().position(|f| f.lyrics.synced.is_some()))
        .or_else(|| all.iter().position(|f| !f.lyrics.instrumental))
        .or(if all.is_empty() { None } else { Some(0) })
}

/// Lyrics timed word by word (karaoke-style).
fn has_words(f: &Found) -> bool {
    f.lyrics
        .synced
        .as_ref()
        .is_some_and(|l| l.iter().any(|x| x.words.is_some()))
}

impl Lyrics {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<Lyrics> {
        let l = Self::start_with(
            ctx.db.clone(),
            lrclib::DEFAULT_BASE,
            ytm::DEFAULT_BASE,
            netease::DEFAULT_BASE,
            Duration::from_secs(2),
        )?
        .with_models(translate::Models::new(
            Some(ctx.config.data_dir.join("translation-models")),
            translate::DEFAULT_BASE,
        ))
        .with_autotime(autotime::AutoTiming::new(
            autotime::Files::new(
                Some(ctx.config.data_dir.join("auto-timing")),
                autotime::catalog(),
            ),
            Some(ctx.tools.clone()),
        ));
        l.spawn_background();
        Ok(l)
    }

    /// Tests point the sites at stand-ins and start no background work.
    pub fn start_with(
        db: Arc<Database>,
        lrclib_base: &str,
        ytm_base: &str,
        netease_base: &str,
        gap: Duration,
    ) -> anyhow::Result<Lyrics> {
        db.migrate(NAME, store::MIGRATIONS)?;
        Ok(Lyrics {
            db,
            lrclib: lrclib::Client::new(lrclib_base),
            ytm: ytm::Client::new(ytm_base),
            netease: netease::Client::new(netease_base),
            models: translate::Models::new(None, translate::DEFAULT_BASE),
            autotime: autotime::AutoTiming::none(),
            wake: Arc::new(Notify::new()),
            gap,
        })
    }

    /// Where translation models are kept and downloaded from.
    pub fn with_models(mut self, models: translate::Models) -> Lyrics {
        self.models = models;
        self
    }

    pub fn with_autotime(mut self, autotime: autotime::AutoTiming) -> Lyrics {
        self.autotime = autotime;
        self
    }

    pub fn autotime(&self) -> &autotime::AutoTiming {
        &self.autotime
    }

    pub fn autotime_status(&self, r: &SongRef) -> Result<autotime::Status, LookupError> {
        Ok(self.autotime.status(&self.resolve(r)?.key))
    }

    /// Times these lines against the song's file, in the background.
    pub fn autotime_start(
        &self,
        r: &SongRef,
        lines: Vec<String>,
    ) -> Result<autotime::Status, LookupError> {
        let song = self.resolve(r)?;
        let file = song.file.clone().ok_or_else(|| {
            LookupError::Invalid("download the song first: it needs the file".into())
        })?;
        let checked = lines
            .iter()
            .map(|text| own::OwnLine {
                text: text.clone(),
                time: None,
            })
            .collect();
        own::checked(checked).map_err(LookupError::Invalid)?;
        let about = autotime::About {
            track_id: song.track_id,
            title: song.title.clone(),
            artist: song.artist.clone(),
            duration: song.duration,
        };
        self.autotime
            .start(song.key.clone(), about, file, lines)
            .map_err(LookupError::Invalid)?;
        Ok(self.autotime.status(&song.key))
    }

    pub fn autotime_current(&self) -> Option<autotime::Current> {
        self.autotime.current()
    }

    pub fn autotime_stop(&self, r: &SongRef) -> Result<autotime::Status, LookupError> {
        let song = self.resolve(r)?;
        self.autotime.stop(&song.key);
        Ok(self.autotime.status(&song.key))
    }

    pub fn models(&self) -> &translate::Models {
        &self.models
    }

    pub fn settings(&self) -> rusqlite::Result<LyricsSettings> {
        let conn = self.db.conn();
        let background = settings::get(&conn, BACKGROUND_KEY)?.unwrap_or(true);
        let karaoke = settings::get(&conn, KARAOKE_KEY)?.unwrap_or(false);
        let romanize = settings::get(&conn, ROMANIZE_KEY)?.unwrap_or(false);
        Ok(LyricsSettings {
            background,
            karaoke,
            romanize,
            translate: settings::get(&conn, TRANSLATE_KEY)?.unwrap_or(false),
        })
    }

    pub fn set_settings(&self, s: LyricsSettings) -> rusqlite::Result<()> {
        settings::set(&self.db.conn(), BACKGROUND_KEY, &s.background)?;
        settings::set(&self.db.conn(), KARAOKE_KEY, &s.karaoke)?;
        settings::set(&self.db.conn(), ROMANIZE_KEY, &s.romanize)?;
        settings::set(&self.db.conn(), TRANSLATE_KEY, &s.translate)?;
        if s.background {
            self.wake.notify_one();
        }
        Ok(())
    }

    /// Finds the song in the library (by id, or by its link).
    pub(crate) fn resolve(&self, r: &SongRef) -> Result<Song, LookupError> {
        let conn = self.db.conn();
        let track = match (r.track_id, &r.url) {
            (Some(id), _) => Some(
                tracks::get(&conn, id)?
                    .ok_or_else(|| LookupError::NotFound(format!("no song {id} in the library")))?,
            ),
            (None, Some(u)) => {
                let clean =
                    source_url::clean(u).map_err(|e| LookupError::Invalid(e.to_string()))?;
                match tracks::find_by_source_url(&conn, &clean.url)? {
                    Some(t) => Some(t),
                    None => {
                        let title = r
                            .title
                            .as_deref()
                            .map(str::trim)
                            .filter(|t| !t.is_empty())
                            .ok_or_else(|| {
                                LookupError::Invalid("a stream needs its title".into())
                            })?;
                        let video_id = (clean.site.source() == "youtube")
                            .then(|| clean.source_id.clone())
                            .flatten();
                        return Ok(Song {
                            key: format!("u:{}", clean.url),
                            track_id: None,
                            url: Some(clean.url),
                            title: title.to_string(),
                            artist: r.artist.clone().filter(|a| !a.trim().is_empty()),
                            duration: r.duration.filter(|d| d.is_finite() && *d > 0.0),
                            file: None,
                            video_id,
                        });
                    }
                }
            }
            (None, None) => {
                return Err(LookupError::Invalid("expected a track_id or a url".into()))
            }
        };
        let t = track.expect("set above");
        let mut video_id = (t.source == "youtube")
            .then(|| t.source_id.clone())
            .flatten();
        if video_id.is_none() {
            video_id = conn
                .query_row(
                    "SELECT source_id FROM track_links WHERE track_id = ?1 AND source = 'youtube' LIMIT 1",
                    [t.id],
                    |r| r.get(0),
                )
                .ok();
        }
        Ok(Song {
            key: format!("t:{}", t.id),
            track_id: Some(t.id),
            url: t.source_url.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            duration: t
                .duration
                .or(r.duration)
                .filter(|d| d.is_finite() && *d > 0.0),
            file: t.file_path.as_ref().map(PathBuf::from),
            video_id: video_id.filter(|v| ytm::is_video_id(v)),
        })
    }

    /// What to show for the song: the user's own lyrics when they have some
    /// (unless they switched to another version), else what was found. Every
    /// lookup answers through here.
    fn answer(&self, song: &Song, e: Option<Entry>) -> Answer {
        let mut a = self.answer_lyrics(song, e);
        a.romanized = a.lyrics.as_ref().and_then(|f| self.romanized(f));
        a.translation = a.lyrics.as_ref().and_then(|f| {
            let times: Option<Vec<f64>> = f
                .lyrics
                .synced
                .as_ref()
                .map(|l| l.iter().map(|l| l.time).collect());
            let on = self.settings().is_ok_and(|s| s.translate);
            translate::offer(&shown_lines(f), times.as_deref(), on)
        });
        a
    }

    /// Line by line: the synced lines, or the plain text's.
    fn romanized(&self, f: &Found) -> Option<romanize::Romanized> {
        let write = self.settings().is_ok_and(|s| s.romanize);
        romanize::romanize(&shown_lines(f), write)
    }

    fn answer_lyrics(&self, song: &Song, e: Option<Entry>) -> Answer {
        let Some(own) = self.own(song) else {
            return self.answer_found(song, e);
        };
        let edited = own
            .edited
            .unwrap_or_else(|| own::shares_lines(&own.lines, &versions(e.as_ref())));
        let mine = own.found(edited);
        let found = self.answer_found(song, e);
        // Switched away, but the other version isn't there any more: theirs shows.
        let current = own.shown || found.lyrics.is_none();
        let info = |f: &Found, current| SourceInfo {
            source: f.source.clone(),
            kind: kind_of(f),
            note: f.note.clone(),
            current,
        };
        let mut sources = found.sources;
        if let (true, Some(f)) = (sources.is_empty(), &found.lyrics) {
            sources.push(info(f, true));
        }
        if current {
            sources.iter_mut().for_each(|s| s.current = false);
        }
        sources.insert(0, info(&mine, current));
        if sources.len() < 2 {
            sources.clear();
        }
        Answer {
            state: "found",
            lyrics: if current { Some(mine) } else { found.lyrics },
            want_search: false,
            possible: Vec::new(),
            sources,
            romanized: None,
            translation: None,
        }
    }

    pub(crate) fn own(&self, song: &Song) -> Option<own::Own> {
        own::get(&self.db.conn(), song).ok().flatten()
    }

    /// The user's own lyrics for a song, timed or not, to go on with.
    pub fn own_lyrics(&self, r: &SongRef) -> Result<Option<own::Own>, LookupError> {
        Ok(self.own(&self.resolve(r)?))
    }

    /// Saves the user's own lyrics (none removes them). Returns what shows
    /// now, and the lines they had before, for Undo.
    pub fn set_own(
        &self,
        r: &SongRef,
        lines: Option<Vec<own::OwnLine>>,
        timed_now: bool,
    ) -> Result<(Answer, Option<Vec<own::OwnLine>>), LookupError> {
        let song = self.resolve(r)?;
        let had = self.own(&song);
        match lines {
            Some(l) => {
                let l = own::checked(l).map_err(LookupError::Invalid)?;
                let e = self.cached(&song.key);
                let from_found = own::shares_lines(&l, &versions(e.as_ref()));
                // Going on with their own words doesn't make them a site's,
                // even if a site has them too by now.
                let edited = match had.as_ref().and_then(|o| o.edited) {
                    Some(was) => was && from_found,
                    None => from_found,
                };
                let auto = timed_now || had.as_ref().is_some_and(|o| o.stays_automatic(&l));
                own::put(&self.db.conn(), &song, &l, edited, auto)?;
            }
            None => {
                if let Some(o) = &had {
                    own::remove(&self.db.conn(), o.id)?;
                }
            }
        }
        let e = self.cached(&song.key);
        Ok((self.answer(&song, e), had.map(|o| o.lines)))
    }

    /// The best of what the file and the sites had.
    fn answer_found(&self, song: &Song, e: Option<Entry>) -> Answer {
        match e {
            Some(Entry {
                found: Some(f),
                others,
                tried,
                ..
            }) => {
                let mut others = others.unwrap_or_default();
                // Karaoke off: word timing doesn't jump the sites' order; the
                // first synced version by site order shows (unless picked).
                let mut f = f;
                let karaoke = self.settings().map(|s| s.karaoke).unwrap_or(false);
                if !karaoke && has_words(&f) && !tried.iter().any(|t| t == "chosen") {
                    others.push(f);
                    others.sort_by_key(|o| site_rank(&o.source));
                    let i = others
                        .iter()
                        .position(|o| o.lyrics.synced.is_some())
                        .unwrap_or(0);
                    f = others.remove(i);
                }
                let sources = if others.is_empty() {
                    Vec::new()
                } else {
                    std::iter::once((&f, true))
                        .chain(others.iter().map(|o| (o, false)))
                        .map(|(x, current)| SourceInfo {
                            source: x.source.clone(),
                            kind: kind_of(x),
                            note: x.note.clone(),
                            current,
                        })
                        .collect()
                };
                Answer {
                    state: "found",
                    lyrics: Some(f),
                    want_search: false,
                    possible: Vec::new(),
                    sources,
                    romanized: None,
                    translation: None,
                }
            }
            e => {
                let tried_search = self
                    .cached(&song.key)
                    .is_some_and(|e| e.tried("ytm_search") && e.age_days < RETRY_DAYS);
                Answer {
                    state: "none",
                    lyrics: None,
                    want_search: song.video_id.is_none() && !tried_search,
                    possible: e.and_then(|e| e.possible).unwrap_or_default(),
                    sources: Vec::new(),
                    romanized: None,
                    translation: None,
                }
            }
        }
    }

    fn cached(&self, key: &str) -> Option<Entry> {
        store::get(&self.db.conn(), key).ok().flatten()
    }

    /// The file's own lyrics, read off the async threads.
    async fn from_file(song: &Song) -> Option<Found> {
        let path = song.file.clone()?;
        let read = tokio::task::spawn_blocking(move || local::read(&path))
            .await
            .ok()??;
        Some(Found {
            lyrics: read.0,
            source: read.1.source().to_string(),
            note: None,
        })
    }

    /// Looks everything up: file, YouTube Music for its video, LRCLIB,
    /// NetEase. Every site is asked, so the user can switch between their
    /// versions; the best one is shown (see [`best_of`]). With nothing found,
    /// NetEase's close results come along to offer.
    async fn look_up(&self, song: &Song) -> Result<Looked, LookupError> {
        let mut all: Vec<Found> = Vec::new();
        if let Some(f) = Self::from_file(song).await {
            // The file's own synced lyrics win over anything online.
            if f.lyrics.synced.is_some() || f.lyrics.instrumental {
                return Ok(Looked {
                    best: Some(f),
                    ..Default::default()
                });
            }
            all.push(f);
        }
        let mut failures = 0;
        if let Some(v) = &song.video_id {
            match self.ytm.find(v).await {
                Ok(Some((l, note))) => all.push(Found {
                    lyrics: l,
                    source: "youtube_music".into(),
                    note,
                }),
                Ok(None) => {}
                Err(e) => {
                    failures += 1;
                    tracing::info!(error = %e, "YouTube Music lyrics failed");
                }
            }
        }
        match self.lrclib.find(&song.lrclib()).await {
            Ok(Some(l)) => all.push(Found {
                lyrics: l,
                source: "lrclib".into(),
                note: None,
            }),
            Ok(None) => {}
            Err(e) => {
                failures += 1;
                tracing::info!(error = %e, "LRCLIB lyrics failed");
            }
        }
        let mut possible = Vec::new();
        match self.netease.find(&song.lrclib()).await {
            Ok(out) => {
                if let Some(l) = out.lyrics {
                    all.push(Found {
                        lyrics: l,
                        source: "netease".into(),
                        note: None,
                    });
                }
                possible = out.possible;
            }
            Err(e) => {
                failures += 1;
                tracing::info!(error = %e, "NetEase lyrics failed");
            }
        }
        // Every site failing isn't "no lyrics": don't remember it as that.
        let asked = 2 + usize::from(song.video_id.is_some());
        if all.is_empty() && failures == asked {
            return Err(LookupError::Db(
                "couldn't reach the lyrics sites; try again in a bit".into(),
            ));
        }
        let best = best_of(&all).map(|i| all.remove(i));
        // Close matches are still worth offering beside "instrumental".
        if best.as_ref().is_some_and(|f| !f.lyrics.instrumental) {
            possible.clear();
        }
        Ok(Looked {
            best,
            others: all,
            possible,
        })
    }

    /// The song's lyrics: from the cache, or looked up now.
    pub async fn lyrics(&self, r: &SongRef, refresh: bool) -> Result<Answer, LookupError> {
        let song = self.resolve(r)?;
        let own = self.own(&song);
        // Their own lyrics show: no site needs asking.
        if !refresh && own.as_ref().is_some_and(|o| o.shown) {
            let e = self.cached(&song.key);
            return Ok(self.answer(&song, e));
        }
        // Lyrics kept from before every site was asked (for word timing and
        // the source menu): they stay unless the sites now have word timing,
        // and they're one of the versions to switch to.
        let mut kept: Option<Found> = None;
        if refresh {
            store::forget(&self.db.conn(), &song.key)?;
        } else if let Some(e) = self.cached(&song.key) {
            let fresh = match &e.found {
                // "Instrumental" kept from when one site's mark beat the
                // others' words is asked about again, once.
                Some(f) if f.lyrics.instrumental => {
                    e.tried(WORDS_FIRST)
                        || e.tried("chosen")
                        || matches!(f.source.as_str(), "file" | "lrc_file")
                }
                Some(f) => {
                    e.tried(ALL_SITES)
                        || e.tried("chosen")
                        || matches!(f.source.as_str(), "file" | "lrc_file")
                }
                // "Nothing" from before every site was asked isn't trusted:
                // they get asked once.
                None => e.tried("online") && e.tried(ALL_SITES) && e.age_days < RETRY_DAYS,
            };
            if fresh {
                return Ok(self.answer(&song, Some(e)));
            }
            kept = e.found.clone();
        }
        let Looked {
            best: found,
            mut others,
            possible,
        } = match self.look_up(&song).await {
            Ok(x) => x,
            Err(err) => {
                return match (&kept, &own) {
                    (Some(_), _) | (_, Some(_)) => Ok(self.answer(&song, self.cached(&song.key))),
                    (None, None) => Err(err),
                }
            }
        };
        // What was kept stays unless the sites now have word timing, or it
        // was plain and they have it synced; either way it's one to switch to.
        let kept = kept.filter(|k| {
            !k.lyrics.instrumental || found.as_ref().is_none_or(|f| f.lyrics.instrumental)
        });
        let found = match (found, kept) {
            (Some(f), Some(k))
                if has_words(&f) || (f.lyrics.synced.is_some() && k.lyrics.synced.is_none()) =>
            {
                if !others.iter().any(|o| o.source == k.source) {
                    others.push(k);
                }
                Some(f)
            }
            (Some(f), Some(k)) => {
                others.retain(|o| o.source != k.source);
                if f.source != k.source {
                    others.insert(0, f);
                }
                Some(k)
            }
            (f, k) => f.or(k),
        };
        let mut tried = vec!["online", ALL_SITES, WORDS_FIRST];
        if song.file.is_some() {
            tried.push("file");
        }
        let mut e = song.entry(found, &tried);
        e.possible = Some(possible);
        e.others = Some(others);
        store::put(&self.db.conn(), &e)?;
        Ok(self.answer(&song, Some(e)))
    }

    /// YouTube Music search results for a song with no video of its own: the
    /// same song by the exact rule gets its lyrics used.
    pub async fn from_candidates(
        &self,
        r: &SongRef,
        candidates: &[Candidate],
    ) -> Result<Answer, LookupError> {
        let song = self.resolve(r)?;
        if let Some(e) = self.cached(&song.key) {
            if let Some(f) = e.found.as_ref() {
                if f.lyrics.synced.is_some() || f.lyrics.instrumental {
                    return Ok(self.answer(&song, Some(e)));
                }
            }
        }
        let key = MatchKey::new(&song.title, song.artist.as_deref(), song.duration);
        let mut fits: Vec<(&Candidate, String)> = candidates
            .iter()
            .filter_map(|c| {
                let clean = source_url::clean(&c.url).ok()?;
                let id = clean
                    .source_id
                    .filter(|_| clean.site.source() == "youtube")?;
                let other = MatchKey::new(&c.title, c.artist.as_deref(), c.duration);
                // Both lengths must be known: a search result is never trusted by names alone.
                (key.duration.is_some() && other.duration.is_some() && key.same_song(&other))
                    .then_some((c, id))
            })
            .collect();
        fits.sort_by(|a, b| {
            let off =
                |c: &Candidate| (c.duration.unwrap_or(0.0) - key.duration.unwrap_or(0.0)).abs();
            off(a.0).total_cmp(&off(b.0))
        });
        let previous = self.cached(&song.key).and_then(|e| e.found);
        let mut found = None;
        for (_, id) in fits.iter().take(2) {
            match self.ytm.find(id).await {
                Ok(Some((l, note))) => {
                    found = Some(Found {
                        lyrics: l,
                        source: "youtube_music".into(),
                        note,
                    });
                    break;
                }
                Ok(None) => {}
                Err(e) => tracing::info!(error = %e, "YouTube Music lyrics failed"),
            }
        }
        // A plain version already kept stays unless this one is synced.
        let found = match (found, previous) {
            (Some(f), Some(p)) if f.lyrics.synced.is_none() => Some(p),
            (f, p) => f.or(p),
        };
        let e = song.entry(found, &["ytm_search"]);
        store::put(&self.db.conn(), &e)?;
        let e = self.cached(&song.key);
        Ok(self.answer(&song, e))
    }

    /// Shows another site's version of the song's lyrics (the source menu).
    /// The pick is kept: later lookups don't change it, "Look again" does.
    pub fn choose_source(&self, r: &SongRef, source: &str) -> Result<Answer, LookupError> {
        let song = self.resolve(r)?;
        let own = self.own(&song);
        if source == own::SOURCE {
            let own = own.ok_or_else(|| {
                LookupError::NotFound("you have no lyrics of your own for this song".into())
            })?;
            own::set_shown(&self.db.conn(), own.id, true)?;
            let e = self.cached(&song.key);
            return Ok(self.answer(&song, e));
        }
        let found = self.choose_site(&song, source)?;
        match own {
            Some(own) => {
                own::set_shown(&self.db.conn(), own.id, false)?;
                let e = self.cached(&song.key);
                Ok(self.answer(&song, e))
            }
            None => Ok(found),
        }
    }

    fn choose_site(&self, song: &Song, source: &str) -> Result<Answer, LookupError> {
        let Some(e) = self.cached(&song.key) else {
            return Err(LookupError::NotFound(
                "no lyrics looked up for this song yet".into(),
            ));
        };
        let mut others = e.others.clone().unwrap_or_default();
        let Some(i) = others.iter().position(|o| o.source == source) else {
            if e.found.as_ref().is_some_and(|f| f.source == source) {
                return Ok(self.answer(song, Some(e)));
            }
            return Err(LookupError::Invalid(format!(
                "no {source} version of these lyrics"
            )));
        };
        let picked = others.remove(i);
        if let Some(f) = e.found.clone() {
            others.insert(0, f);
        }
        let mut n = song.entry(Some(picked), &["chosen"]);
        n.others = Some(others);
        store::put(&self.db.conn(), &n)?;
        Ok(self.answer(song, self.cached(&song.key)))
    }

    /// The user's answer to the close results offered for a song: `Some(id)`
    /// says that NetEase song is this one (its lyrics are used and kept),
    /// `None` says none of them is (they're no longer offered).
    pub async fn choose(&self, r: &SongRef, id: Option<i64>) -> Result<Answer, LookupError> {
        let song = self.resolve(r)?;
        let Some(id) = id else {
            store::clear_possible(&self.db.conn(), &song.key)?;
            return Ok(self.answer(&song, self.cached(&song.key)));
        };
        let offered = self
            .cached(&song.key)
            .and_then(|e| e.possible)
            .unwrap_or_default();
        if !offered.iter().any(|p| p.id == id) {
            return Err(LookupError::Invalid(
                "that song wasn't offered as a match".into(),
            ));
        }
        let lyrics = self
            .netease
            .lyric(id)
            .await
            .map_err(|e| LookupError::Db(format!("couldn't reach NetEase: {e}")))?;
        let mut e = song.entry(None, &["chosen"]);
        match lyrics {
            Some(l) => {
                e.found = Some(Found {
                    lyrics: l,
                    source: "netease".into(),
                    note: Some("Picked by you".into()),
                });
            }
            // No words there after all: stop offering it.
            None => e.possible = Some(offered.into_iter().filter(|p| p.id != id).collect()),
        }
        store::put(&self.db.conn(), &e)?;
        Ok(self.answer(&song, self.cached(&song.key)))
    }

    /// Online lyric search: songs a site's search offered for
    /// the typed words. Each one's lyrics are looked up (and cached, so the
    /// next search finds them locally), and only the songs whose words really
    /// hold the line are returned, by the same forgiving rule as [`Self::search`].
    pub async fn search_among(
        &self,
        q: &str,
        songs: &[OnlineSong],
    ) -> Result<Vec<search::Hit>, LookupError> {
        use futures_util::stream::{self, StreamExt};
        let songs: Vec<OnlineSong> = songs.iter().take(MAX_ONLINE).cloned().collect();
        let refs: Vec<(usize, OnlineSong)> = songs.iter().cloned().enumerate().collect();
        let found: Vec<(usize, Option<Found>)> = stream::iter(refs)
            .map(|(i, s)| async move {
                let r = SongRef {
                    track_id: None,
                    url: Some(s.url.clone()),
                    title: Some(s.title.clone()),
                    artist: s.artist.clone(),
                    duration: s.duration,
                };
                match self.lyrics(&r, false).await {
                    Ok(a) => (i, a.lyrics),
                    Err(e) => {
                        tracing::info!(error = %e, "lyrics for an online lyric search failed");
                        (i, None)
                    }
                }
            })
            .buffer_unordered(ONLINE_AT_ONCE)
            .collect()
            .await;
        let mut found = found;
        found.sort_by_key(|(i, _)| *i);
        let conn = self.db.conn();
        let searchable: Vec<store::Searchable> = found
            .into_iter()
            .filter_map(|(i, f)| {
                let f =
                    f.filter(|f| !f.lyrics.instrumental && !f.lyrics.plain.trim().is_empty())?;
                let s = &songs[i];
                // A song that's in the library answers as the library song.
                let track_id = source_url::clean(&s.url)
                    .ok()
                    .and_then(|c| tracks::find_by_source_url(&conn, &c.url).ok().flatten())
                    .map(|t| t.id);
                Some(store::Searchable {
                    track_id,
                    url: Some(s.url.clone()),
                    title: s.title.clone(),
                    artist: s.artist.clone(),
                    duration: s.duration,
                    cover_url: s.cover_url.clone().filter(|u| u.starts_with("https://")),
                    source: f.source,
                    plain: f.lyrics.plain,
                    synced: f.lyrics.synced,
                })
            })
            .collect();
        drop(conn);
        Ok(search::search(q, &searchable))
    }

    /// The shown lyrics machine-translated into English, with the model
    /// downloaded for their language. Lines done before are remembered.
    pub async fn translated(&self, r: &SongRef) -> Result<Translated, LookupError> {
        let answer = self.lyrics(r, false).await?;
        let none = || LookupError::NotFound("nothing to translate".into());
        let found = answer.lyrics.ok_or_else(none)?;
        let language = romanize::language(&shown_lines(&found)).ok_or_else(none)?;
        let model = translate::model(language.code).ok_or_else(none)?;
        if !self.models.installed(model) {
            return Ok(Translated {
                state: "needs_model",
                lines: Vec::new(),
                model: self.models.info(model),
            });
        }
        let me = self.clone();
        let lines =
            tokio::task::spawn_blocking(move || me.translate_lines(&found, language, model))
                .await
                .map_err(|e| LookupError::Db(e.to_string()))??;
        Ok(Translated {
            state: "ready",
            lines,
            model: self.models.info(model),
        })
    }

    fn translate_lines(
        &self,
        found: &Found,
        language: translate::Language,
        model: &'static translate::Model,
    ) -> Result<Vec<String>, LookupError> {
        let lines = shown_lines(found);
        let ours = romanize::lines_in(&lines, language);
        let mut known = std::collections::HashMap::new();
        let mut new: Vec<&str> = Vec::new();
        for (line, _) in lines.iter().zip(&ours).filter(|(_, ours)| **ours) {
            let line = line.trim();
            if known.contains_key(line) || new.contains(&line) {
                continue;
            }
            match store::machine_line(&self.db.conn(), language.code, line)? {
                Some(english) => {
                    known.insert(line, english);
                }
                None => new.push(line),
            }
        }
        if !new.is_empty() {
            let engine = self
                .models
                .engine(model)
                .map_err(|e| LookupError::Db(format!("{e:#}")))?;
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
            let each = new.len().div_ceil(cores.min(TRANSLATE_AT_ONCE));
            let done: Vec<(&str, String)> = std::thread::scope(|s| {
                let handles: Vec<_> = new
                    .chunks(each)
                    .map(|chunk| {
                        let engine = &engine;
                        s.spawn(move || {
                            chunk
                                .iter()
                                .map(|l| (*l, translate::tidy(l, &engine.translate(l))))
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .flat_map(|h| h.join().unwrap_or_default())
                    .collect()
            });
            for (line, english) in done {
                store::put_machine_line(&self.db.conn(), language.code, line, &english)?;
                known.insert(line, english);
            }
        }
        Ok(lines
            .iter()
            .zip(ours)
            .map(|(l, ours)| {
                ours.then(|| known.get(l.trim()).cloned())
                    .flatten()
                    .unwrap_or_default()
            })
            .collect())
    }

    pub fn search(&self, q: &str) -> rusqlite::Result<Vec<search::Hit>> {
        let songs = store::searchable(&self.db.conn())?;
        Ok(search::search(q, &songs))
    }

    /// Reads the library's files for lyrics (always: only reads), then, when
    /// the setting is on, looks library songs up online, slowly.
    fn spawn_background(&self) {
        let me = self.clone();
        tokio::spawn(async move {
            // Let the app start first.
            tokio::time::sleep(Duration::from_secs(20)).await;
            loop {
                me.read_files().await;
                if me.settings().map(|s| s.background).unwrap_or(false) {
                    me.look_up_library().await;
                }
                // Again later, or as soon as the setting is turned on.
                let _ =
                    tokio::time::timeout(Duration::from_secs(30 * 60), me.wake.notified()).await;
            }
        });
    }

    /// Reads every library file whose lyrics weren't read yet.
    pub async fn read_files(&self) {
        loop {
            let batch = match store::files_to_read(&self.db.conn(), 200) {
                Ok(b) if !b.is_empty() => b,
                _ => return,
            };
            for (id, path) in batch {
                let found =
                    tokio::task::spawn_blocking(move || local::read(std::path::Path::new(&path)))
                        .await
                        .ok()
                        .flatten();
                let Ok(song) = self.resolve(&SongRef {
                    track_id: Some(id),
                    ..Default::default()
                }) else {
                    continue;
                };
                let found = found.map(|(l, w)| Found {
                    lyrics: l,
                    source: w.source().to_string(),
                    note: None,
                });
                if let Err(e) = store::put(&self.db.conn(), &song.entry(found, &["file"])) {
                    tracing::warn!(error = %e, "couldn't save lyrics");
                    return;
                }
            }
        }
    }

    /// Looks library songs up online, one at a time, while the setting is on.
    pub async fn look_up_library(&self) {
        loop {
            if !self.settings().map(|s| s.background).unwrap_or(false) {
                return;
            }
            let ids = match store::to_look_up(&self.db.conn(), BACKGROUND_RETRY_DAYS, 20) {
                Ok(ids) if !ids.is_empty() => ids,
                _ => return,
            };
            let mut failed = 0;
            for id in &ids {
                let r = SongRef {
                    track_id: Some(*id),
                    ..Default::default()
                };
                // A song played meanwhile may already be done; `lyrics` checks.
                match self.lyrics(&r, false).await {
                    Ok(_) => {}
                    Err(LookupError::Db(m)) => {
                        failed += 1;
                        tracing::info!(error = %m, "background lyrics lookup failed");
                    }
                    Err(_) => {}
                }
                tokio::time::sleep(self.gap).await;
            }
            // The sites are down (or the PC is offline): try again later.
            if failed == ids.len() {
                return;
            }
        }
    }
}

impl Module for Lyrics {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let p = store::progress(&self.db.conn(), BACKGROUND_RETRY_DAYS);
            ModuleHealth {
                ok: p.is_ok(),
                details: serde_json::json!({ "library": p.ok() }),
            }
        })
    }
}

#[cfg(test)]
mod order_tests {
    use super::*;

    #[test]
    fn instrumental_never_hides_words() {
        let found = |source: &str, lyrics| Found {
            lyrics,
            source: source.into(),
            note: None,
        };
        let marked = lrc::Lyrics {
            instrumental: true,
            ..Default::default()
        };
        let all = [
            found("lrclib", marked),
            found("netease", lrc::Lyrics::from_plain("words")),
        ];
        assert_eq!(best_of(&all), Some(1));
        assert_eq!(best_of(&all[..1]), Some(0));
    }
}
