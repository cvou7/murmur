//! Finding fixes for songs with a problem, when the user asks for them
//! (Find fixes). Only a match that plainly is the song counts: the same
//! title, an artist in common and a length within 3 seconds. What's found is
//! kept for the user to take or leave; nothing is written to a song here.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use murmur_core::names::{self, compact, title_key};
use murmur_core::source_url;
use murmur_core::tracks;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::candidate::{self, Candidate, Current, Field, Row};
use crate::problems::{self, Kind, Troubled};
use crate::{apply, lookup, Metadata};

/// Time between two songs' lookups: Apple answers about 20 searches a
/// minute.
pub const GAP: Duration = Duration::from_millis(3200);
/// Versions offered for one song.
const MAX_CHOICES: usize = 4;
/// Songs in a row no catalog answered for before the run stops.
const MAX_SILENT: u32 = 3;

/// One fix the user can take.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Choice {
    pub id: String,
    pub candidate: Candidate,
    /// What taking it changes, all of it.
    pub rows: Vec<Row>,
    /// Every catalog that says the same.
    pub sources: Vec<String>,
    /// A catalog has this song (not just read from its title): it may be
    /// taken together with others.
    pub confirmed: bool,
}

/// Everything found for one song.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Found {
    /// Fixes for its details: one, or versions that disagree.
    pub choices: Vec<Choice>,
    /// Other copies to play a removed song from.
    pub copies: Vec<Choice>,
    /// What its own source says now, when that changed.
    pub site: Option<Choice>,
}

impl Found {
    pub fn is_empty(&self) -> bool {
        self.choices.is_empty() && self.copies.is_empty() && self.site.is_none()
    }

    pub fn choice(&self, id: &str) -> Option<&Choice> {
        self.choices.iter().chain(&self.site).find(|c| c.id == id)
    }
}

#[derive(Debug, Clone)]
pub struct Saved {
    pub found: Found,
    /// The catalogs were asked, and it's recent enough not to ask again.
    pub asked: bool,
}

/// The details a suggestion was found for. The cover isn't one of them.
fn was(c: &Current) -> String {
    serde_json::to_string(&Current {
        chosen_cover: None,
        ..c.clone()
    })
    .expect("json")
}

/// What was found for a song, as far as it still holds for it as it is now.
pub fn saved(conn: &Connection, t: &Troubled) -> rusqlite::Result<Option<Saved>> {
    let row: Option<(String, Option<String>, String, bool, bool)> = conn
        .query_row(
            "SELECT was, url, found, asked, at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-30 days')
               FROM metadata_suggestions WHERE track_id = ?1",
            [t.track.id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((then, url, found, asked, recent)) = row else {
        return Ok(None);
    };
    if then != was(&t.current) {
        // The same song by name with another detail filled in: what was found
        // is about how it was, but asking again would find the same.
        let same_song = serde_json::from_str::<Current>(&then).is_ok_and(|c| {
            (&c.title, &c.artist, c.duration)
                == (&t.current.title, &t.current.artist, t.current.duration)
        });
        return Ok(
            (same_song && asked && recent && url == t.track.source_url).then(|| Saved {
                found: Found::default(),
                asked: true,
            }),
        );
    }
    let Ok(mut found) = serde_json::from_str::<Found>(&found) else {
        return Ok(None);
    };
    if url != t.track.source_url {
        found.copies.clear();
        found.site = None;
    }
    // A fix for something that isn't open (any more) isn't offered.
    let open = |k: Kind| t.open.iter().any(|p| p.kind == k);
    if !open(Kind::Gone) {
        found.copies.clear();
    }
    if !open(Kind::Changed) {
        found.site = None;
    }
    let wanted = wanted(t);
    found
        .choices
        .retain(|c| c.rows.iter().any(|r| wanted.contains(&r.field)));
    Ok(Some(Saved {
        asked: asked && (recent || !found.is_empty()),
        found,
    }))
}

pub fn save(conn: &Connection, t: &Troubled, found: &Found, asked: bool) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO metadata_suggestions (track_id, was, url, found, asked)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            t.track.id,
            was(&t.current),
            t.track.source_url,
            serde_json::to_string(found).expect("json"),
            asked
        ],
    )?;
    Ok(())
}

