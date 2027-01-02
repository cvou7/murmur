//! A shared playlist as one Murmur knows it, and the rules for changing it.
//!
//! For each thing (the name, a member, a song's place) only the latest valid
//! change is kept. Everybody applies the same rules to the same changes, so
//! copies end up equal whatever order the changes arrive in.
//!
//! Only what the owner signed decides who's in and what they may do. When
//! somebody is removed (or may no longer edit), nothing signed by them counts
//! any more; the owner signs again for the songs they had put in, so those
//! stay. That's also why a removed person can't slip in a change dated earlier.

use std::collections::{BTreeMap, BTreeSet};

use iroh::{PublicKey, SecretKey};
use sha2::{Digest, Sha256};

use crate::ops::{self, Body, Checked, ListId, Op, Role, Song};

/// Songs, counting the ones taken out (which are remembered, so they don't
/// come back from somebody who was offline).
pub const MAX_SONGS: usize = 20_000;
pub const MAX_MEMBERS: usize = 50;
const MAX_JOINS: usize = 200;
/// A change dated further ahead than this waits until its time has come. It
/// keeps one wrong (or hostile) clock from winning every later change.
pub const AHEAD: u64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone)]
pub struct State {
    pub id: ListId,
    pub owner: PublicKey,
    ops: BTreeMap<String, Checked>,
    /// The latest time on any change seen.
    last: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub key: String,
    pub at: String,
    pub song: Song,
    pub by: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub who: PublicKey,
    pub name: String,
    /// None for the owner.
    pub role: Option<Role>,
    pub left: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Merged {
    pub changed: bool,
    /// Changes dated in the future: this PC's clock, or theirs, is wrong.
    pub early: usize,
}

impl State {
    pub fn new(id: ListId, owner: PublicKey, ops: impl IntoIterator<Item = Checked>) -> State {
        let ops: BTreeMap<_, _> = ops.into_iter().map(|o| (o.key.clone(), o)).collect();
        State {
            last: ops.values().map(|o: &Checked| o.op.at).max().unwrap_or(0),
            id,
            owner,
            ops,
        }
    }

    pub fn ops(&self) -> impl Iterator<Item = &Checked> {
        self.ops.values()
    }

    fn body(&self, key: &str) -> Option<&Body> {
        self.ops.get(key).map(|o| &o.body)
    }

    /// A time for a new change: now, but after everything known.
    pub fn clock(&self, now: u64) -> u64 {
        now.max(self.last + 1)
    }

    pub fn closed(&self) -> bool {
        self.ops.contains_key("closed")
    }

    pub fn title(&self) -> Option<(&str, Option<&str>)> {
        match self.body("title")? {
            Body::Title { name, description } => Some((name, description.as_deref())),
            _ => None,
        }
    }

    /// What somebody may do; none for a stranger. The owner may do anything.
    pub fn role(&self, who: &PublicKey) -> Option<Role> {
        if *who == self.owner {
            return Some(Role::Edit);
        }
        let id = ops::id_text(who);
        let member = self.ops.get(&format!("member/{id}"));
        let given = match member.map(|o| &o.body) {
            Some(Body::Member { role, .. }) => Some(*role),
            _ => None,
        };
        if matches!(given, Some(Role::Edit | Role::Listen)) {
            return given;
        }
        // Joined with a code while the owner was offline. After a removal
        // only a code made since then counts.
        let Some(Body::Join { invite, .. }) = self.body(&format!("join/{id}")) else {
            return given;
        };
        match self.body(&format!("invite/{invite}")) {
            Some(Body::Invite {
                role,
                made,
                open: true,
                ..
            }) if member.is_none_or(|m| *made > m.op.at) => Some(*role),
            _ => given,
        }
    }

    pub fn is_in(&self, who: &PublicKey) -> bool {
        matches!(self.role(who), Some(Role::Edit | Role::Listen))
    }

    pub fn can_edit(&self, who: &PublicKey) -> bool {
        self.role(who) == Some(Role::Edit)
    }

    fn allowed(&self, c: &Checked) -> bool {
        match &c.body {
            Body::Title { .. } | Body::Invite { .. } | Body::Closed => c.by == self.owner,
            Body::Member { who, .. } => c.by == self.owner && *who != ops::id_text(&self.owner),
            Body::Join { invite, .. } => {
                c.by != self.owner && self.ops.contains_key(&format!("invite/{invite}"))
            }
            Body::Who { .. } => self.is_in(&c.by),
            Body::Song { .. } => self.can_edit(&c.by),
        }
    }

