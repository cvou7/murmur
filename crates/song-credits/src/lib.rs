//! Song credits module: who produced, wrote and engineered a song.
//!
//! Sources, each named next to what it says:
//! - the song's file (its tags),
//! - its title ("(prod. X)"),
//! - its own page's description on YouTube or SoundCloud (see [`text`]),
//! - MusicBrainz, when a recording is surely this song (see [`sites`]).
//!
//! Discogs and Genius are left out: both answer only with an account's key.
//!
//! Nothing is guessed: a source that isn't sure says nothing. Nothing is
//! written to the library or to files. A song is only looked up when the
//! user has it in front of them, and the answer is kept.
//!
//! Depends only on `murmur-core`.

pub mod outside;
pub mod roles;
mod routes;
pub mod sites;
pub mod store;
pub mod text;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lofty::file::TaggedFileExt;
use lofty::tag::ItemKey;
use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::names::{compact, tidy};
use murmur_core::{settings, source_url, tracks, CoreContext, Database, Module};
use serde::{Deserialize, Serialize};

use crate::outside::Outside;
use crate::roles::Role;
use crate::text::Read;

pub const NAME: &str = "song_credits";
const ENABLED_KEY: &str = "song_credits.enabled";
/// Days before an answer is asked for again: something found, nothing
/// found, and one where a source couldn't be reached.
const KEEP_FOUND: f64 = 30.0;
const KEEP_NONE: f64 = 7.0;
const KEEP_PARTIAL: f64 = 1.0 / 24.0;
/// MusicBrainz recordings read for one song.
const RECORDINGS: usize = 3;

/// The song to find credits for, as the UI sends it.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SongRef {
    pub track_id: Option<i64>,
    pub url: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub duration: Option<f64>,
}

