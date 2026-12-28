//! Lyric search: finds the songs whose words contain what was typed.
//!
//! Forgiving on purpose: case, punctuation and apostrophes don't count
//! ("dont" finds "don't"), neither do accents ("a la mode" finds "à la
//! mode"), words of 4 letters or more may have one typo and words of 8 or
//! more two, and the last word may be unfinished. The words must come in the
//! order typed, one after another, across line breaks too. Japanese and
//! Chinese aren't written with spaces, so each of their characters counts as
//! a word: any run of a line finds it.
//!
//! Each song's words are prepared once and kept ([`Index`]), and a typed word
//! is compared once with each different word, not with every line of every
//! song, so thousands of songs stay quick.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use murmur_core::names::fold;
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::lrc::Line;
use crate::store::Searchable;

/// Most results one search returns.
pub const LIMIT: usize = 50;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Hit {
    pub track_id: Option<i64>,
    pub url: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    pub cover_url: Option<String>,
    /// The line the match starts on, as written.
    pub line: String,
    /// The line after it, when the match runs on to it.
    pub next_line: Option<String>,
    /// When that line is sung (synced lyrics only), in seconds.
    pub time: Option<f64>,
    pub source: String,
    /// How many letters were off; 0 is exact.
    pub typos: u32,
}

/// Edit distance, stopping early once it's over `max`.
fn distance(a: &str, b: &str, max: u32) -> Option<u32> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) as u32 > max {
        return None;
    }
    let mut prev: Vec<u32> = (0..=b.len() as u32).collect();
    let mut cur = vec![0u32; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i as u32;
        let mut best = cur[0];
        for j in 1..=b.len() {
            let cost = u32::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            best = best.min(cur[j]);
        }
        if best > max {
            return None;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    (prev[b.len()] <= max).then_some(prev[b.len()])
}

fn allowed(word: &str) -> u32 {
    match word.chars().count() {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// How far a lyric word is from a typed word, if close enough. The last typed
/// word may be the start of the lyric word.
fn word_match(typed: &str, word: &str, last: bool) -> Option<u32> {
    if typed == word {
        return Some(0);
    }
    if last && typed.chars().count() >= 2 && word.starts_with(typed) {
        return Some(0);
    }
    let max = allowed(typed);
    if max == 0 {
        return None;
    }
    if let Some(d) = distance(typed, word, max) {
        return Some(d);
    }
    if last && word.chars().count() > typed.chars().count() {
        // An unfinished last word with a typo: compare with the same length.
        let start: String = word.chars().take(typed.chars().count()).collect();
        return distance(typed, &start, max);
    }
    None
}

/// Accents and the other apostrophes don't count.
fn simplified(s: &str) -> Cow<'_, str> {
    if s.is_ascii() {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'ʼ' | '´' | '`' | '＇' => out.push('\''),
            'ё' | 'Ё' => out.push('е'),
            // An accent written as its own mark.
            '\u{300}'..='\u{36f}' => {}
            c if c.is_ascii() => out.push(c),
            c => match std::iter::once(c).nfd().next() {
                Some(base) if base.is_ascii_alphabetic() => out.push(base),
                _ => out.push(c),
            },
        }
    }
    Cow::Owned(out)
}

/// Japanese kana and Chinese characters.
fn unspaced(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}' | '\u{ff66}'..='\u{ff9f}')
}

fn split_words(text: &str) -> Vec<String> {
    let folded = fold(&simplified(text));
    let mut out = Vec::new();
    for w in folded.split(' ') {
        let mut start = 0;
        for (i, c) in w.char_indices() {
            if unspaced(c) {
                if start < i {
                    out.push(w[start..i].to_string());
                }
                start = i + c.len_utf8();
                out.push(c.to_string());
            }
        }
        if start < w.len() {
            out.push(w[start..].to_string());
        }
    }
    out
}

/// One song's words, ready to be searched.
struct Prepared {
    /// The lines with something written on them, and when each is sung.
    lines: Vec<(String, Option<f64>)>,
    /// Every word in order: which word it is, and the line it's on.
    words: Vec<(u32, u32)>,
}

/// The words of the songs searched so far.
#[derive(Default)]
pub struct Index {
    vocabulary: Vec<String>,
    ids: HashMap<String, u32>,
    /// By a hash of the song's lyrics, so changed lyrics are prepared again.
    songs: HashMap<u64, Arc<Prepared>>,
}