/// Problems the catalogs can help with.
fn askable(k: Kind) -> bool {
    k != Kind::Changed
}

pub fn needs_asking(conn: &Connection, t: &Troubled) -> rusqlite::Result<bool> {
    Ok(t.open.iter().any(|p| askable(p.kind)) && !saved(conn, t)?.is_some_and(|s| s.asked))
}

/// The details that fix the song's open problems. Others that differ aren't
/// offered here: that's what Look up is for.
fn wanted(t: &Troubled) -> Vec<Field> {
    let mut out = Vec::new();
    for p in &t.open {
        out.extend_from_slice(match p.kind {
            Kind::Reupload => &[
                Field::Title,
                Field::Artist,
                Field::Album,
                Field::Released,
                Field::Cover,
            ],
            Kind::Artist => &[Field::Artist][..],
            Kind::Album => &[Field::Album],
            Kind::Date => &[Field::Released],
            Kind::Gone | Kind::Changed => &[],
        });
    }
    out
}

/// The song as the catalogs should know it: a reupload under the names in
/// its own title.
fn asked_as(t: &Troubled) -> Current {
    let mut q = t.current.clone();
    let split = t.named.clone().or_else(|| {
        // No artist at all: the title may name one.
        (t.current.artist.is_none())
            .then(|| names::split_dash(&names::strip_video_words(&t.track.title)))
            .flatten()
    });
    if let Some((artist, title)) = split {
        q.title = problems::without_year(&title).to_string();
        q.artist = Some(artist);
    }
    q
}

/// The rows of `c` that fix the song's problems.
fn fixes(t: &Troubled, wanted: &[Field], c: &Candidate) -> Vec<Row> {
    let reupload = t.open.iter().any(|p| p.kind == Kind::Reupload);
    let mut rows: Vec<Row> = candidate::rows(&t.current, c)
        .into_iter()
        .filter(|r| wanted.contains(&r.field) && r.tick)
        .filter(|r| {
            // A date is filled in, never replaced: only one that begins with
            // what's known ("2024" → "2024-05-16"). A reupload's own date is
            // the upload's.
            r.field != Field::Released
                || reupload
                || r.current
                    .as_deref()
                    .is_none_or(|d| r.new.starts_with(&format!("{d}-")))
        })
        .collect();
    // A new album brings its type along.
    if rows.iter().any(|r| r.field == Field::Album) {
        rows.extend(
            candidate::rows(&t.current, c)
                .into_iter()
                .filter(|r| r.field == Field::Kind && !r.same),
        );
    }
    // A cover alone fixes nothing.
    if rows.iter().all(|r| r.field == Field::Cover) {
        rows.clear();
    }
    rows
}

/// Whether two sources tell the same story, as far as both tell it.
fn agree(a: &Candidate, b: &Candidate) -> bool {
    let text = |x: &Option<String>, y: &Option<String>| match (x, y) {
        (Some(x), Some(y)) => compact(x) == compact(y),
        _ => true,
    };
    let dates = match (&a.released, &b.released) {
        (Some(x), Some(y)) => x.starts_with(y.as_str()) || y.starts_with(x.as_str()),
        _ => true,
    };
    let artists = |c: &Candidate| {
        let mut k: Vec<String> = c.artists.iter().map(|a| compact(a)).collect();
        k.sort();
        k
    };
    text(&a.album, &b.album)
        && dates
        && compact(&a.title) == compact(&b.title)
        && artists(a) == artists(b)
}

/// Fills what `into` doesn't say from a source that agrees with it.
fn merge(into: &mut Candidate, from: &Candidate) {
    if into.album.is_none() {
        into.album.clone_from(&from.album);
    }
    if into.kind.is_none() {
        into.kind.clone_from(&from.kind);
    }
    let len = |d: &Option<String>| d.as_ref().map_or(0, String::len);
    if len(&from.released) > len(&into.released) {
        into.released.clone_from(&from.released);
    }
    if into.cover_url.is_none() {
        into.cover_url.clone_from(&from.cover_url);
        into.release_cover = from.release_cover;
    }
}

