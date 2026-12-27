//! The play queue: what plays now, what came before and what comes next.
//!
//! Pure data and rules, with no mpv and no database, so every operation can
//! be tested on its own. The engine owns one `Queue` and mirrors its current
//! and next item into mpv.
//!
//! Items before the current one are history (for "previous"); items after it
//! are "up next". Every item has a `uid` that stays the same while it's in
//! the queue, so the same song can be queued twice and still be told apart.

use serde::{Deserialize, Serialize};

pub type Uid = u64;

/// What an item plays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    /// A track in the library, played from its file.
    Track { track_id: i64 },
    /// A YouTube, YouTube Music or SoundCloud page, streamed through yt-dlp.
    /// Always a cleaned link (see `murmur_core::source_url`).
    Stream { url: String },
}

/// A page on a site that a queued song links to: an artist or a release.
/// Playback only keeps these for the UI and never follows them; the module
/// that shows those pages checks them again before using them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageLink {
    pub site: String,
    pub id: String,
}

impl PageLink {
    fn ok(&self) -> bool {
        matches!(self.site.as_str(), "youtube" | "soundcloud")
            && !self.id.is_empty()
            && self.id.len() <= 200
            && self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_/.".contains(c))
    }
}

/// One piece of a song's artist line ("JID", " & ", "Kenny Mason").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credit {
    pub text: String,
    #[serde(default)]
    pub page: Option<PageLink>,
}

/// The artist and release pages a queued song came with, so the player can
/// link to them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pages {
    #[serde(default)]
    pub artist: Option<PageLink>,
    #[serde(default)]
    pub release: Option<PageLink>,
    #[serde(default)]
    pub artists: Vec<Credit>,
}

impl Pages {
    /// Keeps only well-formed links; `None` when nothing is left.
    pub fn checked(self) -> Option<Pages> {
        let link = |l: Option<PageLink>| l.filter(PageLink::ok);
        let mut artists: Vec<Credit> = self
            .artists
            .into_iter()
            .take(20)
            .filter(|c| !c.text.is_empty() && c.text.chars().count() <= 200)
            .map(|c| Credit {
                text: c.text,
                page: link(c.page),
            })
            .collect();
        if !artists.iter().any(|c| c.page.is_some()) {
            artists.clear();
        }
        let p = Pages {
            artist: link(self.artist),
            release: link(self.release),
            artists,
        };
        (p != Pages::default()).then_some(p)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub uid: Uid,
    #[serde(flatten)]
    pub source: Source,
    pub title: Option<String>,
    pub artist: Option<String>,
    /// Seconds, once known.
    pub duration: Option<f64>,
    /// A stream's thumbnail on its site. Library tracks use their embedded
    /// cover (`/api/tracks/{id}/cover`) and leave this empty.
    pub cover_url: Option<String>,
    /// Where the song's title and artists link to, when it was queued from a
    /// place that knew.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages: Option<Box<Pages>>,
    /// Added by Autoplay, not by the user. These always wait after the
    /// user's own songs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub autoplay: bool,
    /// A similar song mixed into a shuffled playlist. It's in the queue only,
    /// never in the playlist.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suggested: bool,
}

impl Item {
    pub fn new(source: Source) -> Item {
        Item {
            uid: 0,
            source,
            title: None,
            artist: None,
            duration: None,
            cover_url: None,
            pages: None,
            autoplay: false,
            suggested: false,
        }
    }

