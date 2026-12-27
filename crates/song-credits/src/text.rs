//! Credits written in words: a title's "(prod. X)" and a page's description.
//!
//! Only two things are read from a description: the fixed block a
//! distributor writes on YouTube ("Provided to YouTube by …", one
//! "Role: Name" per line), and lines that are nothing but a credit
//! ("prod. m8i", "Mixed by Jane"). Anything else in free text is left alone.

use murmur_core::names::{bracket_groups, compact, tidy};

use crate::roles::{read_role, Role};

/// One credit as read, before the sources are put together.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    pub role: Role,
    pub name: String,
    pub detail: Option<String>,
}

const MAX_NAME: usize = 60;
const MAX_LINE: usize = 100;

/// How a credit starts, and the role it names. Longest first.
const LEADS: &[(&str, Role)] = &[
    ("produced by", Role::Producer),
    ("producer:", Role::Producer),
    ("prod. by", Role::Producer),
    ("prod by", Role::Producer),
    ("prod.", Role::Producer),
    ("prod:", Role::Producer),
    ("prod", Role::Producer),
    ("written by", Role::Writer),
    ("composed by", Role::Composer),
    ("lyrics by", Role::Lyricist),
    ("mixed by", Role::Mixing),
    ("mastered by", Role::Mastering),
];

/// The role a piece of text leads with, and what follows it.
fn lead(s: &str) -> Option<(&'static str, Role, &str)> {
    // ASCII lowercasing keeps byte offsets the same as in `s`.
    let lower = s.to_ascii_lowercase();
    LEADS.iter().find_map(|(word, role)| {
        if !lower.starts_with(word) {
            return None;
        }
        let rest = &s[word.len()..];
        // "prod" must be a word of its own: not "product".
        if word.ends_with(|c: char| c.is_alphabetic())
            && !rest.starts_with(|c: char| c.is_whitespace() || c == ':')
        {
            return None;
        }
        let rest = rest.trim_start_matches([':', ' ', '\t', '-']);
        Some((*word, *role, rest))
    })
}

/// The names after a lead: "A, B x C" is three, "A & B" stays as written
/// (it may be one act). Links, handles' "@" and trailing notes are dropped.
fn names(rest: &str) -> Vec<String> {
    let rest = rest.split(['|', '(', '[']).next().unwrap_or_default();
    let mut parts: Vec<String> = vec![rest.to_string()];
    for sep in [",", " x ", " X ", " + "] {
        parts = parts
            .iter()
            .flat_map(|p| p.split(sep).map(str::to_string))
            .collect();
    }
    parts
        .iter()
        .map(|p| {
            tidy(
                p.trim()
                    .trim_start_matches('@')
                    .trim_end_matches(['.', ')', ']', '!']),
            )
        })
        .filter(|p| {
            let l = p.to_lowercase();
            !p.is_empty()
                && p.chars().count() <= MAX_NAME
                && !l.contains("http")
                && !l.contains("www.")
                && !compact(p).is_empty()
                && !["me", "myself", "the artist", "unknown", "n/a"].contains(&l.as_str())
        })
        .collect()
}

fn reads(role: Role, rest: &str) -> impl Iterator<Item = Read> {
    names(rest).into_iter().map(move |name| Read {
        role,
        name,
        detail: None,
    })
}

/// The producers a title names: "Song (prod. X)", "Song [Prod by X]" or
/// "Song prod. X".
pub fn from_title(title: &str) -> Vec<Read> {
    for (inner, _) in bracket_groups(title) {
        if let Some((_, Role::Producer, rest)) = lead(inner.trim()) {
            return reads(Role::Producer, rest).collect();
        }
    }
    let lower = title.to_ascii_lowercase();
    for mark in [" prod. ", " prod by ", " produced by "] {
        if let Some(i) = lower.find(mark) {
            if let Some((_, role, rest)) = lead(title[i..].trim_start()) {
                return reads(role, rest).collect();
            }
        }
    }
    Vec::new()
}

/// Credits in a page's description (see the module's note).
pub fn from_description(text: &str) -> Vec<Read> {
    let mut out: Vec<Read> = Vec::new();
    let distributor = text.trim_start().starts_with("Provided to YouTube by");
    // In a video's credits "produced by" often means who made the video.
    let video = {
        let l = text.to_lowercase();
        l.contains("directed by") || l.contains("director:")
    };
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.chars().count() > MAX_LINE {
            continue;
        }
        if distributor {
            // "Composer  Lyricist: Jane Doe"
            if let Some((role, name)) = line.split_once(": ") {
                if let Some((role, detail)) = read_role(role) {
                    let name = tidy(name);
                    if !name.is_empty() && name.chars().count() <= MAX_NAME {
                        out.push(Read { role, name, detail });
                    }
                }
            }
            continue;
        }
        let line = line.trim_start_matches(['-', '•', '*', '·', '🎹', '🎧', ' ']);
        if let Some((word, role, rest)) = lead(line) {
            if video && role == Role::Producer && !matches!(word, "prod." | "prod by" | "prod. by")
            {
                continue;
            }
            // A bare "prod" followed by a sentence isn't a credit.
            if word == "prod" && rest.split_whitespace().count() > 3 {
                continue;
            }
            out.extend(reads(role, rest));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(v: Vec<Read>) -> Vec<(Role, String)> {
        v.into_iter().map(|r| (r.role, r.name)).collect()
    }

    #[test]
    fn titles() {
        let p = |n: &str| (Role::Producer, n.to_string());
        assert_eq!(
            pairs(from_title("enamored with dread (prod. damian1k)")),
            [p("damian1k")]
        );
        assert_eq!(
            pairs(from_title("Song [Prod by @a x B, c & d]")),
            [p("a"), p("B"), p("c & d")]
        );
        assert_eq!(pairs(from_title("Song prod. m8i")), [p("m8i")]);
        assert!(from_title("Product (Remix)").is_empty());
        assert!(from_title("Song (Production Mix)").is_empty());
        assert!(from_title("Prodigy").is_empty());
    }

    #[test]
    fn distributor_block() {
        let d = "Provided to YouTube by DistroKid\n\nI Am Impossible · Lucy Bedroque\n\n℗ 2025 X\n\nReleased on: 2025-05-16\n\nProducer: M8I\nComposer  Lyricist: Jane Doe\nMusic  Publisher: Big Co\n\nAuto-generated by YouTube.";
        assert_eq!(
            pairs(from_description(d)),
            [
                (Role::Producer, "M8I".to_string()),
                (Role::Writer, "Jane Doe".to_string())
            ]
        );
    }

    #[test]
    fn free_text_is_read_only_when_a_line_is_a_credit() {
        let d = "new song out now!! thanks to everyone who produced by hand\nprod. m8i | ig: m8i\nMixed by: Jane\nproducer tags are cool\nprod is what i do all day long";
        assert_eq!(
            pairs(from_description(d)),
            [
                (Role::Producer, "m8i".to_string()),
                (Role::Mixing, "Jane".to_string())
            ]
        );
        assert!(from_description("Directed by A\nProduced by Video Co").is_empty());
        assert!(from_description("prod. by me").is_empty());
    }
}
