//! Who is credited on each library song, by name.
//!
//! An artist line is split into one name per artist, for links only (tags
//! are never changed): at ";" (how files list several artists), at
//! "feat."-style words, and at ", ", " & ", " x " and " / " (how the app
//! and the sites list several artists). A line stays whole only when
//! MusicBrainz confirmed it as one artist ("Tyler, The Creator"). " and " never
//! splits ("Simon and Garfunkel").
//!
//! Each name also has a part in the song (`Part`), so being a guest on a song
//! isn't mistaken for having released it.

use std::collections::{HashMap, HashSet};

use murmur_core::names::{bracket_groups, compact, feature_of, tidy, FEATURE_WORDS};
use rusqlite::Connection;
use serde::Serialize;

/// A name's key: no case, spaces or punctuation.
pub fn key(name: &str) -> String {
    compact(name)
}

/// Separators that may or may not mean a list.
const SOFT: &[&str] = &[", ", " & ", " x ", " X ", " × ", " / "];

/// Separators that say two artists made a song together. A comma doesn't: the
/// sites list the guests after one too, without saying so.
const JOINT: &[&str] = &[" & ", " x ", " X ", " × ", " / "];

/// What an artist did on a song, as far as its names say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// It's their song: named first, or joined to the first ("A & B").
    Lead,
    /// Listed after the first name, with nothing saying whether they made it
    /// together or are a guest.
    Listed,
    /// A guest: named after "feat." in the artist line, the title or the
    /// album's name.
    Guest,
}

/// The certain parts of an artist line, split at ";" and feature words, and
/// whether each came after a feature word.
fn hard_parts(line: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    for piece in line.split(';') {
        let mut rest = piece.trim().to_string();
        let mut guest = false;
        // "A feat. B", "A (feat. B)", "A ft B".
        loop {
            let lower = rest.to_ascii_lowercase();
            let hit = FEATURE_WORDS
                .iter()
                .flat_map(|w| [format!(" ({w} "), format!(" [{w} "), format!(" {w} ")])
                .filter_map(|p| lower.find(&p).map(|i| (i, p.len())))
                .min();
            let Some((i, len)) = hit else { break };
            let main = rest[..i].trim().to_string();
            let feat = rest[i + len..]
                .trim()
                .trim_end_matches([')', ']'])
                .trim()
                .to_string();
            if !main.is_empty() {
                out.push((main, guest));
            }
            rest = feat;
            guest = true;
        }
        let rest = tidy(&rest);
        if !rest.is_empty() {
            out.push((rest, guest));
        }
    }
    out
}

fn soft_split(part: &str) -> Vec<String> {
    let mut pieces = vec![part.to_string()];
    for sep in SOFT {
        pieces = pieces
            .iter()
            .flat_map(|p| p.split(sep).map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty())
            .collect();
    }
    pieces
}

fn has_joint(part: &str) -> bool {
    JOINT.iter().any(|sep| part.contains(sep))
}

/// The guests a title (a song's or an album's) names, by key: "(feat. A & B)",
/// "ft. A", "(with A)", "(w/ A)".
fn guests_in(title: &str) -> HashSet<String> {
    let mut texts: Vec<String> = feature_of(title).into_iter().collect();
    for (inner, _) in bracket_groups(title) {
        let lower = inner.to_ascii_lowercase();
        if let Some(rest) = ["with ", "w/"].iter().find_map(|w| lower.strip_prefix(w)) {
            texts.push(inner[inner.len() - rest.len()..].to_string());
        }
    }
    let mut out = HashSet::new();
    for t in texts {
        // Whole as well as split: "Tyler, The Creator" is one guest.
        out.insert(key(&t));
        for p in soft_split(&t.replace(" and ", " & ")) {
            out.insert(key(&p));
        }
    }
    out.remove("");
    out
}

