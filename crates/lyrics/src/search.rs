//! Lyric search: finds the songs whose words contain what was typed.
//!
//! Forgiving on purpose: case, punctuation and apostrophes don't count
//! ("dont" finds "don't"), words of 4 letters or more may have one typo and
//! words of 8 or more two, and the last word may be unfinished. The words
//! must come in the order typed, one after another, across line breaks too.

use murmur_core::names::fold;
use serde::Serialize;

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

struct Word {
    text: String,
    line: usize,
}

fn words_of(lines: &[&str]) -> Vec<Word> {
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        for w in fold(l).split(' ').filter(|w| !w.is_empty()) {
            out.push(Word {
                text: w.to_string(),
                line: i,
            });
        }
    }
    out
}

/// The best place the typed words appear: (first word, last word, typos).
fn best_match(query: &[String], words: &[Word]) -> Option<(usize, usize, u32)> {
    if query.is_empty() || words.len() < query.len() {
        return None;
    }
    let mut best: Option<(usize, usize, u32)> = None;
    for start in 0..=words.len() - query.len() {
        let mut total = 0;
        let mut ok = true;
        for (k, q) in query.iter().enumerate() {
            match word_match(q, &words[start + k].text, k + 1 == query.len()) {
                Some(d) => total += d,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && best.is_none_or(|(_, _, t)| total < t) {
            best = Some((start, start + query.len() - 1, total));
            if total == 0 {
                break;
            }
        }
    }
    best
}

/// Searches the songs' words. Exact matches first, then library songs, then
/// by title.
pub fn search(query: &str, songs: &[Searchable]) -> Vec<Hit> {
    let q: Vec<String> = fold(query)
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    if q.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<Hit> = Vec::new();
    for s in songs {
        let lines: Vec<&str> = s.plain.lines().collect();
        let words = words_of(&lines);
        let Some((first, last, typos)) = best_match(&q, &words) else {
            continue;
        };
        let (l1, l2) = (words[first].line, words[last].line);
        let line = lines[l1].trim().to_string();
        // The time of that line: the n-th line of the plain text is the n-th
        // line with words among the synced lines.
        let time = s.synced.as_ref().and_then(|sy| {
            let non_blank = lines[..l1].iter().filter(|l| !l.trim().is_empty()).count();
            sy.iter()
                .filter(|l| !l.text.trim().is_empty())
                .nth(non_blank)
                .map(|l| l.time)
        });
        hits.push(Hit {
            track_id: s.track_id,
            url: s.url.clone(),
            title: s.title.clone(),
            artist: s.artist.clone(),
            duration: s.duration,
            cover_url: s.cover_url.clone(),
            line,
            next_line: (l2 > l1).then(|| lines[l2].trim().to_string()),
            time,
            source: s.source.clone(),
            typos,
        });
    }
    hits.sort_by(|a, b| {
        a.typos
            .cmp(&b.typos)
            .then(b.track_id.is_some().cmp(&a.track_id.is_some()))
            .then(a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    hits.truncate(LIMIT);
    hits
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
        b.synced = Some(vec![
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
