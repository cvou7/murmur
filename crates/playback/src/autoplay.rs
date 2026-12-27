//! Autoplay: when the user's songs are about to run out, similar ones are
//! queued behind them to stream. Where they come from is whatever
//! module put itself in the core's [`RelatedSlot`]; nothing is added to the
//! library or downloaded.
//!
//! [`RelatedSlot`]: murmur_core::related::RelatedSlot

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::time::Duration;

use murmur_core::names::MatchKey;
use murmur_core::related::{PageRef, RelatedSong, Seed};
use murmur_core::{source_url, tracks};
use rusqlite::Connection;

use crate::engine::{track_item, Engine, SkippedView, State};
use crate::queue::{Credit, Item, PageLink, Pages, Repeat, Source, Uid};

/// The settings key of the switch in Settings.
pub const KEY: &str = "playback.autoplay";
pub const ON_BY_DEFAULT: bool = true;

/// More songs are asked for once fewer than this many of the user's are left.
const NEAR_THE_END: usize = 5;
/// ...and fewer than this many of Autoplay's are waiting.
const LOW: usize = 5;
/// How many of Autoplay's songs wait at most.
const AHEAD: usize = 10;
/// Songs longer than this are mixes and full albums, not songs.
const LONGEST: f64 = 20.0 * 60.0;
/// Recently started songs that aren't offered again.
const RECENT: usize = 200;
/// Removed songs remembered.
const DISMISSED: usize = 200;
/// Longest the sites are waited for.
const TIMEOUT: Duration = Duration::from_secs(45);

pub(crate) struct Autoplay {
    on: bool,
    /// Grows when what was asked for no longer applies (a new list, the
    /// switch, repeat), so a late answer is dropped.
    epoch: u64,
    /// The epoch being asked for now.
    fetching: Option<u64>,
    /// The list ran out on this song while the answer was still coming:
    /// playback goes on when it arrives.
    pub waiting: Option<Uid>,
    /// The song to say was skipped, if playback goes on past one that failed.
    skipped: Option<SkippedView>,
    dismissed: VecDeque<Known>,
}

impl Autoplay {
    pub fn new(on: bool) -> Autoplay {
        Autoplay {
            on,
            epoch: 0,
            fetching: None,
            waiting: None,
            skipped: None,
            dismissed: VecDeque::new(),
        }
    }

    pub fn reset(&mut self) {
        self.epoch += 1;
        self.waiting = None;
    }

    pub fn dismiss(&mut self, item: &Item) {
        if self.dismissed.len() >= DISMISSED {
            self.dismissed.pop_front();
        }
        self.dismissed.push_back(Known::of_item(item, None));
    }
}

/// A song as far as telling repeats goes: its link and its names.
struct Known {
    url: Option<String>,
    /// As titled, and for an upload called "Artist - Title" read that way too.
    names: Vec<MatchKey>,
}

impl Known {
    fn new(url: Option<&str>, title: Option<&str>, artist: Option<&str>) -> Known {
        Known {
            url: url
                .and_then(|u| source_url::clean(u).ok())
                // The same video on youtube.com and music.youtube.com.
                .map(|c| c.source_id.unwrap_or(c.url)),
            names: title
                .into_iter()
                .flat_map(|t| {
                    let split = t
                        .split_once(" - ")
                        .map(|(a, rest)| MatchKey::new(rest, Some(a), None));
                    [Some(MatchKey::new(t, artist, None)), split]
                })
                .flatten()
                .filter(|k| !k.title.is_empty())
                .collect(),
        }
    }

    /// `url` is a library song's own link.
    fn of_item(i: &Item, url: Option<String>) -> Known {
        let url = match &i.source {
            Source::Stream { url } => Some(url.clone()),
            Source::Track { .. } => url,
        };
        Known::new(url.as_deref(), i.title.as_deref(), i.artist.as_deref())
    }

    fn same(&self, other: &Known) -> bool {
        if self.url.is_some() && self.url == other.url {
            return true;
        }
        self.names.iter().any(|a| {
            other
                .names
                .iter()
                .any(|b| a.title == b.title && a.same_song(b))
        })
    }
}

