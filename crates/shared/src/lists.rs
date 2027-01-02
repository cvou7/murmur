//! Keeps each shared playlist and the ordinary playlist it shows as in step.
//!
//! Everything goes through [`Lists::step`], one transaction: what the user
//! changed in the playlist is turned into signed changes first, then others'
//! changes come in, then the playlist is written to match. So a change made
//! here is never lost to one arriving at the same moment.
//!
//! Others' changes can only reach the one playlist they're about, through
//! [`murmur_core::shared_lists`]. A song they add is a link or a name.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use iroh::{PublicKey, SecretKey};
use murmur_core::shared_lists::{Limits, Listing, Playlists, SharedListsSlot, SongRef};
use murmur_core::{merge, tracks, Database};
use rusqlite::Connection;

use crate::code::Code;
use crate::ops::{self, Body, Checked, ListId, Op, Role, Song};
use crate::order;
use crate::state::{Member, State};
use crate::store::{self, Here, List, Request, Status};

/// How long an invite code works.
pub const CODE_DAYS: u64 = 7;
const MAX_NAME: usize = 40;
/// Longest playlist that can be shared.
const MAX_SHARED: usize = 5000;
const TOO_LONG: Error = Error::Refused("That playlist is too long to share.");

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Refused(&'static str),
    #[error("{0}")]
    NotFound(&'static str),
    #[error(transparent)]
    Failed(#[from] anyhow::Error),
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Failed(e.into())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[derive(Clone)]
pub struct Lists {
    db: Arc<Database>,
    slot: SharedListsSlot,
}

/// A list as it stands after a step.
#[derive(Debug, Clone)]
pub struct View {
    pub list: List,
    pub state: State,
    pub changed: bool,
}

/// Who a list should be exchanged with.
#[derive(Debug, Clone)]
pub struct Target {
    pub list: ListId,
    pub root: String,
    pub status: Status,
    pub people: Vec<PublicKey>,
}

impl Lists {
    pub fn new(db: Arc<Database>, slot: SharedListsSlot) -> anyhow::Result<Lists> {
        db.migrate(crate::NAME, store::MIGRATIONS)?;
        let l = Lists { db, slot };
        l.refresh_limits()?;
        Ok(l)
    }

    pub fn slot(&self) -> &SharedListsSlot {
        &self.slot
    }

    fn playlists(&self) -> Result<Arc<dyn Playlists>> {
        self.slot.playlists().ok_or(Error::Refused(
            "Shared playlists need the playlists module.",
        ))
    }

    pub fn me(&self) -> Result<Option<(SecretKey, String)>> {
        Ok(store::me(&self.db.conn())?)
    }

    /// The name friends see. Also what makes this Murmur's identity.
    pub fn set_name(&self, name: &str) -> Result<SecretKey> {
        let name = ops::tidy_name(name, MAX_NAME);
        if name.is_empty() {
            return Err(Error::Refused("Type the name your friends will see."));
        }
        Ok(store::set_me(&self.db.conn(), &name)?)
    }

    fn identity(conn: &Connection) -> Result<(SecretKey, String)> {
        store::me(conn)?.ok_or(Error::Refused("Type the name your friends will see."))
    }

    pub fn all(&self) -> Result<Vec<View>> {
        let conn = self.db.conn();
        let lists = store::lists(&conn)?;
        lists
            .into_iter()
            .map(|list| {
                Ok(View {
                    state: store::state(&conn, &list)?,
                    list,
                    changed: false,
                })
            })
            .collect()
    }

    pub fn get(&self, id: &ListId) -> Result<Option<View>> {
        let conn = self.db.conn();
        let Some(list) = store::list(&conn, id)? else {
            return Ok(None);
        };
        Ok(Some(View {
            state: store::state(&conn, &list)?,
            list,
            changed: false,
        }))
    }

    /// The list a playlist is shared as, while it is.
    pub fn of_playlist(&self, playlist: i64) -> Result<Option<ListId>> {
        Ok(store::lists(&self.db.conn())?
            .into_iter()
            .find(|l| l.playlist == Some(playlist) && l.status == Status::On)
            .map(|l| l.id))
    }

    /// Starts sharing an ordinary playlist. The user becomes its owner.
    pub fn share(&self, playlist: i64) -> Result<ListId> {
        if let Some(id) = self.of_playlist(playlist)? {
            return Ok(id);
        }
        let api = self.playlists()?;
        let id = {
            let mut conn = self.db.conn();
            let tx = conn.transaction()?;
            let (me, _) = Self::identity(&tx)?;
            let now_is = api
                .read(&tx, playlist)?
                .ok_or(Error::NotFound("That playlist is gone."))?;
            if now_is.tracks.len() > MAX_SHARED {
                return Err(TOO_LONG);
            }
            // One that ended before starts over as a new list.
            for l in store::lists(&tx)? {
                if l.playlist == Some(playlist) {
                    store::set_status(&tx, &l.id, l.status, None)?;
                }
            }
            let mut nonce = [0; 16];
            nonce.copy_from_slice(&SecretKey::generate().to_bytes()[..16]);
            let id = ListId::new(&me.public(), &nonce);
            store::insert(
                &tx,
                &List {
                    id,
                    owner: me.public(),
                    nonce,
                    playlist: Some(playlist),
                    status: Status::On,
                    request: None,
                },
            )?;
            tx.commit()?;
            id
        };
        self.step(&id, |_, _, _| Ok(()))?;
        Ok(id)
    }

    /// Makes an invite code. It's returned here and kept nowhere.
    pub fn invite(&self, id: &ListId, role: Role) -> Result<Code> {
        if role == Role::Removed {
            return Err(Error::Refused("Pick what they can do."));
        }
        let mut made = None;
        self.step(id, |s, me, list| {
            if list.status != Status::On || s.owner != me.public() {
                return Err(Error::Refused("Only the owner can invite people."));
            }
            if s.is_full() {
                return Err(Error::Refused(
                    "This playlist has as many people as it can.",
                ));
            }
            let helpers: Vec<PublicKey> = s
                .members()
                .into_iter()
                .filter(|m| m.role.is_some() && !m.left)
                .map(|m| m.who)
                .collect();
            let code = Code::new(list.owner, list.nonce, &helpers);
            let t = s.clock(now());
            s.change(
                me,
                t,
                Body::Invite {
                    id: ops::id_text(&code.key().public()),
                    role,
                    made: t,
                    until: t + CODE_DAYS * 24 * 60 * 60 * 1000,
                    open: true,
                },
            );
            made = Some(code);
            Ok(())
        })?;
        made.ok_or(Error::Refused("Couldn't make a code."))
    }

    /// Ends every code that still works.
    pub fn end_codes(&self, id: &ListId) -> Result<View> {
        self.step(id, |s, me, _| {
            if s.owner != me.public() {
                return Err(Error::Refused("Only the owner can do that."));
            }
            let open: Vec<String> = s.invites().map(|(i, ..)| i.to_string()).collect();
            for i in open {
                s.end_invite(me, now(), &i);
            }
            Ok(())
        })
    }

    pub fn set_role(&self, id: &ListId, who: &PublicKey, role: Role) -> Result<View> {
        self.step(id, |s, me, _| {
            if s.owner != me.public() {
                return Err(Error::Refused("Only the owner can do that."));
            }
            if !s.set_role(me, now(), who, role) {
                return Err(Error::NotFound("That person isn't in this playlist."));
            }
            Ok(())
        })
    }

    /// Prepares joining with a code: the request is signed here and sent once
    /// somebody in the playlist is online.
    pub fn join(&self, code: &Code) -> Result<ListId> {
        self.playlists()?;
        let id = code.list();
        let mut conn = self.db.conn();
        let tx = conn.transaction()?;
        let (me, name) = Self::identity(&tx)?;
        if code.owner == me.public() {
            return Err(Error::Refused("That's a code for your own playlist."));
        }
        if let Some(old) = store::list(&tx, &id)? {
            if old.status == Status::On {
                return Err(Error::Refused("You're already in this playlist."));
            }
            // Joining again starts fresh; a copy kept from before stays as
            // the ordinary playlist it became.
            store::delete(&tx, &id)?;
        }
        let key = code.key();
        let t = now();
        let ops = [
            Body::Join {
                invite: ops::id_text(&key.public()),
                proof: ops::prove(&id, &key, &me.public()),
            },
            Body::Who { name, left: false },
        ]
        .into_iter()
        .map(|b| ops::make(&id, &me, t, b).op)
        .collect();
        let ask = std::iter::once(&code.owner)
            .chain(&code.helpers)
            .map(ops::id_text)
            .collect();
        store::insert(
            &tx,
            &List {
                id,
                owner: code.owner,
                nonce: code.nonce,
                playlist: None,
                status: Status::Waiting,
                request: Some(Request { ops, ask }),
            },
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// The user leaves, or, for the owner, stops sharing with everybody. The
    /// playlist stays as an ordinary one.
    pub fn leave(&self, id: &ListId) -> Result<View> {
        self.step(id, |s, me, list| {
            if list.status == Status::On {
                Self::part(s, me);
            }
            Ok(())
        })
    }

    fn part(s: &mut State, me: &SecretKey) {
        let mine = s.owner == me.public();
        let body = if mine {
            Body::Closed
        } else {
            Body::Who {
                name: Self::name_in(s, &me.public()).unwrap_or_default(),
                left: true,
            }
        };
        s.change(me, now(), body);
    }

    fn name_in(s: &State, who: &PublicKey) -> Option<String> {
        s.members()
            .into_iter()
            .find(|m| m.who == *who)
            .map(|m| m.name)
    }

    /// Forgets a list that's over (or a join nobody answered).
    pub fn forget(&self, id: &ListId) -> Result<()> {
        let conn = self.db.conn();
        match store::list(&conn, id)? {
            Some(l) if l.status == Status::On => Err(Error::Refused("Leave the playlist first.")),
            Some(_) => Ok(store::delete(&conn, id)?),
            None => Ok(()),
        }
    }

    /// A join was turned down for good.
    pub fn turned_down(&self, id: &ListId) -> Result<()> {
        let conn = self.db.conn();
        if store::list(&conn, id)?.is_some_and(|l| l.status == Status::Waiting) {
            store::set_status(&conn, id, Status::Removed, None)?;
        }
        Ok(())
    }

    /// Takes in what somebody sent. Everything is checked; what isn't
    /// allowed is left out without a word.
    pub fn receive(&self, id: &ListId, sent: Vec<Op>) -> Result<View> {
        // Signatures are checked before the database is locked.
        let checked: Vec<Checked> = sent.into_iter().filter_map(|o| ops::check(id, o)).collect();
        self.step(id, |s, _, _| {
            let m = s.merge(checked, now());
            if m.early > 0 {
                tracing::warn!(
                    changes = m.early,
                    "left out changes to a shared playlist dated in the future; a clock is wrong"
                );
            }
            Ok(())
        })
    }

    /// Picks up what the user changed in every shared playlist.
    pub fn catch_up(&self) -> Result<bool> {
        let ids: Vec<ListId> = store::lists(&self.db.conn())?
            .into_iter()
            .filter(|l| l.status == Status::On)
            .map(|l| l.id)
            .collect();
        let mut changed = false;
        for id in ids {
            changed |= self.step(&id, |_, _, _| Ok(()))?.changed;
        }
        Ok(changed)
    }

    pub fn targets(&self) -> Result<Vec<Target>> {
        let Some((me, _)) = self.me()? else {
            return Ok(vec![]);
        };
        Ok(self
            .all()?
            .into_iter()
            .filter(|v| v.list.status != Status::Removed)
            .map(|v| {
                let mut people: Vec<PublicKey> = v
                    .state
                    .members()
                    .into_iter()
                    .filter(|m| !m.left && m.who != me.public())
                    .map(|m| m.who)
                    .collect();
                if v.list.status == Status::Waiting {
                    let ask = v.list.request.iter().flat_map(|r| &r.ask);
                    people = ask.filter_map(|p| ops::person(p)).collect();
                }
                Target {
                    root: v.state.root(),
                    list: v.list.id,
                    status: v.list.status,
                    people,
                }
            })
            .collect())
    }

    /// One change to one list, all or nothing.
    fn step(
        &self,
        id: &ListId,
        change: impl FnOnce(&mut State, &SecretKey, &List) -> Result<()>,
    ) -> Result<View> {
        let api = self.playlists()?;
        let view = {
            let mut conn = self.db.conn();
            let tx = conn.transaction()?;
            let (me, name) = Self::identity(&tx)?;
            let mut list =
                store::list(&tx, id)?.ok_or(Error::NotFound("That playlist isn't shared."))?;
            let before = store::state(&tx, &list)?;
            let mut state = before.clone();

            if list.status == Status::On {
                let current = match list.playlist {
                    Some(p) => api.read(&tx, p)?,
                    None => None,
                };
                match current {
                    Some(l) => absorb(&tx, id, &mut state, &me, l)?,
                    // The user deleted it.
                    None => {
                        list.playlist = None;
                        Self::part(&mut state, &me);
                    }
                }
            }
            change(&mut state, &me, &list)?;

            let my = me.public();
            if matches!(list.status, Status::On | Status::Waiting) {
                state.settle(&me, now());
                let mine = state.members().into_iter().find(|m| m.who == my);
                let next = match (&mine, state.role(&my)) {
                    _ if state.closed() => Status::Closed,
                    (Some(m), _) if m.left && list.status == Status::On => Status::Left,
                    (Some(_), _) if state.title().is_some() => Status::On,
                    (_, Some(Role::Removed)) if list.status == Status::On => Status::Removed,
                    _ => list.status,
                };
                if next == Status::On {
                    if mine.is_some_and(|m| m.name != name || m.left) {
                        state.change(&me, now(), Body::Who { name, left: false });
                    }
                    let playlist = match list.playlist {
                        Some(p) => p,
                        None => {
                            let title = state.title().map_or("", |t| t.0);
                            api.create(&tx, &title_or_default(title))?
                        }
                    };
                    list.playlist = Some(playlist);
                }
                // When sharing ends, what came with the news is still shown.
                if let (Status::On | Status::Closed, Some(p)) = (next, list.playlist) {
                    show(&tx, api.as_ref(), id, &state, &my, p)?;
                }
                list.status = next;
                store::set_status(&tx, id, next, list.playlist)?;
                if next != Status::Waiting {
                    list.request = None;
                }
            }
            store::save(&tx, &before, &state)?;
            tx.commit()?;
            View {
                changed: before.root() != state.root(),
                list,
                state,
            }
        };
        self.refresh_limits()?;
        Ok(view)
    }

    /// Tells the playlists module what the user can't change where.
    fn refresh_limits(&self) -> Result<()> {
        let mut out = HashMap::new();
        if let Some((me, _)) = self.me()? {
            for v in self.all()? {
                let (Some(p), Status::On) = (v.list.playlist, v.list.status) else {
                    continue;
                };
                let me = me.public();
                let owner = Self::name_in(&v.state, &v.state.owner)
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "The owner".into());
                let mut l = Limits::default();
                if !v.state.can_edit(&me) {
                    l.songs = Some(format!(
                        "You can only listen to this playlist. {owner} can let you edit it."
                    ));
                }
                if me != v.state.owner {
                    l.details = Some(format!(
                        "Only {owner} can change this playlist's name and description."
                    ));
                }
                out.insert(p, l);
            }
        }
        self.slot.set_limits(out);
        Ok(())
    }
}

fn title_or_default(t: &str) -> String {
    let t = ops::tidy_name(t, ops::MAX_TEXT);
    if t.is_empty() {
        "Shared playlist".into()
    } else {
        t
    }
}

/// What the others get to know about a song: its names and its link, never
/// a file or where one is.
fn describe(t: &tracks::Track) -> (Option<String>, Song) {
    let cut = |s: &str| s.chars().take(ops::MAX_TEXT).collect::<String>();
    let link = t.source_url.as_deref().and_then(ops::link_key);
    let song = Song {
        link: link.as_ref().map(|(_, l)| l.clone()),
        title: cut(&t.title),
        artist: t.artist.as_deref().map(cut),
        album: t.album.as_deref().map(cut),
        duration: t.duration.filter(|d| d.is_finite() && *d > 0.0),
    };
    (link.map(|(k, _)| k), song)
}

/// Turns what the user did to the playlist since last time into changes.
fn absorb(
    conn: &Connection,
    id: &ListId,
    state: &mut State,
    me: &SecretKey,
    now_is: Listing,
) -> Result<()> {
    let my = me.public();
    let in_list: HashSet<i64> = now_is.tracks.iter().copied().collect();
    let mut songs = store::songs(conn, id)?;

    // Songs that were merged into another, left the library, or came back.
    for (key, h) in songs.iter_mut() {
        let mut next = *h;
        match merge::resolve(conn, h.track)? {
            Some(t) => next.track = t.id,
            None => next.here = false,
        }
        if !next.here && in_list.contains(&next.track) {
            next.here = true;
        }
        if next != *h {
            store::set_song(conn, id, key, next)?;
            *h = next;
        }
    }

    if my == state.owner {
        let same = state.title().is_some_and(|(n, d)| {
            title_or_default(n) == now_is.name && d == now_is.description.as_deref()
        });
        if !same {
            state.change(
                me,
                now(),
                Body::Title {
                    name: now_is.name.clone(),
                    description: now_is.description.clone(),
                },
            );
        }
    }
    if !state.can_edit(&my) {
        return Ok(());
    }

    let places = state.songs();
    let mut by_track: HashMap<i64, usize> = HashMap::new();
    for (i, p) in places.iter().enumerate() {
        if let Some(h) = songs.get(&p.key).filter(|h| h.here) {
            if in_list.contains(&h.track) {
                by_track.entry(h.track).or_insert(i);
            } else {
                // The song is still in the library, so it was this
                // playlist the user took it out of.
                state.change(
                    me,
                    now(),
                    Body::Song {
                        key: p.key.clone(),
                        on: false,
                        at: p.at.clone(),
                        song: None,
                        by: p.by.clone(),
                    },
                );
            }
        }
    }

    // The playlist as it is now: each song's key, and its place if it has one.
    struct Row {
        key: String,
        at: Option<String>,
        song: Song,
        by: String,
    }
    let mut rows: Vec<Row> = Vec::with_capacity(now_is.tracks.len());
    let mut used: HashSet<String> = HashSet::new();
    for t in &now_is.tracks {
        if let Some(&i) = by_track.get(t) {
            let p = &places[i];
            used.insert(p.key.clone());
            rows.push(Row {
                key: p.key.clone(),
                at: Some(p.at.clone()),
                song: p.song.clone(),
                by: p.by.clone(),
            });
            continue;
        }
        let Some(track) = tracks::get(conn, *t)? else {
            continue;
        };
        let (key, song) = describe(&track);
        // A song with no link gets the key it had here before, or a new one.
        let key = key
            .or_else(|| {
                songs
                    .iter()
                    .find(|(k, h)| h.track == *t && k.starts_with("own/"))
                    .map(|(k, _)| k.clone())
            })
            .unwrap_or_else(|| {
                format!("own/{}", ops::hex(&SecretKey::generate().to_bytes()[..16]))
            });
        if !used.insert(key.clone()) {
            continue;
        }
        store::set_song(
            conn,
            id,
            &key,
            Here {
                track: *t,
                here: true,
            },
        )?;
        // Somebody else added the same one meanwhile: it's in, with a place.
        let known = places.iter().find(|p| p.key == key);
        rows.push(Row {
            key,
            at: known.map(|p| p.at.clone()),
            song: known.map_or(song, |p| p.song.clone()),
            by: known.map_or_else(|| ops::id_text(&my), |p| p.by.clone()),
        });
    }

    let kept = in_order(
        &rows
            .iter()
            .map(|r| r.at.as_ref().map(|a| (a, &r.key)))
            .collect::<Vec<_>>(),
    );
    let mut placed: Vec<(usize, String)> = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        if kept[i] {
            i += 1;
            continue;
        }
        let end = (i..rows.len()).find(|&j| kept[j]).unwrap_or(rows.len());
        let before = i.checked_sub(1).and_then(|p| rows[p].at.as_deref());
        let after = rows.get(end).and_then(|r| r.at.as_deref());
        match order::between(before, after, end - i) {
            Some(ats) => placed.extend((i..end).zip(ats)),
            None => {
                // No room left there: the whole list is spaced out again.
                placed = order::between(None, None, rows.len())
                    .ok_or(TOO_LONG)?
                    .into_iter()
                    .enumerate()
                    .collect();
                break;
            }
        }
        i = end;
    }
    for (i, at) in placed {
        let r = &rows[i];
        let ok = state.change(
            me,
            now(),
            Body::Song {
                key: r.key.clone(),
                on: true,
                at,
                song: Some(r.song.clone()),
                by: r.by.clone(),
            },
        );
        // Going on would take the song out of the user's playlist.
        if !ok {
            return Err(TOO_LONG);
        }
    }
    Ok(())
}

/// Marks the most rows that are in order already, so as few as possible
/// have to move (the longest increasing run).
fn in_order<T: Ord>(rows: &[Option<T>]) -> Vec<bool> {
    let mut ends: Vec<usize> = Vec::new();
    let mut prev: Vec<Option<usize>> = vec![None; rows.len()];
    for (i, r) in rows.iter().enumerate() {
        if r.is_none() {
            continue;
        }
        let at = ends.partition_point(|&e| rows[e] < *r);
        prev[i] = at.checked_sub(1).map(|p| ends[p]);
        if at == ends.len() {
            ends.push(i);
        } else {
            ends[at] = i;
        }
    }
    let mut out = vec![false; rows.len()];
    let mut next = ends.last().copied();
    while let Some(i) = next {
        out[i] = true;
        next = prev[i];
    }
    out
}

/// Writes the shared list into its playlist.
fn show(
    conn: &Connection,
    api: &dyn Playlists,
    id: &ListId,
    state: &State,
    me: &PublicKey,
    playlist: i64,
) -> Result<()> {
    let places = state.songs();
    let mut songs = store::songs(conn, id)?;
    let new: Vec<&crate::state::Place> = places
        .iter()
        .filter(|p| !songs.contains_key(&p.key))
        .collect();
    if !new.is_empty() {
        let refs: Vec<SongRef> = new
            .iter()
            .map(|p| SongRef {
                link: p.song.link.clone(),
                title: p.song.title.clone(),
                artist: p.song.artist.clone(),
                album: p.song.album.clone(),
                duration: p.song.duration,
            })
            .collect();
        for (p, track) in new.iter().zip(api.songs(conn, &refs)?) {
            let h = Here { track, here: true };
            store::set_song(conn, id, &p.key, h)?;
            songs.insert(p.key.clone(), h);
        }
    }
    let mut seen = HashSet::new();
    let list: Vec<i64> = places
        .iter()
        .filter_map(|p| songs.get(&p.key).filter(|h| h.here).map(|h| h.track))
        .filter(|t| seen.insert(*t))
        .collect();
    api.set_songs(conn, playlist, &list)?;
    if *me != state.owner {
        if let Some((name, description)) = state.title() {
            api.set_details(conn, playlist, &title_or_default(name), description)?;
        }
    }
    Ok(())
}

/// The people in a list, as the UI shows them.
pub fn people(v: &View) -> Vec<Member> {
    v.state.members()
}

#[cfg(test)]
mod tests {
    use super::in_order;

    #[test]
    fn as_few_songs_as_possible_move() {
        assert_eq!(
            in_order(&[Some(1), Some(9), Some(2), None, Some(3)]),
            [true, false, true, false, true]
        );
        assert_eq!(in_order::<i32>(&[None, None]), [false, false]);
    }
}
