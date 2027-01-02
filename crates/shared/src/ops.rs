//! One change to a shared playlist, signed by whoever made it.
//!
//! Changes are passed on by anyone in the playlist, so each carries its
//! author's signature and is checked by everybody who gets it. What a change
//! may do is decided in [`crate::state`]; here it's only made, read and
//! checked for shape. Text and links come from other people: nothing here can
//! name a file, and a link has to be a plain song link.

use iroh::{PublicKey, SecretKey, Signature};
use murmur_core::source_url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Largest change read.
pub const MAX_BODY: usize = 8 * 1024;
pub const MAX_TEXT: usize = 500;

/// A playlist's own ID: made from its owner's ID, so nobody can claim it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ListId([u8; 32]);

impl ListId {
    pub fn new(owner: &PublicKey, nonce: &[u8; 16]) -> ListId {
        let mut h = Sha256::new();
        h.update(b"murmur shared playlist id 1\0");
        h.update(owner.as_bytes());
        h.update(nonce);
        ListId(h.finalize().into())
    }

    pub fn parse(s: &str) -> Option<ListId> {
        unhex(s).map(ListId)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl std::fmt::Display for ListId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&hex(&self.0))
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Exactly `N` bytes of lowercase hex, so every value has one spelling.
pub fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let b = s.as_bytes();
    if b.len() != N * 2 || !b.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let v = |c: u8| if c <= b'9' { c - b'0' } else { c - b'a' + 10 };
    let mut out = [0; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = v(b[2 * i]) << 4 | v(b[2 * i + 1]);
    }
    Some(out)
}

pub fn person(s: &str) -> Option<PublicKey> {
    PublicKey::from_bytes(&unhex::<32>(s)?).ok()
}

pub fn id_text(k: &PublicKey) -> String {
    hex(k.as_bytes())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Adds, removes and moves songs.
    Edit,
    /// Only gets the playlist.
    Listen,
    Removed,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Song {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Body {
    /// The name and description. Owner only.
    Title {
        name: String,
        #[serde(default)]
        description: Option<String>,
    },
    /// What somebody may do. Owner only.
    Member { who: String, role: Role },
    /// An invite code that works (or, not `open`, no longer does). `id` is
    /// the public half of the code's secret. Owner only.
    Invite {
        id: String,
        role: Role,
        /// When it was made, so a code from before a removal can't bring
        /// that person back.
        made: u64,
        until: u64,
        open: bool,
    },
    /// The author has the invite's secret: `proof` is made with it over the
    /// author's ID.
    Join { invite: String, proof: String },
    /// The author's own name, and whether they've left.
    Who { name: String, left: bool },
    /// A song's place, or that it was taken out. Owner and editors.
    Song {
        key: String,
        on: bool,
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        song: Option<Song>,
        /// Who added it first.
        by: String,
    },
    /// The owner stopped sharing. Owner only.
    Closed,
}

/// A change as it travels and is stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Op {
    pub by: String,
    /// Milliseconds, never behind anything its author had seen.
    pub at: u64,
    /// The [`Body`] as JSON, exactly as signed.
    pub body: String,
    pub sig: String,
}

/// A change that has been checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    pub op: Op,
    pub by: PublicKey,
    pub body: Body,
    /// What it's about. The latest change to each thing is the one that counts.
    pub key: String,
    pub hash: String,
}

fn signed_bytes(list: &ListId, at: u64, body: &str) -> Vec<u8> {
    let mut m = b"murmur shared playlist change 1\0".to_vec();
    m.extend_from_slice(list.as_bytes());
    m.extend_from_slice(&at.to_be_bytes());
    m.extend_from_slice(body.as_bytes());
    m
}

fn proof_bytes(list: &ListId, who: &PublicKey) -> Vec<u8> {
    let mut m = b"murmur shared playlist join 1\0".to_vec();
    m.extend_from_slice(list.as_bytes());
    m.extend_from_slice(who.as_bytes());
    m
}

/// The proof that `who` has the invite's secret.
pub fn prove(list: &ListId, invite: &SecretKey, who: &PublicKey) -> String {
    hex(&invite.sign(&proof_bytes(list, who)).to_bytes())
}

fn key_of(by: &PublicKey, body: &Body) -> String {
    match body {
        Body::Title { .. } => "title".into(),
        Body::Member { who, .. } => format!("member/{who}"),
        Body::Invite { id, .. } => format!("invite/{id}"),
        Body::Join { .. } => format!("join/{}", id_text(by)),
        Body::Who { .. } => format!("who/{}", id_text(by)),
        Body::Song { key, .. } => format!("song/{key}"),
        Body::Closed => "closed".into(),
    }
}