    /// How many of a kind there may be: a cap on what one person can pile up.
    fn cap(key: &str) -> Option<(&str, usize)> {
        let kind = &key[..key.find('/')? + 1];
        match kind {
            "song/" => Some((kind, MAX_SONGS)),
            "join/" | "who/" => Some((kind, MAX_JOINS)),
            _ => None,
        }
    }

    /// Takes in changes, in any order. Ones that aren't allowed, or that
    /// something newer has replaced, are left out.
    pub fn merge(&mut self, incoming: Vec<Checked>, now: u64) -> Merged {
        let mut out = Merged::default();
        // Who may do what comes first, then what they did.
        let mut stages: [Vec<Checked>; 4] = Default::default();
        for c in incoming {
            if c.op.at > now + AHEAD {
                out.early += 1;
                continue;
            }
            let stage = match &c.body {
                Body::Title { .. } | Body::Member { .. } | Body::Invite { .. } | Body::Closed => 0,
                Body::Join { .. } => 1,
                Body::Who { .. } => 2,
                Body::Song { .. } => 3,
            };
            stages[stage].push(c);
        }
        for (i, stage) in stages.into_iter().enumerate() {
            let mut governed = false;
            // Every stage but the first holds one kind.
            let cap = stage.first().and_then(|c| Self::cap(&c.key));
            let mut room = cap.map_or(usize::MAX, |(kind, max)| {
                max.saturating_sub(self.ops.keys().filter(|k| k.starts_with(kind)).count())
            });
            for c in stage {
                let new = !self.ops.contains_key(&c.key);
                if !self.allowed(&c) || (new && room == 0) {
                    continue;
                }
                room -= usize::from(new);
                let newer = self
                    .ops
                    .get(&c.key)
                    .is_none_or(|o| (c.op.at, &c.hash) > (o.op.at, &o.hash));
                if newer {
                    self.last = self.last.max(c.op.at);
                    self.ops.insert(c.key.clone(), c);
                    out.changed = true;
                    governed = true;
                }
            }
            if i == 0 && governed {
                self.drop_disallowed();
            }
        }
        out
    }

    fn drop_disallowed(&mut self) {
        let gone: Vec<String> = self
            .ops
            .values()
            .filter(|c| !self.allowed(c))
            .map(|c| c.key.clone())
            .collect();
        for k in gone {
            self.ops.remove(&k);
        }
    }

    /// Makes a change here. False when it isn't allowed.
    pub fn change(&mut self, me: &SecretKey, now: u64, body: Body) -> bool {
        let c = ops::make(&self.id, me, self.clock(now), body);
        let key = c.key.clone();
        let hash = c.hash.clone();
        // `clock` can be past `now + AHEAD` only if this PC's clock went back.
        let now = now.max(c.op.at);
        self.merge(vec![c], now);
        self.ops.get(&key).is_some_and(|o| o.hash == hash)
    }

    /// What only the owner's Murmur does: makes everybody who joined with a
    /// code a member, and ends codes that ran out.
    pub fn settle(&mut self, me: &SecretKey, now: u64) {
        if me.public() != self.owner || self.closed() {
            return;
        }
        let joined: Vec<(PublicKey, Role)> = self
            .ops
            .values()
            .filter(|c| matches!(c.body, Body::Join { .. }))
            .filter_map(|c| {
                let role = self.role(&c.by)?;
                let known = matches!(
                    self.body(&format!("member/{}", ops::id_text(&c.by))),
                    Some(Body::Member { role: r, .. }) if *r == role
                );
                (!known).then_some((c.by, role))
            })
            .collect();
        for (who, role) in joined {
            if self.people() >= MAX_MEMBERS {
                break;
            }
            let who = ops::id_text(&who);
            self.change(me, now, Body::Member { who, role });
        }
        let over: Vec<String> = self
            .invites()
            .filter(|(_, _, until)| *until <= now)
            .map(|(id, _, _)| id.to_string())
            .collect();
        for id in over {
            self.end_invite(me, now, &id);
        }
    }

    /// Whether a request to join would work: a real proof, for a code that is
    /// open and hasn't run out, while there's room.
    pub fn welcomes(&self, list: &ListId, join: &[Op], now: u64) -> bool {
        !self.is_full()
            && join.iter().any(|o| {
                let Some(c) = ops::check(list, o.clone()) else {
                    return false;
                };
                let Body::Join { invite, .. } = &c.body else {
                    return false;
                };
                self.invites()
                    .any(|(id, _, until)| id == invite && until > now)
            })
    }

    fn people(&self) -> usize {
        self.members().iter().filter(|m| !m.left).count()
    }

    pub fn is_full(&self) -> bool {
        self.people() >= MAX_MEMBERS
    }