/// Songs that shouldn't be offered: everything queued, what played lately and
/// what the user took out.
fn known(conn: &Connection, items: &[Item]) -> Vec<Known> {
    // The library's links in one read: the queue may hold thousands of songs.
    let links: HashMap<i64, String> = conn
        .prepare("SELECT id, source_url FROM tracks WHERE source_url IS NOT NULL")
        .and_then(|mut s| {
            s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()
        })
        .unwrap_or_default();
    let mut out: Vec<Known> = items
        .iter()
        .map(|i| Known::of_item(i, i.track_id().and_then(|id| links.get(&id).cloned())))
        .collect();
    let recent = conn
        .prepare("SELECT url, title, artist FROM playback_history ORDER BY id DESC LIMIT ?1")
        .and_then(|mut s| {
            s.query_map([RECENT as i64], |r| {
                Ok(Known::new(
                    r.get::<_, Option<String>>(0)?.as_deref(),
                    r.get::<_, Option<String>>(1)?.as_deref(),
                    r.get::<_, Option<String>>(2)?.as_deref(),
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
        });
    match recent {
        Ok(r) => out.extend(r),
        Err(e) => tracing::warn!("couldn't read the history for Autoplay: {e}"),
    }
    out
}

/// The offered songs that are new, at most `want`, as queue items.
pub(crate) fn pick(
    conn: &Connection,
    st: &State,
    offered: Vec<RelatedSong>,
    want: usize,
) -> Vec<Item> {
    let mut seen = known(conn, st.queue.items());
    let mut out = Vec::new();
    for song in offered {
        if out.len() >= want {
            break;
        }
        if song.duration.is_some_and(|d| d > LONGEST) {
            continue;
        }
        let Ok(clean) = source_url::clean(&song.url) else {
            continue;
        };
        let k = Known::new(Some(&clean.url), Some(&song.title), song.artist.as_deref());
        if seen
            .iter()
            .chain(&st.autoplay.dismissed)
            .any(|o| o.same(&k))
        {
            continue;
        }
        seen.push(k);
        // A song already in the library plays from its file, as anywhere else.
        let local = tracks::find_song(
            conn,
            clean.site.source(),
            clean.source_id.as_deref(),
            Some(&clean.url),
        )
        .ok()
        .flatten()
        .filter(|t| {
            t.file_path
                .as_deref()
                .is_some_and(|p| Path::new(p).is_file())
        });
        out.push(match local {
            Some(t) => track_item(&t),
            None => item(clean.url, song),
        });
    }
    out
}

fn item(url: String, song: RelatedSong) -> Item {
    let mut item = Item::new(Source::Stream { url });
    item.title = Some(song.title).filter(|t| !t.is_empty());
    item.artist = song.artist;
    item.duration = song.duration.filter(|d| d.is_finite() && *d > 0.0);
    item.cover_url = song.cover_url.filter(|c| c.starts_with("https://"));
    let link = |p: PageRef| PageLink {
        site: p.site,
        id: p.id,
    };
    item.pages = Pages {
        artist: song.artist_page.map(link),
        release: song.release_page.map(link),
        artists: song
            .credits
            .into_iter()
            .map(|(text, page)| Credit {
                text,
                page: page.map(link),
            })
            .collect(),
    }
    .checked()
    .map(Box::new);
    item
}

impl Engine {
    /// Whether similar songs play on when a list runs out.
    pub async fn autoplay(&self) -> bool {
        self.state.lock().await.autoplay.on
    }

    pub async fn set_autoplay(&self, on: bool) -> Result<(), crate::engine::PlayError> {
        let mut st = self.state.lock().await;
        murmur_core::settings::set(&self.shared.db.conn(), KEY, &on)?;
        st.autoplay.on = on;
        if on {
            self.top_up_if_playing(&mut st);
        } else {
            if st.autoplay.waiting.is_some() {
                st.playing = false;
                st.loading = false;
            }
            st.autoplay.reset();
            if st.queue.drop_autoplay(false) {
                self.queue_changed(&mut st);
            }
        }
        let r = self.preload(&mut st).await;
        self.publish_player(&st);
        r
    }

    /// Takes out what Autoplay had waiting (search is off).
    pub(crate) async fn drop_autoplay(&self) {
        let mut st = self.state.lock().await;
        let mixed = st.queue.drop_suggested();
        if st.queue.drop_autoplay(false) || mixed {
            self.queue_changed(&mut st);
        }
    }

    pub(crate) fn top_up_if_playing(&self, st: &mut State) {
        if st.playing && st.loaded.is_some() && !st.loading {
            self.top_up(st);
        }
    }

    /// Asks for more songs when the queue is running low.
    pub(crate) fn top_up(&self, st: &mut State) {
        if st.plays_playlist() {
            return self.suggest(st);
        }
        let (user, waiting) = st.queue.ahead();
        if user < NEAR_THE_END && waiting < LOW {
            self.ask_for_more(st);
        }
    }

    /// The list just ran out with nothing waiting: play on when songs come.
    pub(crate) fn wait_for_autoplay(&self, st: &mut State, skipped: Option<SkippedView>) {
        if !self.ask_for_more(st) {
            return;
        }
        st.autoplay.waiting = st.queue.current().map(|i| i.uid);
        st.autoplay.skipped = skipped;
        // Shown as loading, with Pause to call it off.
        st.playing = true;
        st.loading = true;
    }

    /// Starts asking, unless Autoplay has no business here. True when an
    /// answer is coming.
    fn ask_for_more(&self, st: &mut State) -> bool {
        if self.shared.related.get().is_none() {
            return false;
        }
        let Some(current) = st.queue.current() else {
            return false;
        };
        // A playlist is what the user put in it: it ends where it ends.
        if !st.autoplay.on
            || st.plays_playlist()
            || st.queue.repeat != Repeat::Off
            || st.is_preview(current.uid)
        {
            return false;
        }
        // Like the song that's playing once Autoplay has taken over; before
        // that, like the one the user's list ends on.
        let from = if current.autoplay {
            current
        } else {
            &st.queue.items()[st.queue.user_end() - 1]
        };
        let seed = self.seed(from);
        self.fetch(st, seed)
    }

    /// Asks for songs like `seed`, unless that's already under way. True when
    /// an answer is coming.
    pub(crate) fn fetch(&self, st: &mut State, seed: Seed) -> bool {
        let epoch = st.autoplay.epoch;
        if st.autoplay.fetching == Some(epoch) {
            return true;
        }
        let Some(source) = self.shared.related.get() else {
            return false;
        };
        if seed.title.is_none() && seed.url.is_none() {
            return false;
        }
        st.autoplay.fetching = Some(epoch);
        let engine = self.clone();
        tokio::spawn(async move {
            let found = tokio::time::timeout(TIMEOUT, source.related(&seed)).await;
            let found = match found {
                Ok(Ok(songs)) => songs,
                // Offline, or the site said no: stop quietly.
                Ok(Err(e)) => {
                    tracing::info!("Autoplay found nothing: {e:#}");
                    Vec::new()
                }
                Err(_) => {
                    tracing::info!("Autoplay's search took too long");
                    Vec::new()
                }
            };
            engine.queue_related(epoch, found).await;
        });
        true
    }

    pub(crate) fn seed(&self, i: &Item) -> Seed {
        let url = match &i.source {
            Source::Stream { url } => Some(url.clone()),
            Source::Track { track_id } => tracks::get(&self.shared.db.conn(), *track_id)
                .ok()
                .flatten()
                .and_then(|t| t.source_url),
        };
        Seed {
            title: i.title.clone(),
            artist: i.artist.clone(),
            url,
            duration: i.duration,
        }
    }

    async fn queue_related(&self, epoch: u64, found: Vec<RelatedSong>) {
        let mut st = self.state.lock().await;
        if st.autoplay.fetching == Some(epoch) {
            st.autoplay.fetching = None;
        }
        if epoch != st.autoplay.epoch {
            return;
        }
        if st.plays_playlist() {
            return self.mix_in(&mut st, found).await;
        }
        let want = AHEAD.saturating_sub(st.queue.ahead().1);
        let items = pick(&self.shared.db.conn(), &st, found, want);
        let added = !items.is_empty();
        if added {
            st.queue.add_autoplay(items);
            self.queue_changed(&mut st);
            self.fetch_stream_info(&st);
        }
        let waiting = st.autoplay.waiting.take();
        let skipped = st.autoplay.skipped.take();
        if waiting.is_some() && waiting == st.queue.current().map(|i| i.uid) && st.loaded.is_none()
        {
            match st.queue.next_index() {
                Some(i) => {
                    if let Some(s) = skipped {
                        self.say_skipped(s);
                    }
                    st.queue.set_current_index(i);
                    st.position = 0.0;
                    self.queue_changed(&mut st);
                    if let Err(e) = self.load_current(&mut st, 0.0, true).await {
                        tracing::warn!("couldn't open Autoplay's song: {e}");
                    }
                    self.save_position(&mut st);
                }
                None => {
                    st.playing = false;
                    st.loading = false;
                }
            }
        } else if added {
            if let Err(e) = self.preload(&mut st).await {
                tracing::warn!("couldn't preload Autoplay's song: {e}");
            }
        }
        self.publish_player(&st);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upload_named_artist_and_title_is_the_same_song() {
        let mine = Known::new(None, Some("All I Need"), Some("Radiohead"));
        let upload = Known::new(None, Some("Radiohead - All I Need"), Some("noah2413"));
        let other = Known::new(None, Some("Radiohead - Nude"), Some("noah2413"));
        assert!(upload.same(&mine));
        assert!(!other.same(&mine));
    }
}