fn key_of(s: &Searchable) -> u64 {
    let mut h = DefaultHasher::new();
    s.plain.hash(&mut h);
    s.synced.hash(&mut h);
    h.finish()
}

impl Index {
    fn prepare(&mut self, s: &Searchable) -> Prepared {
        // The timed lines where there are some: the line found then has its
        // own time.
        let synced: Option<Vec<Line>> = s
            .synced
            .as_deref()
            .and_then(|j| serde_json::from_str(j).ok());
        let lines: Vec<(String, Option<f64>)> = match synced {
            Some(l) => l
                .into_iter()
                .map(|l| (l.text.trim().to_string(), (!l.untimed).then_some(l.time)))
                .filter(|l| !l.0.is_empty())
                .collect(),
            None => s
                .plain
                .lines()
                .map(|l| (l.trim().to_string(), None))
                .filter(|l| !l.0.is_empty())
                .collect(),
        };
        let mut words = Vec::new();
        for (n, (text, _)) in lines.iter().enumerate() {
            for w in split_words(text) {
                let id = match self.ids.get(&w) {
                    Some(&id) => id,
                    None => {
                        let id = self.vocabulary.len() as u32;
                        self.vocabulary.push(w.clone());
                        self.ids.insert(w, id);
                        id
                    }
                };
                words.push((id, n as u32));
            }
        }
        Prepared { lines, words }
    }

    /// Prepares every song's words ahead, so the first search is quick too.
    pub fn prepare_all(&mut self, songs: &[Searchable]) {
        for s in songs {
            let key = key_of(s);
            if !self.songs.contains_key(&key) {
                let p = Arc::new(self.prepare(s));
                self.songs.insert(key, p);
            }
        }
    }