/// What a link is known by, the same on every PC. None for one that can't be
/// shared: a private SoundCloud link stays private.
pub fn link_key(link: &str) -> Option<(String, String)> {
    let c = source_url::clean(link).ok()?;
    if let (true, Some(id)) = (c.site.source() == "youtube", &c.source_id) {
        return Some((format!("yt/{id}"), c.url));
    }
    let path = c.url.strip_prefix("https://")?;
    if path.starts_with("soundcloud.com/") && path.split('/').count() != 3 {
        return None;
    }
    Some((format!("sc/{path}"), c.url))
}

fn short(s: &str) -> bool {
    s.chars().count() <= MAX_TEXT
}

fn well_formed(by: &PublicKey, list: &ListId, body: &Body) -> bool {
    match body {
        Body::Title { name, description } => {
            short(name)
                && description
                    .as_ref()
                    .is_none_or(|d| d.chars().count() <= 1000)
        }
        Body::Member { who, .. } => person(who).is_some(),
        Body::Invite { id, role, .. } => person(id).is_some() && *role != Role::Removed,
        Body::Join { invite, proof } => (|| {
            let sig = Signature::from_bytes(&unhex::<64>(proof)?);
            person(invite)?.verify(&proof_bytes(list, by), &sig).ok()
        })()
        .is_some(),
        Body::Who { name, .. } => short(name),
        Body::Song {
            key,
            on,
            at,
            song,
            by,
        } => {
            let named = match song {
                None => !on,
                Some(s) => {
                    let link = match (&s.link, key.strip_prefix("own/")) {
                        // One spelling per link, and the key that goes with it.
                        (Some(l), None) => {
                            link_key(l).is_some_and(|(k, clean)| k == *key && clean == *l)
                        }
                        (None, Some(_)) => true,
                        _ => false,
                    };
                    link && short(&s.title)
                        && s.artist.as_deref().is_none_or(short)
                        && s.album.as_deref().is_none_or(short)
                }
            };
            let known = match key.split_once('/') {
                Some(("own", id)) => unhex::<16>(id).is_some(),
                Some(("yt" | "sc", rest)) => !rest.is_empty() && key.len() <= 500,
                _ => false,
            };
            named && known && crate::order::valid(at) && person(by).is_some()
        }
        Body::Closed => true,
    }
}

/// Makes and signs a change.
pub fn make(list: &ListId, me: &SecretKey, at: u64, body: Body) -> Checked {
    let text = serde_json::to_string(&body).expect("a change serializes");
    checked(sign_text(list, me, at, text), me.public(), body)
}

/// Signs any text at all; whether it's a change is for the reader to check.
pub fn sign_text(list: &ListId, me: &SecretKey, at: u64, body: String) -> Op {
    Op {
        by: id_text(&me.public()),
        at,
        sig: hex(&me.sign(&signed_bytes(list, at, &body)).to_bytes()),
        body,
    }
}

fn checked(op: Op, by: PublicKey, body: Body) -> Checked {
    let mut h = Sha256::new();
    h.update(by.as_bytes());
    h.update(op.at.to_be_bytes());
    h.update(op.body.as_bytes());
    let hash = hex(&h.finalize()[..16]);
    Checked {
        key: key_of(&by, &body),
        by,
        body,
        hash,
        op,
    }
}

/// Reads a change somebody sent. None for anything that isn't exactly right.
pub fn check(list: &ListId, op: Op) -> Option<Checked> {
    if op.body.len() > MAX_BODY {
        return None;
    }
    let by = person(&op.by)?;
    let sig = Signature::from_bytes(&unhex::<64>(&op.sig)?);
    by.verify(&signed_bytes(list, op.at, &op.body), &sig).ok()?;
    let body: Body = serde_json::from_str(&op.body).ok()?;
    well_formed(&by, list, &body).then(|| checked(op, by, body))
}

/// Reads a change from this app's own database, which was checked before it
/// was stored.
pub fn stored(op: Op) -> Option<Checked> {
    let by = person(&op.by)?;
    let body = serde_json::from_str(&op.body).ok()?;
    Some(checked(op, by, body))
}

/// Somebody's name or a playlist's, safe to show: one line, no control or
/// direction-changing characters.
pub fn tidy_name(s: &str, max: usize) -> String {
    let kept: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| {
            !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        })
        .collect();
    let one = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    one.chars().take(max).collect::<String>().trim().to_string()
}
