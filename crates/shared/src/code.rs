//! The invite code a friend pastes to join.
//!
//! It holds the playlist's owner, what the playlist's ID is made from, and a
//! secret that proves the friend was invited, plus a few others in the
//! playlist to ask when the owner is offline. The secret is only ever in the
//! code: Murmur shows it once, and never stores or logs it.

use iroh::{PublicKey, SecretKey};
use sha2::{Digest, Sha256};

use crate::ops::ListId;

const START: &str = "murmur-";
const VERSION: u8 = 1;
/// Others named in a code, besides the owner.
const HELPERS: usize = 2;
const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub struct Code {
    pub owner: PublicKey,
    pub nonce: [u8; 16],
    secret: [u8; 16],
    pub helpers: Vec<PublicKey>,
}

/// So a code can't end up in a log by accident.
impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Code(for {})", self.owner.fmt_short())
    }
}

impl Code {
    pub fn new(owner: PublicKey, nonce: [u8; 16], helpers: &[PublicKey]) -> Code {
        let random = SecretKey::generate().to_bytes();
        let mut secret = [0; 16];
        secret.copy_from_slice(&random[..16]);
        Code {
            owner,
            nonce,
            secret,
            helpers: helpers.iter().copied().take(HELPERS).collect(),
        }
    }

    pub fn list(&self) -> ListId {
        ListId::new(&self.owner, &self.nonce)
    }

    /// The key behind the code; its public half is the invite's ID.
    pub fn key(&self) -> SecretKey {
        let mut h = Sha256::new();
        h.update(b"murmur shared playlist invite 1\0");
        h.update(self.secret);
        SecretKey::from_bytes(&h.finalize().into())
    }

    pub fn text(&self) -> String {
        let mut b = vec![VERSION];
        b.extend_from_slice(self.owner.as_bytes());
        b.extend_from_slice(&self.nonce);
        b.extend_from_slice(&self.secret);
        for h in &self.helpers {
            b.extend_from_slice(h.as_bytes());
        }
        b.extend_from_slice(&check(&b));
        format!("{START}{}", encode(&b))
    }

    /// Reads a pasted code, forgiving spaces and line breaks in it.
    pub fn parse(text: &str) -> Result<Code, &'static str> {
        const BAD: &str = "That code isn't complete. Copy the whole code and paste it again.";
        if text.len() > 2000 {
            return Err("That isn't an invite code.");
        }
        let joined: String = text.split_whitespace().collect();
        let body = joined
            .strip_prefix(START)
            .ok_or("That isn't an invite code. It starts with \"murmur-\".")?;
        let b = decode(body).ok_or(BAD)?;
        if b.first().is_some_and(|v| *v != VERSION) {
            return Err("That code was made by a newer Murmur. Update Murmur to use it.");
        }
        const FIXED: usize = 1 + 32 + 16 + 16;
        if b.len() < FIXED + 4 || !(b.len() - FIXED - 4).is_multiple_of(32) {
            return Err(BAD);
        }
        let (b, sum) = b.split_at(b.len() - 4);
        if check(b) != sum {
            return Err(BAD);
        }
        let person =
            |s: &[u8]| PublicKey::from_bytes(s.try_into().map_err(|_| BAD)?).map_err(|_| BAD);
        Ok(Code {
            owner: person(&b[1..33])?,
            nonce: b[33..49].try_into().map_err(|_| BAD)?,
            secret: b[49..65].try_into().map_err(|_| BAD)?,
            helpers: b[65..]
                .chunks(32)
                .take(HELPERS)
                .map(person)
                .collect::<Result<_, _>>()?,
        })
    }
}

fn check(b: &[u8]) -> [u8; 4] {
    let d = Sha256::digest(b);
    [d[0], d[1], d[2], d[3]]
}

fn encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (0..3).fold(0u32, |n, i| n << 8 | *c.get(i).unwrap_or(&0) as u32);
        for i in 0..=c.len() {
            out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for c in text.as_bytes().chunks(4) {
        if c.len() == 1 {
            return None;
        }
        let mut n = 0u32;
        for i in 0..4 {
            let v = match c.get(i) {
                Some(b) => ABC.iter().position(|a| a == b)? as u32,
                None => 0,
            };
            n = n << 6 | v;
        }
        out.extend_from_slice(&n.to_be_bytes()[1..c.len()]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_survives_copying_and_nothing_else() {
        let owner = SecretKey::generate().public();
        let friends: Vec<_> = (0..3).map(|_| SecretKey::generate().public()).collect();
        for n in 0..=3 {
            let c = Code::new(owner, [7; 16], &friends[..n]);
            let t = c.text();
            let messy = format!("  {}\n {} ", &t[..40], &t[40..]);
            let back = Code::parse(&messy).unwrap();
            assert_eq!(back.owner, owner);
            assert_eq!(back.list(), c.list());
            assert_eq!(back.key().public(), c.key().public());
            assert_eq!(back.helpers, friends[..n.min(2)]);
            assert!(Code::parse(&t[..t.len() - 3]).is_err());
            let mut wrong = t.clone().into_bytes();
            wrong[30] = if wrong[30] == b'A' { b'B' } else { b'A' };
            assert!(Code::parse(std::str::from_utf8(&wrong).unwrap()).is_err());
        }
        for t in ["", "murmur-", "https://example.com", "murmur-é", "murmur-A"] {
            assert!(Code::parse(t).is_err(), "{t}");
        }
    }

    #[test]
    fn a_code_never_prints_its_secret() {
        let c = Code::new(SecretKey::generate().public(), [1; 16], &[]);
        let shown = format!("{c:?}");
        assert!(
            !shown.contains(&c.text()[60..80]) && shown.len() < 40,
            "{shown}"
        );
    }
}