/// Only what a choice changes counts for telling versions apart: two
/// singles' title spellings don't matter to a date.
fn only(c: &Candidate, wanted: &[Field]) -> Candidate {
    let has = |f: Field| wanted.contains(&f);
    let mut c = c.clone();
    if !has(Field::Title) {
        c.title = String::new();
    }
    if !has(Field::Artist) {
        c.artists.clear();
    }
    if !has(Field::Album) {
        c.album = None;
    }
    if !has(Field::Released) {
        c.released = None;
    }
    c
}

/// Turns catalog answers into the versions to offer.
fn choices(t: &Troubled, asked: &Current, answers: Vec<Candidate>) -> Vec<Choice> {
    let wanted = wanted(t);
    let mut good: Vec<Candidate> = answers
        .into_iter()
        .filter(|c| candidate::fit(asked, c).good)
        // Bootlegs and promos aren't what the song came out on.
        .filter(|c| c.status.as_deref().is_none_or(|s| s == "Official"))
        // An upload's date isn't when the song came out.
        .map(|mut c| {
            if c.released_note.is_some() {
                c.released = None;
            }
            // Shops put a release they only know the year of on January 1st.
            if matches!(c.source.as_str(), "itunes" | "deezer") {
                if let Some(d) = c.released.as_mut().filter(|d| d.ends_with("-01-01")) {
                    d.truncate(4);
                }
            }
            c
        })
        .collect();
    // On the song's own release, if any source has it there; else not on a
    // collection, if any source has it elsewhere.
    if let Some(album) = t.current.album.as_deref() {
        let here = |c: &Candidate| {
            c.album
                .as_deref()
                .is_some_and(|a| title_key(a) == title_key(album))
        };
        if good.iter().any(here) {
            good.retain(here);
        }
    }
    let collection = |c: &Candidate| c.kind_note.is_some();
    if good.iter().any(|c| !collection(c)) {
        good.retain(|c| !collection(c));
    }

    let mut out: Vec<Choice> = Vec::new();
    for c in good {
        if fixes(t, &wanted, &c).is_empty() {
            continue;
        }
        let same = out
            .iter_mut()
            .find(|o| agree(&only(&o.candidate, &wanted), &only(&c, &wanted)));
        match same {
            Some(o) => {
                merge(&mut o.candidate, &c);
                if !o.sources.contains(&c.source_label) {
                    o.sources.push(c.source_label.clone());
                }
            }
            None => out.push(Choice {
                id: c.id.clone(),
                sources: vec![c.source_label.clone()],
                candidate: c,
                rows: Vec::new(),
                confirmed: true,
            }),
        }
    }
    for o in &mut out {
        o.rows = fixes(t, &wanted, &o.candidate);
    }
    // The version most catalogs agree on first.
    out.sort_by_key(|o| std::cmp::Reverse((o.rows.len(), o.sources.len())));
    out.truncate(MAX_CHOICES);
    out
}

/// A reupload's names as its own title has them, known without asking.
pub fn from_title(t: &Troubled) -> Option<Choice> {
    if !t.open.iter().any(|p| p.kind == Kind::Reupload) {
        return None;
    }
    let (artist, title) = t.named.clone()?;
    let c = Candidate {
        id: "title".into(),
        source: "title".into(),
        source_label: "The song’s title".into(),
        title,
        artists: artist
            .split(names::ARTIST_JOIN)
            .map(str::to_string)
            .collect(),
        ..Default::default()
    };
    Some(Choice {
        id: c.id.clone(),
        rows: fixes(t, &[Field::Title, Field::Artist], &c),
        sources: vec![c.source_label.clone()],
        candidate: c,
        confirmed: false,
    })
}