    /// The codes that work: ID, role and when each runs out.
    pub fn invites(&self) -> impl Iterator<Item = (&str, Role, u64)> {
        self.ops.values().filter_map(|c| match &c.body {
            Body::Invite {
                id,
                role,
                until,
                open: true,
                ..
            } => Some((id.as_str(), *role, *until)),
            _ => None,
        })
    }

    pub fn end_invite(&mut self, me: &SecretKey, now: u64, id: &str) -> bool {
        let Some(Body::Invite {
            role, made, until, ..
        }) = self.body(&format!("invite/{id}")).cloned()
        else {
            return false;
        };
        let id = id.to_string();
        self.change(
            me,
            now,
            Body::Invite {
                id,
                role,
                made,
                until,
                open: false,
            },
        )
    }

    /// The owner changes what somebody may do. Removing also ends every open
    /// code, since the person may still have one.
    pub fn set_role(&mut self, me: &SecretKey, now: u64, who: &PublicKey, role: Role) -> bool {
        if me.public() != self.owner || *who == self.owner || self.role(who).is_none() {
            return false;
        }
        if role == Role::Removed {
            // Everybody else who used one becomes a member for good first.
            self.settle(me, now);
            let open: Vec<String> = self.invites().map(|(id, ..)| id.to_string()).collect();
            for id in open {
                self.end_invite(me, now, &id);
            }
        }
        if role != Role::Edit {
            // Their songs stay: the owner signs for them from here on.
            let theirs: Vec<Body> = self
                .ops
                .values()
                .filter(|c| c.by == *who && matches!(c.body, Body::Song { .. }))
                .map(|c| c.body.clone())
                .collect();
            for b in theirs {
                self.change(me, now, b);
            }
        }
        let who = ops::id_text(who);
        self.change(me, now, Body::Member { who, role })
    }

    /// Everybody in the playlist, the owner first, then by name.
    pub fn members(&self) -> Vec<Member> {
        let mut ids: BTreeSet<PublicKey> = BTreeSet::from([self.owner]);
        for c in self.ops.values() {
            match &c.body {
                Body::Member { who, .. } => ids.extend(ops::person(who)),
                Body::Join { .. } => {
                    ids.insert(c.by);
                }
                _ => {}
            }
        }
        let mut out: Vec<Member> = ids
            .into_iter()
            .filter(|w| self.is_in(w))
            .map(|who| {
                let (name, left) = match self.body(&format!("who/{}", ops::id_text(&who))) {
                    Some(Body::Who { name, left }) => (ops::tidy_name(name, 40), *left),
                    _ => (String::new(), false),
                };
                Member {
                    role: (who != self.owner).then(|| self.role(&who)).flatten(),
                    who,
                    name,
                    left,
                }
            })
            .collect();
        out.sort_by_key(|m| (m.role.is_some(), m.name.to_lowercase(), m.who));
        out
    }

    /// The songs that are in, in order.
    pub fn songs(&self) -> Vec<Place> {
        let mut out: Vec<Place> = self
            .ops
            .values()
            .filter_map(|c| match &c.body {
                Body::Song {
                    key,
                    on: true,
                    at,
                    song: Some(song),
                    by,
                } => Some(Place {
                    key: key.clone(),
                    at: at.clone(),
                    song: song.clone(),
                    by: by.clone(),
                }),
                _ => None,
            })
            .collect();
        out.sort_by(|a, b| (&a.at, &a.key).cmp(&(&b.at, &b.key)));
        out
    }

    /// The same for two copies exactly when they hold the same changes.
    pub fn root(&self) -> String {
        let mut h = Sha256::new();
        for o in self.ops.values() {
            h.update(o.hash.as_bytes());
        }
        ops::hex(&h.finalize())
    }

    pub fn hashes(&self) -> Vec<String> {
        self.ops.values().map(|o| o.hash.clone()).collect()
    }

    /// The changes that aren't among `have`.
    pub fn missing_from(&self, have: &std::collections::HashSet<String>) -> Vec<Op> {
        self.ops
            .values()
            .filter(|o| !have.contains(&o.hash))
            .map(|o| o.op.clone())
            .collect()
    }

    pub fn pick(&self, hashes: &std::collections::HashSet<String>) -> Vec<Op> {
        self.ops
            .values()
            .filter(|o| hashes.contains(&o.hash))
            .map(|o| o.op.clone())
            .collect()
    }

    /// The owner's own word that somebody is out, or that sharing ended.
    pub fn proof(&self, who: &PublicKey) -> Option<Op> {
        let key = if self.closed() {
            "closed".to_string()
        } else {
            format!("member/{}", ops::id_text(who))
        };
        self.ops.get(&key).map(|o| o.op.clone())
    }

    /// Whether this person has ever been in the playlist.
    pub fn knows(&self, who: &PublicKey) -> bool {
        self.role(who).is_some()
    }
}