#[derive(Debug, Clone)]
struct Song {
    key: String,
    url: Option<String>,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    duration: Option<f64>,
    file: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Person {
    pub name: String,
    pub detail: Option<String>,
    /// Who says so, as the UI shows it ("MusicBrainz").
    pub sources: Vec<String>,
    /// Their ID on MusicBrainz: the only thing that surely names a person.
    pub mbid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Group {
    pub role: String,
    pub people: Vec<Person>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Answer {
    pub roles: Vec<Group>,
    /// Sources that couldn't be asked, so there may be more.
    pub unreachable: Vec<String>,
}

#[derive(Debug)]
pub enum Error {
    Off,
    NotFound(String),
    Invalid(String),
    Db(String),
}

fn db(e: rusqlite::Error) -> Error {
    Error::Db(e.to_string())
}

/// Two notes on one credit ("synthesizer", "vocals") as one, nothing twice.
fn both(a: Option<String>, b: Option<String>) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for p in [a, b]
        .into_iter()
        .flatten()
        .flat_map(|d| d.split(", ").map(str::to_string).collect::<Vec<_>>())
    {
        if !parts.contains(&p) {
            parts.push(p);
        }
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// Puts credits together: one person per role, with every source that names them.
#[derive(Default)]
struct Gathered(Vec<(Role, Person)>);

impl Gathered {
    fn add(&mut self, read: Read, source: &str, mbid: Option<String>) {
        let key = compact(&read.name);
        if key.is_empty() {
            return;
        }
        let has = |role: Role| {
            self.0
                .iter()
                .position(|(r, p)| *r == role && compact(&p.name) == key)
        };
        // "Writer" says both words and music: it adds nothing beside them.
        let found = has(read.role).or_else(|| match read.role {
            Role::Writer => has(Role::Composer).or_else(|| has(Role::Lyricist)),
            _ => None,
        });
        match found {
            Some(i) => {
                let p = &mut self.0[i].1;
                if !p.sources.iter().any(|s| s == source) {
                    p.sources.push(source.to_string());
                }
                p.mbid = p.mbid.take().or(mbid);
                p.detail = both(p.detail.take(), read.detail);
            }
            None => self.0.push((
                read.role,
                Person {
                    name: tidy(&read.name),
                    detail: read.detail,
                    sources: vec![source.to_string()],
                    mbid,
                },
            )),
        }
    }

    fn groups(mut self) -> Vec<Group> {
        self.0.sort_by_key(|(r, _)| *r);
        let mut out: Vec<Group> = Vec::new();
        for (role, person) in self.0 {
            match out.last_mut() {
                Some(g) if g.role == role.label() => g.people.push(person),
                _ => out.push(Group {
                    role: role.label().to_string(),
                    people: vec![person],
                }),
            }
        }
        out
    }
}

/// The credits a file's own tags carry. Only read.
fn from_file(path: &Path) -> Vec<Read> {
    let Ok(file) = lofty::read_from_path(path) else {
        return Vec::new();
    };
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, role) in [
        (ItemKey::Producer, Role::Producer),
        (ItemKey::Writer, Role::Writer),
        (ItemKey::Composer, Role::Composer),
        (ItemKey::Lyricist, Role::Lyricist),
        (ItemKey::Arranger, Role::Arranger),
        (ItemKey::Remixer, Role::Remixer),
        (ItemKey::MixEngineer, Role::Mixing),
        (ItemKey::Engineer, Role::Engineer),
    ] {
        for value in tag.get_strings(key) {
            // ";" is how one tag holds several names.
            for name in value.split([';', '\0']).map(tidy) {
                if !name.is_empty() && name.chars().count() <= 100 {
                    out.push(Read {
                        role,
                        name,
                        detail: None,
                    });
                }
            }
        }
    }
    out
}

#[derive(Clone)]
pub struct SongCredits {
    db: Arc<Database>,
    outside: Arc<dyn Outside>,
}

impl SongCredits {
    pub fn start(ctx: &CoreContext) -> anyhow::Result<SongCredits> {
        Self::with_outside(
            ctx.db.clone(),
            Arc::new(outside::Live::new(ctx.tools.clone())),
        )
    }

    pub fn with_outside(
        db: Arc<Database>,
        outside: Arc<dyn Outside>,
    ) -> anyhow::Result<SongCredits> {
        db.migrate(NAME, store::MIGRATIONS)?;
        Ok(SongCredits { db, outside })
    }

    /// The user's switch in Settings; on unless turned off.
    pub fn enabled(&self) -> rusqlite::Result<bool> {
        Ok(settings::get(&self.db.conn(), ENABLED_KEY)?.unwrap_or(true))
    }

    pub fn set_enabled(&self, on: bool) -> rusqlite::Result<()> {
        settings::set(&self.db.conn(), ENABLED_KEY, &on)
    }

    fn resolve(&self, r: &SongRef) -> Result<Song, Error> {
        let clean = |u: &str| source_url::clean(u).ok().map(|c| c.url);
        let song = match r.track_id {
            Some(id) => {
                let t = tracks::get(&self.db.conn(), id)
                    .map_err(db)?
                    .ok_or_else(|| Error::NotFound(format!("no track {id}")))?;
                Song {
                    key: format!("t:{id}"),
                    url: t.source_url.as_deref().and_then(clean),
                    title: t.title,
                    artist: t.artist,
                    album: t.album,
                    duration: t.duration.or(r.duration),
                    file: t.file_path.filter(|_| !t.file_missing).map(PathBuf::from),
                }
            }
            None => {
                let url = r
                    .url
                    .as_deref()
                    .and_then(clean)
                    .ok_or_else(|| Error::Invalid("give a library song or its link".into()))?;
                let title = r
                    .title
                    .as_deref()
                    .map(tidy)
                    .filter(|t| !t.is_empty() && t.chars().count() <= 500)
                    .ok_or_else(|| Error::Invalid("a song needs a title".into()))?;
                Song {
                    key: format!("u:{url}"),
                    url: Some(url),
                    title,
                    artist: r
                        .artist
                        .as_deref()
                        .map(tidy)
                        .filter(|a| !a.is_empty() && a.chars().count() <= 500),
                    album: None,
                    duration: r.duration,
                    file: None,
                }
            }
        };
        Ok(Song {
            duration: song.duration.filter(|d| d.is_finite() && *d > 0.0),
            ..song
        })
    }

    pub async fn credits(&self, r: &SongRef, refresh: bool) -> Result<Answer, Error> {
        if !self.enabled().map_err(db)? {
            return Err(Error::Off);
        }
        let song = self.resolve(r)?;
        let asked = format!(
            "{}\n{}\n{}\n{}",
            song.album.as_deref().unwrap_or_default(),
            song.title,
            song.artist.as_deref().unwrap_or_default(),
            song.url.as_deref().unwrap_or_default()
        );
        if !refresh {
            let had = store::get(&self.db.conn(), &song.key, &asked).map_err(db)?;
            if let Some((json, age)) = had {
                if let Ok(a) = serde_json::from_str::<Answer>(&json) {
                    let keep = if !a.unreachable.is_empty() {
                        KEEP_PARTIAL
                    } else if a.roles.is_empty() {
                        KEEP_NONE
                    } else {
                        KEEP_FOUND
                    };
                    if age < keep {
                        return Ok(a);
                    }
                }
            }
        }
        let answer = self.look(&song).await;
        let json = serde_json::to_string(&answer).map_err(|e| Error::Db(e.to_string()))?;
        store::put(&self.db.conn(), &song.key, &asked, &json).map_err(db)?;
        Ok(answer)
    }

    async fn look(&self, song: &Song) -> Answer {
        let mut all = Gathered::default();
        let mut unreachable: Vec<String> = Vec::new();

        if let Some(path) = song.file.clone() {
            let read = tokio::task::spawn_blocking(move || from_file(&path))
                .await
                .unwrap_or_default();
            for r in read {
                all.add(r, "the file", None);
            }
        }
        for r in text::from_title(&song.title) {
            all.add(r, "the title", None);
        }

        let page = async {
            match &song.url {
                Some(url) => Some((url.clone(), self.outside.page(url.clone()).await)),
                None => None,
            }
        };
        let (page, found) = tokio::join!(page, self.ask_musicbrainz(song));

        if let Some((url, page)) = page {
            let site = if url.contains("soundcloud.com") {
                "SoundCloud"
            } else {
                "YouTube"
            };
            match page {
                Ok(v) => {
                    let text = v.get("description").and_then(|d| d.as_str());
                    for r in text::from_description(text.unwrap_or_default()) {
                        all.add(r, &format!("{site}'s description"), None);
                    }
                    // The site's title may keep a "(prod. X)" the library's lost.
                    let title = v.get("title").and_then(|t| t.as_str());
                    for r in text::from_title(title.unwrap_or_default()) {
                        all.add(r, "the title", None);
                    }
                }
                Err(e) => {
                    tracing::info!("couldn't read {url} for credits: {e}");
                    unreachable.push(site.to_string());
                }
            }
        }
        match found {
            Ok((list, complete)) => {
                for c in list {
                    all.add(c.read, "MusicBrainz", c.mbid);
                }
                if !complete {
                    unreachable.push("MusicBrainz".to_string());
                }
            }
            Err(e) => {
                tracing::info!("couldn't ask MusicBrainz for credits: {e}");
                unreachable.push("MusicBrainz".to_string());
            }
        }
        Answer {
            roles: all.groups(),
            unreachable,
        }
    }

    /// Nothing without an artist and a length: the song couldn't be told apart.
    /// The second value is false when the releases couldn't be read.
    async fn ask_musicbrainz(&self, song: &Song) -> anyhow::Result<(Vec<sites::Linked>, bool)> {
        let (Some(artist), Some(duration)) = (song.artist.as_deref(), song.duration) else {
            return Ok((Vec::new(), true));
        };
        let title = song.title.as_str();
        // Searched by the first artist and the title without "(prod. …)" and
        // the like; what comes back is then held to the exact same song.
        let first = artist
            .split([',', ';'])
            .next()
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .unwrap_or(artist);
        let bare = title.split(['(', '[']).next().map(str::trim);
        let bare = bare.filter(|t| !t.is_empty()).unwrap_or(title);
        // Only recordings about this long (in milliseconds), so a popular
        // song's edits don't crowd out the right one.
        let ms = (duration * 1000.0) as u64;
        let query = format!(
            "recording:{} AND artist:{} AND dur:[{} TO {}]",
            sites::phrase(bare),
            sites::phrase(first),
            ms.saturating_sub(4000),
            ms + 4000
        );
        let found = self
            .outside
            .musicbrainz(
                "recording".into(),
                vec![("query", query), ("limit", "100".into())],
            )
            .await?;
        let ids = found
            .map(|v| sites::same_recordings(&v, title, artist, duration))
            .unwrap_or_default();
        let mut credits = Vec::new();
        for id in ids.iter().take(RECORDINGS) {
            let v = self
                .outside
                .musicbrainz(
                    format!("recording/{id}"),
                    vec![("inc", "artist-rels+work-rels+work-level-rels".into())],
                )
                .await?;
            if let Some(v) = v {
                credits.extend(sites::recording(&v));
            }
        }
        // Engineers are often credited on the album, not on each song: one
        // request gets the releases of the best filled in recording.
        let mut complete = true;
        if let Some(id) = ids.first() {
            let got = self
                .outside
                .musicbrainz(
                    "release".into(),
                    vec![
                        ("recording", id.clone()),
                        ("inc", "artist-rels".into()),
                        ("status", "official".into()),
                        ("limit", "100".into()),
                    ],
                )
                .await;
            match got {
                Ok(v) => credits.extend(
                    v.map(|v| sites::album_engineers(&v, song.album.as_deref()))
                        .unwrap_or_default(),
                ),
                Err(e) => {
                    tracing::info!("couldn't read MusicBrainz releases for credits: {e}");
                    complete = false;
                }
            }
        }
        Ok((credits, complete))
    }
}

impl Module for SongCredits {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let kept: rusqlite::Result<i64> =
                self.db
                    .conn()
                    .query_row("SELECT COUNT(*) FROM song_credits", [], |r| r.get(0));
            ModuleHealth {
                ok: kept.is_ok(),
                details: serde_json::json!({ "songs_looked_up": kept.ok() }),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_instrument_is_kept() {
        let mut all = Gathered::default();
        for detail in ["synthesizer", "vocals", "vocals"] {
            all.add(
                Read {
                    role: Role::Performer,
                    name: "Daft Punk".into(),
                    detail: Some(detail.into()),
                },
                "MusicBrainz",
                None,
            );
        }
        let g = all.groups();
        assert_eq!(g[0].people.len(), 1);
        assert_eq!(
            g[0].people[0].detail.as_deref(),
            Some("synthesizer, vocals")
        );
    }
}