/// Other copies of a removed song on YouTube Music.
fn copies(t: &Troubled, asked: &Current, answers: &[Candidate]) -> Vec<Choice> {
    answers
        .iter()
        .filter(|c| candidate::fit(asked, c).good)
        .filter_map(|c| {
            let clean = source_url::clean(c.link.as_deref()?).ok()?;
            let own = clean.source_id.is_some() && clean.source_id == t.track.source_id;
            (!own).then(|| Choice {
                id: format!("copy:{}", c.id),
                sources: vec![c.source_label.clone()],
                candidate: c.clone(),
                rows: Vec::new(),
                confirmed: true,
            })
        })
        .take(3)
        .collect()
}

/// Nothing was found, but not every catalog answered: not the same as there
/// being nothing.
#[derive(Debug, thiserror::Error)]
#[error("{}", .why.join("; "))]
struct Unanswered {
    /// None of them answered.
    all: bool,
    why: Vec<String>,
}

/// Asks the catalogs about one song. `Err` when nothing was found and not
/// all of them answered.
pub async fn ask(m: &Metadata, t: &Troubled) -> anyhow::Result<Found> {
    let q = asked_as(t);
    let details = !wanted(t).is_empty();
    let gone = t.open.iter().any(|p| p.kind == Kind::Gone);
    let mut found = Found::default();
    let mut trouble = Vec::new();
    let mut asked = 0;
    if q.artist.is_none() {
        // Nothing to tell the right song by: that's for the user, with Look up.
        return Ok(found);
    }
    if details {
        let (mut p1, mut p2, mut p3) = (Vec::new(), Vec::new(), Vec::new());
        let (mb, apple, dz) = tokio::join!(
            lookup::musicbrainz(m, &q, false, &mut p1),
            lookup::itunes(m, &q, &mut p2),
            lookup::deezer(m, &q, &mut p3),
        );
        asked += 3;
        trouble.extend([p1, p2, p3].concat());
        found.choices = choices(t, &q, [mb, apple, dz].concat());
    }
    if gone || (details && found.choices.is_empty()) {
        asked += 1;
        let answers = lookup::ytmusic(m, &q, &mut trouble).await;
        if gone {
            found.copies = copies(t, &q, &answers);
        }
        if details && found.choices.is_empty() {
            found.choices = choices(t, &q, answers);
        }
    }
    if found.is_empty() && !trouble.is_empty() {
        return Err(Unanswered {
            all: trouble.len() >= asked,
            why: trouble,
        }
        .into());
    }
    if found.choices.is_empty() {
        found.choices.extend(from_title(t));
    }
    Ok(found)
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Progress {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    /// Why the last run ended early or missed songs, for the user.
    pub error: Option<String>,
    /// Songs nothing was found for while a catalog didn't answer.
    #[serde(skip)]
    missed: usize,
    /// Songs being looked up on their own, or waiting for it.
    pub waiting: Vec<i64>,
}

#[derive(Default)]
struct State {
    queue: VecDeque<i64>,
    /// Asked for one by one: they go first.
    first: VecDeque<i64>,
    now: Option<i64>,
    progress: Progress,
}

/// The one run of Find fixes at a time.
pub struct Finder {
    gap: Duration,
    state: Mutex<State>,
}

impl Finder {
    pub fn new(gap: Duration) -> Finder {
        Finder {
            gap,
            state: Default::default(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn progress(&self) -> Progress {
        let s = self.state();
        let mut p = s.progress.clone();
        p.waiting = s.first.iter().copied().chain(s.now).collect();
        p
    }

    /// Lets the song being looked up finish, then ends.
    pub fn stop(&self) {
        let mut s = self.state();
        s.queue.clear();
        s.first.clear();
        s.progress.total = s.progress.done + usize::from(s.now.is_some());
    }

    /// Adds songs to look up; `true` when a run has to be started for them.
    fn add(&self, ids: Vec<i64>, first: bool) -> bool {
        let mut s = self.state();
        let State {
            queue,
            first: ahead,
            now,
            progress,
        } = &mut *s;
        if !progress.running {
            *progress = Progress::default();
        }
        let ids: Vec<i64> = ids
            .into_iter()
            .filter(|i| !ahead.contains(i) && *now != Some(*i))
            .collect();
        let before = queue.len();
        queue.retain(|i| !ids.contains(i));
        progress.total = progress.total + ids.len() - (before - queue.len());
        if first {
            ahead.extend(ids);
        } else {
            queue.extend(ids);
        }
        let start = !progress.running && !(queue.is_empty() && ahead.is_empty());
        progress.running |= start;
        start
    }

    fn next(&self) -> Option<i64> {
        let mut s = self.state();
        let id = s.first.pop_front().or_else(|| s.queue.pop_front());
        s.now = id;
        if id.is_none() {
            s.progress.running = false;
            let n = s.progress.missed;
            if n > 0 {
                s.progress.error = Some(format!(
                    "Not every catalog answered for {n} {}. Find fixes again later to try {}.",
                    if n == 1 { "song" } else { "songs" },
                    if n == 1 { "it" } else { "them" },
                ));
            }
        }
        id
    }

    fn finished(&self, missed: bool) {
        let mut s = self.state();
        s.now = None;
        s.progress.missed += usize::from(missed);
        s.progress.done += 1;
    }

    fn fail(&self, why: &str) {
        let mut s = self.state();
        s.queue.clear();
        s.first.clear();
        s.now = None;
        s.progress.running = false;
        s.progress.error = Some(why.into());
    }
}

/// Looks up the songs in the background, one after the other.
pub fn start(m: &Metadata, ids: Vec<i64>, first: bool) {
    if m.finder.add(ids, first) {
        tokio::spawn(run(m.clone()));
    }
}

async fn run(m: Metadata) {
    let mut silent = 0;
    while let Some(id) = m.finder.next() {
        let began = Instant::now();
        let looked = one(&m, id).await;
        if let Err(e) = &looked {
            tracing::info!(track_id = id, "no fixes looked up: {e:#}");
        }
        silent = match &looked {
            Err(e) if e.downcast_ref::<Unanswered>().is_some_and(|u| u.all) => silent + 1,
            _ => 0,
        };
        if silent >= MAX_SILENT {
            m.finder
                .fail("The catalogs aren't answering, so the search stopped. Try again later.");
            return;
        }
        m.finder.finished(looked.is_err());
        tokio::time::sleep(m.finder.gap.saturating_sub(began.elapsed())).await;
    }
}

/// Looks one song up and keeps what was found.
pub async fn one(m: &Metadata, id: i64) -> anyhow::Result<()> {
    let read = problems::of(&m.db.conn(), id)?;
    let Some(mut t) = with_cover(m, read) else {
        return Ok(());
    };
    if !t.open.iter().any(|p| askable(p.kind)) {
        return Ok(());
    }
    let mut found = ask(m, &t).await?;
    // The song may have changed while the catalogs were asked.
    let conn = m.db.conn();
    let Some(now) = problems::of(&conn, id)?.filter(|n| was(&n.current) == was(&t.current)) else {
        return Ok(());
    };
    t = now;
    found.site = saved(&conn, &t)?.and_then(|s| s.found.site);
    save(&conn, &t, &found, true)?;
    Ok(())
}

/// Knows the cover the user took before, so it isn't offered over it.
fn with_cover(m: &Metadata, t: Option<Troubled>) -> Option<Troubled> {
    let mut t = t?;
    t.current.chosen_cover = tracks::chosen(&m.db.conn(), t.track.id)
        .ok()
        .and_then(|c| c.cover_url);
    Some(t)
}

/// Whether taking `c` would still do what it says.
pub fn still_holds(m: &Metadata, id: i64, c: &Choice) -> bool {
    apply::current(&m.db, id).is_ok_and(|now| {
        candidate::rows(&now, &c.candidate).iter().all(|r| {
            c.rows
                .iter()
                .filter(|x| x.field == r.field)
                .all(|x| x.current == r.current && x.new == r.new)
        })
    })
}