    /// Searches the songs' words. Exact matches first, then library songs,
    /// then by title.
    pub fn search(&mut self, query: &str, songs: &[Searchable]) -> Vec<Hit> {
        let q = split_words(query);
        if q.is_empty() {
            return Vec::new();
        }
        let mut seen = HashSet::with_capacity(songs.len());
        let prepared: Vec<Arc<Prepared>> = songs
            .iter()
            .map(|s| {
                let key = key_of(s);
                seen.insert(key);
                match self.songs.get(&key) {
                    Some(p) => p.clone(),
                    None => {
                        let p = Arc::new(self.prepare(s));
                        self.songs.insert(key, p.clone());
                        p
                    }
                }
            })
            .collect();
        // Lyrics that are gone or were replaced.
        if self.songs.len() > seen.len() + 100 {
            self.songs.retain(|k, _| seen.contains(k));
        }
        // How far each known word is from each typed one.
        let off: Vec<Vec<Option<u8>>> = q
            .iter()
            .enumerate()
            .map(|(k, typed)| {
                let last = k + 1 == q.len();
                self.vocabulary
                    .iter()
                    .map(|w| word_match(typed, w, last).map(|d| d as u8))
                    .collect()
            })
            .collect();

        let mut hits: Vec<Hit> = Vec::new();
        for (s, p) in songs.iter().zip(&prepared) {
            let Some((first, last, typos)) = best_match(&off, &p.words) else {
                continue;
            };
            let (l1, l2) = (p.words[first].1 as usize, p.words[last].1 as usize);
            let (line, time) = p.lines[l1].clone();
            hits.push(Hit {
                track_id: s.track_id,
                url: s.url.clone(),
                title: s.title.clone(),
                artist: s.artist.clone(),
                duration: s.duration,
                cover_url: s.cover_url.clone(),
                line,
                next_line: (l2 > l1).then(|| p.lines[l2].0.clone()),
                time,
                source: s.source.clone(),
                typos,
            });
        }
        hits.sort_by(|a, b| {
            a.typos
                .cmp(&b.typos)
                .then(b.track_id.is_some().cmp(&a.track_id.is_some()))
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        hits.truncate(LIMIT);
        hits
    }
}

/// The best place the typed words appear: (first word, last word, typos).
fn best_match(off: &[Vec<Option<u8>>], words: &[(u32, u32)]) -> Option<(usize, usize, u32)> {
    if off.is_empty() || words.len() < off.len() {
        return None;
    }
    let mut best: Option<(usize, usize, u32)> = None;
    for start in 0..=words.len() - off.len() {
        let total = off
            .iter()
            .zip(&words[start..])
            .try_fold(0u32, |sum, (of, w)| {
                of[w.0 as usize].map(|d| sum + d as u32)
            });
        let Some(total) = total else { continue };
        if best.is_none_or(|(_, _, t)| total < t) {
            best = Some((start, start + off.len() - 1, total));
            if total == 0 {
                break;
            }
        }
    }
    best
}

/// One search over songs nothing is kept for.
pub fn search(query: &str, songs: &[Searchable]) -> Vec<Hit> {
    Index::default().search(query, songs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lrc::Line;

    fn song(title: &str, plain: &str) -> Searchable {
        Searchable {
            track_id: Some(1),
            url: None,
            title: title.into(),
            artist: Some("A".into()),
            duration: None,
            cover_url: None,
            source: "lrclib".into(),
            plain: plain.into(),
            synced: None,
        }
    }

    fn timed(lines: Vec<Line>) -> Option<String> {
        Some(serde_json::to_string(&lines).unwrap())
    }

    #[test]
    fn accents_and_other_apostrophes_dont_count() {
        let songs = vec![song(
            "One",
            "Pie à la mode\nI donʼt know\nBeyonce\u{301} said",
        )];
        assert_eq!(search("a la mode", &songs)[0].typos, 0);
        assert_eq!(search("dont know", &songs)[0].typos, 0);
        assert_eq!(search("beyonce said", &songs)[0].typos, 0);
    }

    #[test]
    fn any_run_of_a_japanese_line_finds_it() {
        let songs = vec![song("One", "君の名前を呼んでいる\nがらす")];
        let h = search("名前を呼ん", &songs);
        assert_eq!(h[0].line, "君の名前を呼んでいる");
        assert_eq!(search("がら", &songs).len(), 1);
        assert_eq!(search("から", &songs).len(), 0, "が is not か");
    }

    #[test]
    fn a_timed_line_has_its_own_time_and_an_untimed_one_none() {
        let mut s = song("One", "not what is searched");
        s.synced = timed(vec![
            Line::new(3.0, "first words"),
            Line {
                untimed: true,
                ..Line::new(3.0, "no time here")
            },
        ]);
        assert_eq!(
            search("first words", std::slice::from_ref(&s))[0].time,
            Some(3.0)
        );
        assert_eq!(search("no time", &[s])[0].time, None);
    }

    #[test]
    fn what_is_kept_follows_changed_lyrics() {
        let mut index = Index::default();
        assert_eq!(
            index.search("old words", &[song("One", "old words")]).len(),
            1
        );
        let changed = [song("One", "new words")];
        assert_eq!(index.search("old words", &changed).len(), 0);
        assert_eq!(index.search("new words", &changed).len(), 1);
    }

    #[test]
    fn apostrophes_and_case_dont_count() {
        let songs = vec![song("One", "I said Don't let me go\nsecond line")];
        let h = search("dont LET me", &songs);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].line, "I said Don't let me go");
        assert_eq!(h[0].typos, 0);
    }

    #[test]
    fn typos_are_forgiven_by_word_length() {
        let songs = vec![song("One", "running through the midnight city")];
        assert_eq!(search("runnin thru the", &songs).len(), 0); // "thru" is 4 letters, 3 off
        assert_eq!(search("runnig through", &songs)[0].typos, 1);
        assert_eq!(search("midnigt city", &songs).len(), 1);
        assert_eq!(search("tha", &songs).len(), 0); // short words must be exact (or a prefix)
    }

    #[test]
    fn crosses_line_breaks_and_takes_unfinished_words() {
        let songs = vec![song("One", "end of one line\nstart of the next")];
        let h = search("one line start of th", &songs);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].line, "end of one line");
        assert_eq!(h[0].next_line.as_deref(), Some("start of the next"));
    }

    #[test]
    fn exact_matches_come_first_and_times_come_along() {
        let mut a = song("Typo", "hello wurld");
        a.title = "B".into();
        let mut b = song("Exact", "intro\n\nhello world");
        b.synced = timed(vec![
            Line::new(1.0, "intro"),
            Line::new(2.0, ""),
            Line::new(5.5, "hello world"),
        ]);
        let h = search("hello world", &[a, b]);
        assert_eq!(h[0].title, "Exact");
        assert_eq!(h[0].time, Some(5.5));
        assert_eq!(h[1].typos, 1);
    }
}