    pub fn track_id(&self) -> Option<i64> {
        match self.source {
            Source::Track { track_id } => Some(track_id),
            Source::Stream { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueueError {
    #[error("that song isn't in the queue anymore")]
    NotFound,
    #[error("the song that's playing can't be removed; skip it instead")]
    IsCurrent,
}

/// What "previous" does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Previous {
    /// Go back to the start of the current song.
    Restart,
    /// Play the item at this index.
    Go(usize),
}

/// More than this many seconds into a song, "previous" restarts it.
pub const RESTART_THRESHOLD: f64 = 3.0;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Queue {
    items: Vec<Item>,
    current: Option<usize>,
    next_uid: Uid,
    /// The order before shuffle was turned on, so turning it off restores it.
    /// `Some` exactly while shuffle is on.
    unshuffled: Option<Vec<Uid>>,
    pub repeat: Repeat,
}

impl Queue {
    pub fn new() -> Queue {
        Queue {
            next_uid: 1,
            ..Default::default()
        }
    }

    /// Rebuilds a saved queue. Unknown or missing parts fall back safely.
    pub fn restore(
        items: Vec<Item>,
        current_uid: Option<Uid>,
        unshuffled: Option<Vec<Uid>>,
        repeat: Repeat,
    ) -> Queue {
        let next_uid = items.iter().map(|i| i.uid).max().unwrap_or(0) + 1;
        let current = current_uid
            .and_then(|u| items.iter().position(|i| i.uid == u))
            .or(if items.is_empty() { None } else { Some(0) });
        let unshuffled = unshuffled.map(|order| {
            let mut order: Vec<Uid> = order
                .into_iter()
                .filter(|u| items.iter().any(|i| i.uid == *u))
                .collect();
            for i in &items {
                if !order.contains(&i.uid) {
                    order.push(i.uid);
                }
            }
            order
        });
        Queue {
            items,
            current,
            next_uid,
            unshuffled,
            repeat,
        }
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn current_index(&self) -> Option<usize> {
        self.current
    }

    pub fn current(&self) -> Option<&Item> {
        self.current.and_then(|i| self.items.get(i))
    }

    pub fn get(&self, uid: Uid) -> Option<&Item> {
        self.items.iter().find(|i| i.uid == uid)
    }

    pub fn get_mut(&mut self, uid: Uid) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.uid == uid)
    }

    pub fn items_mut(&mut self) -> impl Iterator<Item = &mut Item> {
        self.items.iter_mut()
    }

    pub fn shuffle(&self) -> bool {
        self.unshuffled.is_some()
    }

    /// The order to restore when shuffle goes off, while it's on.
    pub fn unshuffled(&self) -> Option<&[Uid]> {
        self.unshuffled.as_deref()
    }

    fn index_of(&self, uid: Uid) -> Option<usize> {
        self.items.iter().position(|i| i.uid == uid)
    }

    fn current_uid(&self) -> Option<Uid> {
        self.current().map(|i| i.uid)
    }

    fn stamp(&mut self, items: Vec<Item>) -> Vec<Item> {
        items
            .into_iter()
            .map(|mut i| {
                i.uid = self.next_uid;
                self.next_uid += 1;
                i
            })
            .collect()
    }

    /// Replaces the whole queue and makes `start` current. With shuffle on,
    /// the chosen song plays first and the rest follow in random order.
    pub fn replace(&mut self, items: Vec<Item>, start: usize, rng: &mut Rng) {
        let items = self.stamp(items);
        if items.is_empty() {
            self.items.clear();
            self.current = None;
            if self.unshuffled.is_some() {
                self.unshuffled = Some(Vec::new());
            }
            return;
        }
        let start = start.min(items.len() - 1);
        self.items = items;
        self.current = Some(start);
        if self.unshuffled.is_some() {
            self.unshuffled = Some(self.items.iter().map(|i| i.uid).collect());
            self.mix(rng);
        }
    }

    /// Puts `item` where the current song is and makes it current; the rest of
    /// the queue stays as it was. Returns its id.
    pub fn play_instead(&mut self, mut item: Item) -> Uid {
        item.uid = self.next_uid;
        self.next_uid += 1;
        let uid = item.uid;
        match self.current {
            Some(i) => {
                let old = std::mem::replace(&mut self.items[i], item).uid;
                for u in self.unshuffled.iter_mut().flatten() {
                    if *u == old {
                        *u = uid;
                    }
                }
            }
            None => {
                self.items.push(item);
                self.current = Some(self.items.len() - 1);
                if let Some(order) = &mut self.unshuffled {
                    order.push(uid);
                }
            }
        }
        uid
    }

    /// Inserts right after the current item ("play next"). Returns true when
    /// the queue was empty, so the first added item became current.
    pub fn play_next(&mut self, items: Vec<Item>) -> bool {
        let items = self.stamp(items);
        let uids: Vec<Uid> = items.iter().map(|i| i.uid).collect();
        let at = self.current.map_or(0, |c| c + 1);
        let after = self.current_uid();
        self.items.splice(at..at, items);
        if let Some(order) = &mut self.unshuffled {
            let pos = after
                .and_then(|u| order.iter().position(|x| *x == u))
                .map_or(0, |p| p + 1);
            order.splice(pos..pos, uids);
        }
        self.fill_current()
    }

    /// Appends to the end ("add to queue"). Returns true when the queue was
    /// empty, so the first added item became current.
    pub fn add(&mut self, items: Vec<Item>) -> bool {
        let items = self.stamp(items);
        if let Some(order) = &mut self.unshuffled {
            order.extend(items.iter().map(|i| i.uid));
        }
        let at = self.user_end();
        self.items.splice(at..at, items);
        self.fill_current()
    }

    /// Adds the rest of a list that started playing before it was all read.
    /// With shuffle on they're mixed in among the upcoming songs (never
    /// ahead of the very next one), and go to the end of the unshuffled order.
    pub fn add_rest(&mut self, items: Vec<Item>, rng: &mut Rng) -> bool {
        if self.unshuffled.is_none() {
            return self.add(items);
        }
        let items = self.stamp(items);
        if let Some(order) = &mut self.unshuffled {
            order.extend(items.iter().map(|i| i.uid));
        }
        let end = self.user_end();
        let from = self.current.map_or(0, |c| c + 2).min(end);
        let mut upcoming: Vec<Item> = self.items.drain(from..end).collect();
        for item in items {
            let at = rng.below(upcoming.len() + 1);
            upcoming.insert(at, item);
        }
        self.items.splice(from..from, upcoming);
        self.fill_current()
    }

    /// Where the user's songs end and Autoplay's upcoming ones begin.
    pub fn user_end(&self) -> usize {
        let from = self.current.map_or(0, |c| c + 1);
        self.items[from.min(self.items.len())..]
            .iter()
            .position(|i| i.autoplay)
            .map_or(self.items.len(), |p| from + p)
    }

    /// Upcoming songs: the user's, and Autoplay's.
    pub fn ahead(&self) -> (usize, usize) {
        let from = self.current.map_or(0, |c| c + 1).min(self.items.len());
        let user = self.user_end() - from;
        (user, self.items.len() - from - user)
    }

    /// Puts Autoplay's songs after everything else.
    pub fn add_autoplay(&mut self, items: Vec<Item>) {
        let mut items = self.stamp(items);
        items.iter_mut().for_each(|i| i.autoplay = true);
        if let Some(order) = &mut self.unshuffled {
            order.extend(items.iter().map(|i| i.uid));
        }
        self.items.extend(items);
        self.fill_current();
    }

    /// Upcoming suggested songs, and how many of the user's come after the
    /// last of them.
    pub fn suggested_ahead(&self) -> (usize, usize) {
        let from = self.current.map_or(0, |c| c + 1).min(self.items.len());
        let upcoming = &self.items[from..self.user_end().max(from)];
        let count = upcoming.iter().filter(|i| i.suggested).count();
        let after = upcoming.iter().rev().take_while(|i| !i.suggested).count();
        (count, after)
    }

    /// Mixes suggestions into what's coming, one after every `every` of the
    /// user's songs. A list too short for that gets one at its end.
    pub fn add_suggested(&mut self, items: Vec<Item>, every: usize) {
        if self.current.is_none() {
            return;
        }
        let (mut count, after) = self.suggested_ahead();
        let mut at = self.user_end() - after;
        for mut item in self.stamp(items) {
            let end = self.user_end();
            let next = if at + every <= end {
                at + every
            } else if count == 0 && at < end {
                end
            } else {
                break;
            };
            item.suggested = true;
            if let Some(order) = &mut self.unshuffled {
                order.push(item.uid);
            }
            self.items.insert(next, item);
            at = next + 1;
            count += 1;
        }
    }

    /// Takes out the upcoming suggested songs. True when any went.
    pub fn drop_suggested(&mut self) -> bool {
        let from = self.current.map_or(0, |c| c + 1).min(self.items.len());
        let gone: Vec<Uid> = self.items[from..]
            .iter()
            .filter(|i| i.suggested)
            .map(|i| i.uid)
            .collect();
        for uid in &gone {
            let _ = self.remove(*uid);
        }
        !gone.is_empty()
    }

    /// Takes out Autoplay's upcoming songs (`played` too: every one but the
    /// current song). True when any went.
    pub fn drop_autoplay(&mut self, played: bool) -> bool {
        let current = self.current_uid();
        let from = self.current.map_or(0, |c| c + 1);
        let gone: Vec<Uid> = self
            .items
            .iter()
            .enumerate()
            .filter(|(i, x)| x.autoplay && Some(x.uid) != current && (played || *i >= from))
            .map(|(_, x)| x.uid)
            .collect();
        for uid in &gone {
            let _ = self.remove(*uid);
        }
        !gone.is_empty()
    }

    /// Keeps the user's upcoming songs ahead of Autoplay's.
    fn settle(&mut self) {
        let from = self.current.map_or(0, |c| c + 1);
        if from < self.items.len() {
            // Stable: each group keeps its own order.
            self.items[from..].sort_by_key(|i| i.autoplay);
        }
    }

    /// Inserts at index `at` of the queue, never before the item that's
    /// playing (so it lands in "up next"); past the end means last. Puts
    /// removed songs back where they were (undo). Returns true when the queue
    /// was empty, so the first added item became current.
    pub fn insert_at(&mut self, at: usize, items: Vec<Item>) -> bool {
        let items = self.stamp(items);
        let uids: Vec<Uid> = items.iter().map(|i| i.uid).collect();
        let first = self.current.map_or(0, |c| c + 1);
        let end = self.user_end().max(first);
        // Autoplay's songs go back among Autoplay's, the user's among theirs.
        let at = if items.first().is_some_and(|i| i.autoplay) {
            at.max(end)
        } else {
            at.min(end)
        };
        let at = at.max(first).min(self.items.len());
        self.items.splice(at..at, items);
        if let Some(order) = &mut self.unshuffled {
            order.extend(uids);
        }
        self.fill_current()
    }

    fn fill_current(&mut self) -> bool {
        if self.current.is_none() && !self.items.is_empty() {
            self.current = Some(0);
            return true;
        }
        false
    }

    pub fn remove(&mut self, uid: Uid) -> Result<(), QueueError> {
        let idx = self.index_of(uid).ok_or(QueueError::NotFound)?;
        if Some(idx) == self.current {
            return Err(QueueError::IsCurrent);
        }
        self.items.remove(idx);
        if let Some(c) = self.current {
            if idx < c {
                self.current = Some(c - 1);
            }
        }
        if let Some(order) = &mut self.unshuffled {
            order.retain(|u| *u != uid);
        }
        Ok(())
    }

    /// Moves an item so it ends up at index `to` (clamped to the queue).
    ///
    /// `autoplay` says which part of up next it was dropped in, which matters
    /// where the two meet: an Autoplay song dropped among the user's becomes
    /// theirs; the user's songs never go among Autoplay's. Left out, the
    /// place decides, and at the meeting point the song stays what it was.
    pub fn move_to(
        &mut self,
        uid: Uid,
        to: usize,
        autoplay: Option<bool>,
    ) -> Result<(), QueueError> {
        let from = self.index_of(uid).ok_or(QueueError::NotFound)?;
        let current = self.current_uid();
        let mut item = self.items.remove(from);
        self.current = current.and_then(|u| self.index_of(u));
        let mut to = to.min(self.items.len());
        if Some(uid) != current {
            let end = self.user_end();
            let among_autoplay = autoplay.unwrap_or(match to.cmp(&end) {
                std::cmp::Ordering::Less => false,
                std::cmp::Ordering::Equal => item.autoplay,
                std::cmp::Ordering::Greater => true,
            });
            // Songs already played don't change what they are.
            let played = self.current.is_some_and(|c| to <= c);
            if !played {
                item.autoplay &= among_autoplay;
                to = if item.autoplay {
                    to.max(end)
                } else {
                    to.min(end)
                };
            }
        }
        self.items.insert(to, item);
        self.current = current.and_then(|u| self.index_of(u));
        self.settle();
        Ok(())
    }

    /// Removes everything except the item that's playing and Autoplay's
    /// upcoming songs, which aren't the user's to clear (the switch in
    /// Settings is).
    pub fn clear(&mut self) {
        match self.current.map(|c| self.items[c].clone()) {
            Some(cur) => {
                let autoplay = self.items.split_off(self.user_end());
                self.items = vec![cur];
                self.items.extend(autoplay);
                self.current = Some(0);
            }
            None => self.items.clear(),
        }
        if self.unshuffled.is_some() {
            self.unshuffled = Some(self.items.iter().map(|i| i.uid).collect());
        }
    }

    /// Makes the item current. False when it isn't in the queue.
    pub fn jump(&mut self, uid: Uid) -> bool {
        let Some(mut i) = self.index_of(uid) else {
            return false;
        };
        // Picking one of Autoplay's songs doesn't skip the user's: it plays
        // now and theirs still come next.
        if let Some(c) = self.current {
            let end = self.user_end();
            if self.items[i].autoplay && i > c && end > c + 1 {
                let item = self.items.remove(i);
                self.items.insert(c + 1, item);
                i = c + 1;
            }
        }
        self.current = Some(i);
        self.settle();
        true
    }

    pub fn set_current_index(&mut self, idx: usize) {
        if idx < self.items.len() {
            self.current = Some(idx);
            self.settle();
        }
    }

    /// Shuffle on: the current song stays first and everything else follows
    /// in random order. Off: back to the order from before, with the current
    /// song where it was.
    pub fn set_shuffle(&mut self, on: bool, rng: &mut Rng) {
        if on == self.shuffle() {
            return;
        }
        if on {
            self.unshuffled = Some(self.items.iter().map(|i| i.uid).collect());
            self.mix(rng);
        } else {
            let mut order = self.unshuffled.take().unwrap_or_default();
            self.settle_suggested(&mut order);
            let current = self.current_uid();
            let mut items = std::mem::take(&mut self.items);
            let mut sorted = Vec::with_capacity(items.len());
            for uid in order {
                if let Some(p) = items.iter().position(|i| i.uid == uid) {
                    sorted.push(items.swap_remove(p));
                }
            }
            sorted.extend(items);
            self.items = sorted;
            self.current = current.and_then(|u| self.index_of(u));
            self.settle();
        }
    }

    /// Suggestions have no place in the playlist's own order, so going back
    /// to it takes them out, played ones too. One that's playing stays,
    /// after the playlist song it followed.
    fn settle_suggested(&mut self, order: &mut Vec<Uid>) {
        let current = self.current_uid();
        let gone: Vec<Uid> = self
            .items
            .iter()
            .filter(|i| i.suggested && Some(i.uid) != current)
            .map(|i| i.uid)
            .collect();
        for uid in gone {
            let _ = self.remove(uid);
        }
        order.retain(|u| self.index_of(*u).is_some());
        let Some(c) = self.current.filter(|c| self.items[*c].suggested) else {
            return;
        };
        let uid = self.items[c].uid;
        order.retain(|u| *u != uid);
        let at = self.items[..c]
            .last()
            .and_then(|before| order.iter().position(|u| *u == before.uid))
            .map_or(0, |p| p + 1);
        order.insert(at, uid);
    }

    /// Current item first, the rest in random order. Autoplay's songs keep
    /// their own order and place: played ones before, upcoming ones after.
    /// While one of them plays, the user's list is over, so only what they
    /// added since is mixed.
    fn mix(&mut self, rng: &mut Rng) {
        let Some(c) = self.current else {
            rng.shuffle(&mut self.items);
            return;
        };
        if self.items[c].autoplay {
            let end = self.user_end();
            rng.shuffle(&mut self.items[c + 1..end]);
            return;
        }
        let upcoming = self.items.split_off(self.user_end());
        let cur = self.items.remove(c);
        let (mut mixed, rest): (Vec<Item>, Vec<Item>) = std::mem::take(&mut self.items)
            .into_iter()
            .partition(|i| i.autoplay);
        let at = mixed.len();
        mixed.push(cur);
        let mut rest = rest;
        rng.shuffle(&mut rest);
        mixed.extend(rest);
        mixed.extend(upcoming);
        self.items = mixed;
        self.current = Some(at);
    }

    /// The item after the current one, wrapping around when repeat is "all".
    /// Repeat "one" doesn't apply here: skipping forward always moves on.
    pub fn next_index(&self) -> Option<usize> {
        let c = self.current?;
        if c + 1 < self.items.len() {
            Some(c + 1)
        } else if self.repeat == Repeat::All && !self.items.is_empty() {
            Some(0)
        } else {
            None
        }
    }

    /// What plays when the current song ends by itself: with repeat "one",
    /// the same song again.
    pub fn follow_on(&self) -> Option<usize> {
        if self.repeat == Repeat::One {
            return self.current;
        }
        self.next_index()
    }

    fn previous_index(&self) -> Option<usize> {
        let c = self.current?;
        if c > 0 {
            Some(c - 1)
        } else if self.repeat == Repeat::All && self.items.len() > 1 {
            Some(self.items.len() - 1)
        } else {
            None
        }
    }

    /// "Previous": restarts the song when more than three seconds in, or at
    /// the start of the queue; otherwise goes to the song before.
    pub fn previous(&self, position: f64) -> Previous {
        if position > RESTART_THRESHOLD {
            return Previous::Restart;
        }
        match self.previous_index() {
            Some(i) => Previous::Go(i),
            None => Previous::Restart,
        }
    }
}

/// A small random generator for shuffling (xorshift). Shuffle needs to feel
/// random, not be cryptographic.
pub struct Rng(u64);

impl Rng {
    pub fn seeded(seed: u64) -> Rng {
        Rng(seed.max(1))
    }

    pub fn from_time() -> Rng {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Rng::seeded(nanos ^ 0x9E37_79B9_7F4A_7C15)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// A number below `n` (not 0).
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// Fisher–Yates.
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: i64) -> Item {
        Item::new(Source::Track { track_id: id })
    }

    fn tracks(ids: &[i64]) -> Vec<Item> {
        ids.iter().map(|i| track(*i)).collect()
    }

    fn ids(q: &Queue) -> Vec<i64> {
        q.items().iter().map(|i| i.track_id().unwrap()).collect()
    }

    fn current_id(q: &Queue) -> Option<i64> {
        q.current().and_then(|i| i.track_id())
    }

    fn uid_of(q: &Queue, id: i64) -> Uid {
        q.items()
            .iter()
            .find(|i| i.track_id() == Some(id))
            .unwrap()
            .uid
    }

    fn queue(ids: &[i64], start: usize) -> Queue {
        let mut q = Queue::new();
        q.replace(tracks(ids), start, &mut Rng::seeded(1));
        q
    }

    #[test]
    fn the_rest_of_a_list_is_mixed_in_when_shuffled() {
        let mut q = queue(&[1, 2, 3], 0);
        q.set_shuffle(true, &mut Rng::seeded(3));
        let next = ids(&q)[1];
        q.add_rest(tracks(&[4, 5, 6, 7, 8, 9]), &mut Rng::seeded(5));
        // The current and the next song stay; the new ones aren't all last.
        assert_eq!(ids(&q)[..2], [1, next]);
        assert_eq!(current_id(&q), Some(1));
        let mut all = ids(&q);
        assert!(all[2..].iter().position(|i| *i >= 4) < Some(2));
        assert_ne!(all[3..], [4, 5, 6, 7, 8, 9]);
        all.sort();
        assert_eq!(all, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
        // Shuffle off puts the list back in its own order.
        q.set_shuffle(false, &mut Rng::seeded(1));
        assert_eq!(ids(&q), [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn suggestions_go_between_the_owners_songs() {
        let mut q = queue(&[1, 2, 3, 4, 5, 6, 7, 8], 0);
        q.add_suggested(tracks(&[91, 92, 93]), 3);
        assert_eq!(ids(&q), [1, 2, 3, 4, 91, 5, 6, 7, 92, 8]);
        assert_eq!(q.suggested_ahead(), (2, 1));
        assert!(q.drop_suggested());
        assert_eq!(ids(&q), [1, 2, 3, 4, 5, 6, 7, 8]);

        // Too short for one between: one at the end, and no more.
        let mut q = queue(&[1, 2], 0);
        q.add_suggested(tracks(&[91, 92]), 3);
        assert_eq!(ids(&q), [1, 2, 91]);
        q.add_suggested(tracks(&[93]), 3);
        assert_eq!(ids(&q), [1, 2, 91]);
    }

    #[test]
    fn unshuffling_leaves_no_suggestion_to_end_on_or_replay() {
        // The suggestion playing, then the playlist song after it.
        for past in [0, 1] {
            let mut q = queue(&[1, 2, 3, 4, 5, 6, 7, 8], 0);
            q.set_shuffle(true, &mut Rng::seeded(7));
            q.add_suggested(tracks(&[91, 92]), 3);
            let at = ids(&q).iter().position(|i| *i == 91).unwrap();
            let before = ids(&q)[at - 1];
            q.set_current_index(at + past);
            let playing = current_id(&q).unwrap();
            q.drop_suggested();
            q.set_shuffle(false, &mut Rng::seeded(7));

            let mut expected = vec![1, 2, 3, 4, 5, 6, 7, 8];
            if past == 0 {
                let after = expected.iter().position(|i| *i == before).unwrap();
                expected.insert(after + 1, 91);
            }
            assert_eq!(ids(&q), expected);
            assert_eq!(current_id(&q), Some(playing));
        }
    }

    #[test]
    fn replace_starts_at_the_chosen_song() {
        let q = queue(&[1, 2, 3], 1);
        assert_eq!(ids(&q), [1, 2, 3]);
        assert_eq!(current_id(&q), Some(2));
        let uids: Vec<_> = q.items().iter().map(|i| i.uid).collect();
        assert!(uids.windows(2).all(|w| w[0] != w[1]), "uids are unique");
    }

    #[test]
    fn play_instead_takes_the_current_songs_place() {
        let mut q = queue(&[1, 2, 3], 1);
        let uid = q.play_instead(Item::new(Source::Track { track_id: 9 }));
        assert_eq!(ids(&q), [1, 9, 3]);
        assert_eq!(q.current().map(|i| i.uid), Some(uid));

        let mut empty = Queue::new();
        empty.play_instead(Item::new(Source::Track { track_id: 9 }));
        assert_eq!(current_id(&empty), Some(9));
    }

    #[test]
    fn play_next_goes_right_after_the_current_song() {
        let mut q = queue(&[1, 2, 3], 0);
        q.play_next(tracks(&[9, 8]));
        assert_eq!(ids(&q), [1, 9, 8, 2, 3]);
        assert_eq!(current_id(&q), Some(1));
    }

    #[test]
    fn add_goes_to_the_end_and_fills_an_empty_queue() {
        let mut q = Queue::new();
        assert!(q.add(tracks(&[1])));
        assert_eq!(current_id(&q), Some(1));
        assert!(!q.add(tracks(&[2])));
        assert_eq!(ids(&q), [1, 2]);
        assert_eq!(current_id(&q), Some(1));
    }

    #[test]
    fn the_same_song_can_be_queued_twice() {
        let mut q = queue(&[1], 0);
        q.add(tracks(&[1]));
        assert_eq!(ids(&q), [1, 1]);
        assert_ne!(q.items()[0].uid, q.items()[1].uid);
    }

    #[test]
    fn remove_keeps_the_current_song_and_refuses_to_remove_it() {
        let mut q = queue(&[1, 2, 3, 4], 2);
        q.remove(uid_of(&q, 1)).unwrap();
        assert_eq!(ids(&q), [2, 3, 4]);
        assert_eq!(current_id(&q), Some(3));
        assert_eq!(q.remove(uid_of(&q, 3)), Err(QueueError::IsCurrent));
        assert_eq!(q.remove(999), Err(QueueError::NotFound));
    }

    #[test]
    fn reorder_follows_the_current_song() {
        let mut q = queue(&[1, 2, 3, 4], 1);
        q.move_to(uid_of(&q, 4), 0, None).unwrap();
        assert_eq!(ids(&q), [4, 1, 2, 3]);
        assert_eq!(current_id(&q), Some(2));
        q.move_to(uid_of(&q, 2), 99, None).unwrap();
        assert_eq!(ids(&q), [4, 1, 3, 2]);
        assert_eq!(q.current_index(), Some(3));
    }

    #[test]
    fn clear_keeps_only_the_current_song() {
        let mut q = queue(&[1, 2, 3], 1);
        q.clear();
        assert_eq!(ids(&q), [2]);
        assert_eq!(current_id(&q), Some(2));
        let mut empty = Queue::new();
        empty.clear();
        assert!(empty.is_empty());
    }

    #[test]
    fn shuffle_keeps_the_current_song_first_and_off_restores_the_order() {
        let ids_in: Vec<i64> = (1..=20).collect();
        let mut q = queue(&ids_in, 4);
        q.set_shuffle(true, &mut Rng::seeded(7));
        assert!(q.shuffle());
        assert_eq!(current_id(&q), Some(5));
        assert_eq!(q.current_index(), Some(0));
        let mut sorted = ids(&q);
        assert_ne!(sorted, ids_in, "order changed");
        sorted.sort();
        assert_eq!(sorted, ids_in, "same songs");

        // Changes made while shuffled are kept when it goes off.
        q.play_next(tracks(&[100]));
        q.add(tracks(&[200]));
        q.remove(uid_of(&q, 1)).unwrap();
        q.set_shuffle(false, &mut Rng::seeded(7));
        let mut expected: Vec<i64> = (2..=5).collect();
        expected.push(100);
        expected.extend(6..=20);
        expected.push(200);
        assert_eq!(ids(&q), expected);
        assert_eq!(current_id(&q), Some(5));
    }

    #[test]
    fn playing_a_list_with_shuffle_on_starts_with_the_chosen_song() {
        let mut q = queue(&[1, 2, 3], 0);
        q.set_shuffle(true, &mut Rng::seeded(3));
        q.replace(tracks(&[10, 11, 12, 13, 14, 15]), 3, &mut Rng::seeded(3));
        assert_eq!(current_id(&q), Some(13));
        assert_eq!(q.current_index(), Some(0));
        q.set_shuffle(false, &mut Rng::seeded(3));
        assert_eq!(ids(&q), [10, 11, 12, 13, 14, 15]);
        assert_eq!(q.current_index(), Some(3));
    }

    #[test]
    fn repeat_modes() {
        let mut q = queue(&[1, 2], 1);
        assert_eq!(q.next_index(), None);
        assert_eq!(q.follow_on(), None);
        q.repeat = Repeat::All;
        assert_eq!(q.next_index(), Some(0));
        assert_eq!(q.follow_on(), Some(0));
        q.repeat = Repeat::One;
        assert_eq!(q.follow_on(), Some(1), "the same song again");
        assert_eq!(q.next_index(), None, "skipping still moves on");
    }

    #[test]
    fn previous_restarts_after_three_seconds() {
        let q = queue(&[1, 2, 3], 1);
        assert_eq!(q.previous(3.5), Previous::Restart);
        assert_eq!(q.previous(3.0), Previous::Go(0));
        assert_eq!(q.previous(0.2), Previous::Go(0));
    }

    #[test]
    fn previous_at_the_start_restarts_unless_repeating_all() {
        let mut q = queue(&[1, 2, 3], 0);
        assert_eq!(q.previous(0.0), Previous::Restart);
        q.repeat = Repeat::All;
        assert_eq!(q.previous(0.0), Previous::Go(2));
    }

    #[test]
    fn restore_rebuilds_the_saved_queue() {
        let q = queue(&[1, 2, 3], 2);
        let items = q.items().to_vec();
        let r = Queue::restore(items.clone(), Some(items[2].uid), None, Repeat::All);
        assert_eq!(ids(&r), [1, 2, 3]);
        assert_eq!(current_id(&r), Some(3));
        assert_eq!(r.repeat, Repeat::All);
        // New items never reuse a saved uid.
        let mut r = r;
        r.add(tracks(&[4]));
        let max_old = items.iter().map(|i| i.uid).max().unwrap();
        assert!(r.items()[3].uid > max_old);
    }

    fn auto(q: &Queue) -> Vec<i64> {
        q.items()
            .iter()
            .filter(|i| i.autoplay)
            .map(|i| i.track_id().unwrap())
            .collect()
    }

    #[test]
    fn the_owners_songs_always_come_before_autoplays() {
        let mut q = queue(&[1, 2], 0);
        q.add_autoplay(tracks(&[91, 92]));
        assert_eq!(q.ahead(), (1, 2));
        q.add(tracks(&[3]));
        q.play_next(tracks(&[4]));
        assert_eq!(ids(&q), [1, 4, 2, 3, 91, 92]);
        // Undoing a removal keeps each in its own part.
        q.insert_at(99, tracks(&[5]));
        assert_eq!(ids(&q), [1, 4, 2, 3, 5, 91, 92]);
        let mut back = track(93);
        back.autoplay = true;
        q.insert_at(0, vec![back]);
        assert_eq!(ids(&q), [1, 4, 2, 3, 5, 93, 91, 92]);
        assert_eq!(auto(&q), [93, 91, 92]);
    }

    #[test]
    fn dragging_between_the_two_parts_of_up_next() {
        let mut q = queue(&[1, 2, 3], 0);
        q.add_autoplay(tracks(&[91, 92]));
        // The user's songs never go among Autoplay's.
        q.move_to(uid_of(&q, 2), 4, None).unwrap();
        assert_eq!(ids(&q), [1, 3, 2, 91, 92]);
        // At the meeting point a song stays what it was.
        q.move_to(uid_of(&q, 92), 3, Some(true)).unwrap();
        assert_eq!(ids(&q), [1, 3, 2, 92, 91]);
        assert_eq!(auto(&q), [92, 91]);
        // Dropped among the user's songs, it becomes theirs.
        q.move_to(uid_of(&q, 91), 3, Some(false)).unwrap();
        assert_eq!(ids(&q), [1, 3, 2, 91, 92]);
        assert_eq!(auto(&q), [92]);
        q.move_to(uid_of(&q, 92), 1, None).unwrap();
        assert!(auto(&q).is_empty());
    }

    #[test]
    fn clear_and_jump_leave_each_part_alone() {
        let mut q = queue(&[1, 2, 3], 0);
        q.add_autoplay(tracks(&[91, 92, 93]));
        // Picking an Autoplay song doesn't skip the user's.
        assert!(q.jump(uid_of(&q, 92)));
        assert_eq!(current_id(&q), Some(92));
        assert_eq!(ids(&q), [1, 92, 2, 3, 91, 93]);
        q.clear();
        assert_eq!(ids(&q), [92, 91, 93]);
        assert!(q.drop_autoplay(false));
        assert_eq!(ids(&q), [92]);
    }

    #[test]
    fn shuffle_leaves_autoplays_songs_at_the_end() {
        let mut q = queue(&[1, 2, 3, 4, 5, 6], 0);
        q.add_autoplay(tracks(&[91, 92]));
        q.set_shuffle(true, &mut Rng::seeded(7));
        assert_eq!(ids(&q)[6..], [91, 92]);
        q.set_shuffle(false, &mut Rng::seeded(7));
        assert_eq!(ids(&q), [1, 2, 3, 4, 5, 6, 91, 92]);
        // While Autoplay plays, the finished list isn't mixed back in.
        q.jump(uid_of(&q, 6));
        q.set_current_index(6);
        q.set_shuffle(true, &mut Rng::seeded(7));
        assert_eq!(ids(&q), [1, 2, 3, 4, 5, 6, 91, 92]);
    }
}