/// A library song's names, as `Index::build` reads them.
#[derive(Debug, Clone, Default)]
pub struct Line {
    pub id: i64,
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Index {
    /// Each song's artists, as written on it, in order.
    pub by_track: HashMap<i64, Vec<String>>,
    /// Each of those artists' part in the song, in the same order.
    parts: HashMap<i64, Vec<Part>>,
    /// Each artist (by key): their most common spelling and their songs.
    pub by_key: HashMap<String, Artist>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Artist {
    pub name: String,
    pub tracks: Vec<i64>,
    #[serde(skip)]
    spellings: HashMap<String, usize>,
}

impl Index {
    /// `whole`: keys of names MusicBrainz confirmed as one artist, kept unsplit.
    pub fn build(lines: &[Line], whole: &HashSet<String>) -> Index {
        let mut idx = Index::default();
        for line in lines {
            let id = line.id;
            let hard = hard_parts(&line.artist);
            let mut guests = guests_in(&line.title);
            guests.extend(line.album.as_deref().map(guests_in).unwrap_or_default());
            // "A & B", and nobody else but guests.
            let joint = hard.iter().filter(|(_, guest)| !guest).count() == 1
                && hard
                    .iter()
                    .any(|(p, guest)| !guest && !p.contains(", ") && has_joint(p));
            let mut names: Vec<String> = Vec::new();
            let mut parts: Vec<Part> = Vec::new();
            for (p, guest) in hard {
                let pieces = soft_split(&p);
                let split = pieces.len() > 1 && !whole.contains(&key(&p));
                let list = if split { pieces } else { vec![p] };
                for n in list {
                    let k = key(&n);
                    if k.is_empty() || names.iter().any(|x| key(x) == k) {
                        continue;
                    }
                    parts.push(if guest || guests.contains(&k) {
                        Part::Guest
                    } else if joint || !parts.contains(&Part::Lead) {
                        Part::Lead
                    } else {
                        Part::Listed
                    });
                    names.push(n);
                }
            }
            for n in &names {
                let a = idx.by_key.entry(key(n)).or_default();
                a.tracks.push(id);
                *a.spellings.entry(n.clone()).or_default() += 1;
            }
            if !names.is_empty() {
                idx.by_track.insert(id, names);
                idx.parts.insert(id, parts);
            }
        }
        for a in idx.by_key.values_mut() {
            let mut s: Vec<(&String, &usize)> = a.spellings.iter().collect();
            // Most used, then first alphabetically, so it's stable.
            s.sort_by(|x, y| y.1.cmp(x.1).then(x.0.cmp(y.0)));
            a.name = s.first().map(|x| x.0.clone()).unwrap_or_default();
        }
        idx
    }

    pub fn load(conn: &Connection) -> rusqlite::Result<Index> {
        let mut stmt = conn.prepare(
            "SELECT id, artist, title, album FROM tracks WHERE artist IS NOT NULL AND trim(artist) != '' AND hidden = 0",
        )?;
        let lines = stmt
            .query_map([], |r| {
                Ok(Line {
                    id: r.get(0)?,
                    artist: r.get(1)?,
                    title: r.get(2)?,
                    album: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut stmt = conn.prepare(
            "SELECT substr(key, 7) FROM artist_lookups WHERE key LIKE 'local:%' AND mbid IS NOT NULL",
        )?;
        let whole = stmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<HashSet<String>>>()?;
        Ok(Index::build(&lines, &whole))
    }

    pub fn get(&self, name: &str) -> Option<&Artist> {
        self.by_key.get(&key(name))
    }

    /// The part these names (keys of one artist) have in a song: the largest,
    /// when more than one of them is on it.
    pub fn part(&self, track: i64, mine: &HashSet<String>) -> Option<Part> {
        let names = self.by_track.get(&track)?;
        let parts = self.parts.get(&track)?;
        names
            .iter()
            .zip(parts)
            .filter(|(n, _)| mine.contains(&key(n)))
            .map(|(_, p)| *p)
            .min_by_key(|p| match p {
                Part::Lead => 0,
                Part::Listed => 1,
                Part::Guest => 2,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idx(lines: &[&str]) -> Index {
        let l: Vec<Line> = lines
            .iter()
            .enumerate()
            .map(|(i, s)| Line {
                id: i as i64 + 1,
                artist: s.to_string(),
                ..Default::default()
            })
            .collect();
        Index::build(&l, &HashSet::from(["tylerthecreator".to_string()]))
    }

    #[test]
    fn splits_only_certain_lists() {
        let i = idx(&[
            "Tyler, The Creator",
            "JID & Kenny Mason",
            "Kenny Mason",
            "JID",
            "A; B",
            "Drake feat. Future",
            "Otuka (ft. Lucy Bedroque)",
            "xaev, alyx trick",
            "Simon and Garfunkel",
        ]);
        assert_eq!(i.by_track[&1], ["Tyler, The Creator"]);
        assert_eq!(i.by_track[&2], ["JID", "Kenny Mason"]);
        assert_eq!(i.by_track[&5], ["A", "B"]);
        assert_eq!(i.by_track[&6], ["Drake", "Future"]);
        assert_eq!(i.by_track[&7], ["Otuka", "Lucy Bedroque"]);
        assert_eq!(i.by_track[&8], ["xaev", "alyx trick"]);
        assert_eq!(i.by_track[&9], ["Simon and Garfunkel"]);
        assert_eq!(i.get("kenny mason").unwrap().tracks, [2, 3]);
    }

    #[test]
    fn most_used_spelling_wins() {
        let i = idx(&["otuka", "Otuka", "Otuka"]);
        assert_eq!(i.get("OTUKA").unwrap().name, "Otuka");
        assert_eq!(i.get("otuka").unwrap().tracks, [1, 2, 3]);
    }

    #[test]
    fn tells_guests_from_leads() {
        use Part::*;
        let parts = |artist: &str, title: &str, album: Option<&str>| {
            let l = Line {
                id: 1,
                artist: artist.into(),
                title: title.into(),
                album: album.map(str::to_string),
            };
            Index::build(&[l], &HashSet::new()).parts[&1].clone()
        };
        // Named in the title or the album, however the artists are listed.
        let feat = "baby u chosen (feat lucy bedroque)";
        assert_eq!(parts("one2nine3, Lucy Bedroque", feat, None), [Lead, Guest]);
        assert_eq!(parts("Lucy Bedroque; one2nine3", feat, None), [Guest, Lead]);
        assert_eq!(
            parts("one2nine3 & Lucy Bedroque", feat, None),
            [Lead, Guest]
        );
        assert_eq!(parts("Lucy Bedroque", feat, None), [Guest]);
        assert_eq!(parts("A, B", "song", Some("song (feat. B)")), [Lead, Guest]);
        assert_eq!(
            parts("A, B, C", "song [ft. B and C]", None),
            [Lead, Guest, Guest]
        );
        assert_eq!(parts("A, B", "song (w/ B)", None), [Lead, Guest]);
        // Named in the artist line.
        assert_eq!(parts("A feat. B", "song", None), [Lead, Guest]);
        assert_eq!(parts("A & B (ft. C)", "song", None), [Lead, Lead, Guest]);
        // Made together, or nothing says.
        assert_eq!(parts("A x B", "song", None), [Lead, Lead]);
        assert_eq!(parts("A, B", "song", None), [Lead, Listed]);
        assert_eq!(parts("A, B & C", "song", None), [Lead, Listed, Listed]);
    }
}
