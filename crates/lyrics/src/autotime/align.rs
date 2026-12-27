//! Lining lyrics up with what a speech model hears. The model
//! gives, for every moment of the isolated singing, how likely each letter is.
//! Each line's letters are placed where they fit best, in order, and a line
//! keeps its time only if what's heard there reads like it: a guessed time is
//! worse than none.

use std::collections::{HashMap, HashSet};

use unicode_normalization::UnicodeNormalization;

use crate::romanize::{self, japanese};
use crate::translate;

/// How much blank is held back when reading back what was heard: sung letters
/// are drawn out, and the models are shy about them.
const HEARD_LIFT: f32 = 3.0;
/// Below this share of sure lines the words probably aren't this song's, and
/// no line is timed.
const WHOLE_SONG: f64 = 0.25;
/// Longest alignment (moments × places in the lyrics) it will try.
const MAX_CELLS: usize = 600_000_000;
/// A first sound or two placed this long before the rest of their line may
/// be strays, left over from the singing before.
const STRAY_GAP: f64 = 1.2;

/// Which model listens. Japanese and Russian have their own, which hear far
/// more of the singing than the one that does every other language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hearing {
    /// Hears Japanese sounds.
    Japanese,
    /// Hears Russian letters.
    Russian,
    /// Hears the letters of most languages.
    General,
}

impl Hearing {
    /// Its own model when most of the lines are in that language.
    pub fn of(lines: &[&str]) -> Hearing {
        let Some(language) = romanize::language(lines) else {
            return Hearing::General;
        };
        let hearing = match language {
            l if l == translate::JAPANESE => Hearing::Japanese,
            l if l == translate::RUSSIAN => Hearing::Russian,
            _ => return Hearing::General,
        };
        let inside = romanize::lines_in(lines, language);
        let with_words = lines
            .iter()
            .filter(|l| l.chars().any(char::is_alphabetic))
            .count();
        if 2 * inside.into_iter().filter(|i| *i).count() >= with_words {
            hearing
        } else {
            Hearing::General
        }
    }

    /// How alike the heard sounds and the line's must be for its time to
    /// count. Measured on real recordings (tests/autotime_measure.rs).
    fn sure(self) -> f64 {
        match self {
            Hearing::Japanese => 0.7,
            Hearing::Russian => 0.6,
            Hearing::General => 0.45,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Script {
    Latin,
    Cyrillic,
    Kana,
    Han,
    Hangul,
    Other,
}

fn script(c: char) -> Script {
    match c as u32 {
        0x41..=0x24F | 0x1E00..=0x1EFF => Script::Latin,
        0x400..=0x52F => Script::Cyrillic,
        0x3040..=0x30FF | 0x31F0..=0x31FF => Script::Kana,
        0x3005 | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF => Script::Han,
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => Script::Hangul,
        _ => Script::Other,
    }
}

/// The Japanese model's sounds, in its order; the first is its blank.
const SOUNDS: [&str; 48] = [
    "PAD", "UNK", "SOS", "EOS", "a", "i", "u", "e", "o", "I", "U", "k", "g", "s", "z", "t", "d",
    "n", "h", "b", "p", "m", "y", "r", "w", "f", "j", "v", "N", "cl", "sh", "ch", "ts", "ky", "gy",
    "hy", "by", "py", "my", "ny", "ry", "fy", "ty", "dy", "kw", "gw", "pau", "sil",
];
/// Heard as one: a vowel and its devoiced twin.
const TWINS: [(usize, usize); 2] = [(5, 9), (6, 10)];

/// The Russian model's letters: a space, the alphabet without "ё", a blank.
const RUSSIAN_SPACE: usize = 0;
const RUSSIAN_BLANK: usize = 33;

fn russian_letter(c: char) -> Option<usize> {
    match c {
        'а'..='я' => Some(c as usize - 'а' as usize + 1),
        'ё' => russian_letter('е'),
        _ => None,
    }
}

/// The general model's letters.
pub struct Vocabulary {
    by_letter: HashMap<char, usize>,
    letters: Vec<Option<char>>,
    space: usize,
}

impl Vocabulary {
    /// Reads `tokens.txt`: one `token number` per line.
    pub fn parse(tokens: &str) -> Option<Vocabulary> {
        let mut by_letter = HashMap::new();
        let mut letters = Vec::new();
        for line in tokens.lines() {
            let (token, id) = line.rsplit_once(' ')?;
            let id: usize = id.parse().ok()?;
            if id >= letters.len() {
                letters.resize(id + 1, None);
            }
            let mut chars = token.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                letters[id] = Some(c);
                by_letter.insert(c, id);
            }
        }
        let space = *by_letter.get(&' ')?;
        Some(Vocabulary {
            by_letter,
            letters,
            space,
        })
    }

    pub fn size(&self) -> usize {
        self.letters.len()
    }

    /// A line as the model's letters: spaces between words, punctuation and
    /// digits left out.
    fn ids(&self, line: &str) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for c in line.to_lowercase().nfkc() {
            if c.is_whitespace() {
                if out.last().is_some_and(|l| *l != self.space) {
                    out.push(self.space);
                }
            } else if c.is_alphabetic() || c == '\'' {
                out.extend(self.by_letter.get(&c));
            }
        }
        out
    }
}

pub struct Listener {
    hearing: Hearing,
    lines: Vec<Vec<usize>>,
    /// What the model may hear, blank first.
    allowed: Vec<usize>,
    /// The lyrics' own sounds, blank first: all that's kept of each moment
    /// besides what was heard.
    kept: Vec<usize>,
    column: HashMap<usize, usize>,
    blank: usize,
    /// Between words and lines, where the model has such a thing.
    space: Option<usize>,
    /// Per moment, the likelihood (log) of each kept sound.
    odds: Vec<f32>,
    /// Per moment, what was heard (blank mostly).
    heard: Vec<usize>,
}

impl Listener {
    /// For the general model. What the lyrics are written in decides which
    /// letters it may hear: left to all of them it drifts into other writing
    /// systems on sung voices.
    pub fn general(vocabulary: &Vocabulary, lines: &[&str]) -> Listener {
        let ids: Vec<Vec<usize>> = lines.iter().map(|l| vocabulary.ids(l)).collect();
        let mut scripts: HashSet<Script> = ids
            .iter()
            .flatten()
            .filter_map(|i| vocabulary.letters[*i])
            .filter(|c| c.is_alphabetic())
            .map(script)
            .collect();
        if scripts.contains(&Script::Kana) {
            scripts.insert(Script::Han);
        }
        const BLANK: usize = 0;
        let allowed = std::iter::once(BLANK)
            .chain((0..vocabulary.size()).filter(|i| {
                *i != BLANK
                    && (*i == vocabulary.space
                        || vocabulary.letters[*i]
                            .is_some_and(|c| c == '\'' || scripts.contains(&script(c))))
            }))
            .collect();
        Listener::new(
            Hearing::General,
            ids,
            allowed,
            BLANK,
            Some(vocabulary.space),
        )
    }

    /// For the Japanese model: lines as the sounds they're read with. A line
    /// with no Japanese in it isn't looked for.
    pub fn japanese(lines: &[&str]) -> Listener {
        let ids = lines
            .iter()
            .map(|line| {
                if !line.chars().any(japanese::is_japanese) {
                    return Vec::new();
                }
                japanese::phonemes(line)
                    .iter()
                    .filter_map(|p| SOUNDS.iter().position(|s| s == p))
                    .collect()
            })
            .collect();
        Listener::new(Hearing::Japanese, ids, (0..SOUNDS.len()).collect(), 0, None)
    }

    /// For the Russian model.
    pub fn russian(lines: &[&str]) -> Listener {
        let ids = lines
            .iter()
            .map(|line| {
                let mut out: Vec<usize> = Vec::new();
                for c in line.to_lowercase().nfkc() {
                    if c.is_whitespace() {
                        if out.last().is_some_and(|l| *l != RUSSIAN_SPACE) {
                            out.push(RUSSIAN_SPACE);
                        }
                    } else {
                        out.extend(russian_letter(c));
                    }
                }
                // Punctuation alone, or another alphabet: nothing to find.
                if out.iter().all(|i| *i == RUSSIAN_SPACE) {
                    out.clear();
                }
                out
            })
            .collect();
        let allowed = std::iter::once(RUSSIAN_BLANK)
            .chain(0..RUSSIAN_BLANK)
            .collect();
        Listener::new(
            Hearing::Russian,
            ids,
            allowed,
            RUSSIAN_BLANK,
            Some(RUSSIAN_SPACE),
        )
    }

    fn new(
        hearing: Hearing,
        lines: Vec<Vec<usize>>,
        allowed: Vec<usize>,
        blank: usize,
        space: Option<usize>,
    ) -> Listener {
        let mut kept: Vec<usize> = lines.iter().flatten().copied().chain(space).collect();
        kept.sort_unstable();
        kept.dedup();
        kept.retain(|i| *i != blank);
        kept.insert(0, blank);
        let column = kept.iter().enumerate().map(|(c, i)| (*i, c)).collect();
        Listener {
            hearing,
            lines,
            allowed,
            kept,
            column,
            blank,
            space,
            odds: Vec::new(),
            heard: Vec::new(),
        }
    }

    /// Whether there's any line with something to look for.
    pub fn anything_to_find(&self) -> bool {
        self.lines.iter().any(|l| !l.is_empty())
    }

    /// Which lines are looked for at all.
    pub fn looks_for(&self) -> impl Iterator<Item = bool> + '_ {
        self.lines.iter().map(|l| !l.is_empty())
    }

    /// Takes the model's raw scores for one moment.
    pub fn hear(&mut self, scores: &[f32]) {
        let mut scores = scores.to_vec();
        if self.hearing == Hearing::Japanese {
            for (keep, twin) in TWINS {
                if let (Some(&a), Some(&b)) = (scores.get(keep), scores.get(twin)) {
                    let top = a.max(b);
                    scores[keep] = top + ((a - top).exp() + (b - top).exp()).ln();
                    scores[twin] = f32::MIN;
                }
            }
        }
        let score = |i: usize| scores.get(i).copied().unwrap_or(f32::MIN);
        let top = self
            .allowed
            .iter()
            .map(|i| score(*i))
            .fold(f32::MIN, f32::max);
        let total: f32 = self.allowed.iter().map(|i| (score(*i) - top).exp()).sum();
        let norm = top + total.ln();
        self.odds.extend(self.kept.iter().map(|i| score(*i) - norm));
        let mut best = (self.blank, score(self.blank) - HEARD_LIFT);
        for &i in &self.allowed {
            if i != self.blank && score(i) > best.1 {
                best = (i, score(i));
            }
        }
        self.heard.push(best.0);
    }

    /// When each line starts, in moments; `None` where it isn't sure.
    /// `per_second` is how many moments the model hears in a second.
    pub fn line_starts(&self, per_second: f64) -> Result<Vec<Option<usize>>, String> {
        let mut letters: Vec<usize> = Vec::new();
        let mut spans = Vec::with_capacity(self.lines.len());
        for line in &self.lines {
            let from = letters.len();
            letters.extend(line.iter().map(|i| self.column[i]));
            spans.push(from..letters.len());
            if let (Some(space), false) = (self.space, line.is_empty()) {
                letters.push(self.column[&space]);
            }
        }
        let width = self.kept.len();
        let path = align(&self.odds, width, &letters)?;
        let after = |seconds: f64| (seconds * per_second) as usize;
        let mut starts = Vec::with_capacity(spans.len());
        let mut sure = 0;
        let mut with_words = 0;
        for (span, line) in spans.into_iter().zip(&self.lines) {
            if line.is_empty() {
                starts.push(None);
                continue;
            }
            with_words += 1;
            // Letter `n` is state `2n + 1`, and the path visits them in order.
            let firsts: Vec<usize> = span
                .clone()
                .filter_map(|n| path.binary_search(&(2 * n + 1)).ok())
                .map(|mut at| {
                    while at > 0 && path[at - 1] == path[at] {
                        at -= 1;
                    }
                    at
                })
                .collect();
            let last = path.iter().rposition(|s| *s == 2 * (span.end - 1) + 1);
            let (Some(last), false) = (last, firsts.is_empty()) else {
                starts.push(None);
                continue;
            };
            let start = firsts[self.strays(line, span.start, &letters, &firsts, per_second)];
            let from = start.saturating_sub(after(0.1));
            let to = (last + after(0.125) + 1).min(self.heard.len());
            let ok = alike(&self.said(line), &self.read(from, to)) >= self.hearing.sure();
            sure += usize::from(ok);
            starts.push(ok.then_some(start));
        }
        if (sure as f64) < WHOLE_SONG * with_words as f64 {
            starts.iter_mut().for_each(|s| *s = None);
        }
        Ok(starts)
    }

    /// How many of a line's first sounds to pass over as strays: ones placed
    /// well before the rest. Only for the models it was measured to help.
    fn strays(
        &self,
        line: &[usize],
        from: usize,
        letters: &[usize],
        firsts: &[usize],
        per_second: f64,
    ) -> usize {
        if self.hearing == Hearing::General {
            return 0;
        }
        let n = firsts.len();
        let said = self.said(line);
        let head = &said[..said.len().min(6)];
        // How much of the line's opening is heard from a moment on.
        let opening = |at: usize| {
            let from = at.saturating_sub((0.3 * per_second) as usize);
            let to = (at + (1.5 * per_second) as usize).min(self.heard.len());
            let heard = self.read(from, to);
            shared(head, &heard[..heard.len().min(9)])
        };
        let mut start = 0;
        for k in 1..n.min((n / 3).max(2)).min(6) {
            if (firsts[k] - firsts[k - 1]) as f64 <= STRAY_GAP * per_second {
                continue;
            }
            let stray = match self.hearing {
                // The line's opening is heard at least as well from here.
                Hearing::Japanese => opening(firsts[k]) >= opening(firsts[start]),
                // What's before wasn't clearly heard.
                _ => {
                    let odds =
                        |i: usize| self.odds[firsts[i] * self.kept.len() + letters[from + i]].exp();
                    (start..k).map(odds).sum::<f32>() / (k - start) as f32 <= 0.6
                }
            };
            if stray {
                start = k;
            }
        }
        start
    }

    fn said(&self, line: &[usize]) -> Vec<usize> {
        line.iter()
            .copied()
            .filter(|i| Some(*i) != self.space)
            .collect()
    }

    /// What was heard between two moments: repeats and blanks dropped.
    fn read(&self, from: usize, to: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut last = self.blank;
        for &i in &self.heard[from..to] {
            if i != last && i != self.blank && Some(i) != self.space {
                out.push(i);
            }
            last = i;
        }
        out
    }
}

/// How alike two runs of letters are, 0 to 1: twice the letters they share in
/// order (longest common runs first) over both lengths.
fn alike(a: &[usize], b: &[usize]) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 0.0;
    }
    2.0 * shared(a, b) as f64 / (a.len() + b.len()) as f64
}

fn shared(a: &[usize], b: &[usize]) -> usize {
    let (mut at_a, mut at_b, mut len) = (0, 0, 0);
    let mut row = vec![0usize; b.len() + 1];
    for (i, x) in a.iter().enumerate() {
        for j in (0..b.len()).rev() {
            row[j + 1] = if *x == b[j] { row[j] + 1 } else { 0 };
            if row[j + 1] > len {
                len = row[j + 1];
                at_a = i + 1 - len;
                at_b = j + 1 - len;
            }
        }
    }
    if len == 0 {
        return 0;
    }
    len + shared(&a[..at_a], &b[..at_b]) + shared(&a[at_a + len..], &b[at_b + len..])
}

/// The best way through the recording that says `letters` in order, with
/// blanks allowed between them (a doubled letter needs one). Returns, for
/// every moment, the state it's in: letter `n` is `2n + 1`, the blanks are
/// even. `odds` holds `width` numbers per moment, blank in the first.
fn align(odds: &[f32], width: usize, letters: &[usize]) -> Result<Vec<usize>, String> {
    let moments = odds.len() / width.max(1);
    let states = 2 * letters.len() + 1;
    if letters.is_empty() || moments < letters.len() {
        return Err("there are more words than the recording has room for".into());
    }
    if moments.saturating_mul(states) > MAX_CELLS {
        return Err("this song and its lyrics are too long to line up".into());
    }
    let letter = |s: usize| if s % 2 == 1 { letters[s / 2] } else { 0 };
    let mut now = vec![f32::NEG_INFINITY; states];
    let mut next = now.clone();
    now[0] = odds[0];
    now[1] = odds[letter(1)];
    // How far back each state came from, per moment.
    let mut steps = vec![0u8; moments * states];
    for t in 1..moments {
        let row = &odds[t * width..(t + 1) * width];
        for s in 0..states {
            let (mut best, mut back) = (now[s], 0);
            if s >= 1 && now[s - 1] > best {
                (best, back) = (now[s - 1], 1);
            }
            // Straight from the letter before, unless it's the same one.
            if s >= 3 && s % 2 == 1 && letter(s) != letter(s - 2) && now[s - 2] > best {
                (best, back) = (now[s - 2], 2);
            }
            next[s] = best + row[letter(s)];
            steps[t * states + s] = back;
        }
        std::mem::swap(&mut now, &mut next);
    }
    let mut s = if now[states - 1] >= now[states - 2] {
        states - 1
    } else {
        states - 2
    };
    let mut path = vec![0; moments];
    for t in (0..moments).rev() {
        path[t] = s;
        s -= steps[t * states + s] as usize;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKENS: &str = "<blk> 0\n  1\na 2\nb 3\nc 4\nd 5\nж 6\n' 7";

    /// A recording where the model is certain of one letter per moment
    /// (`.` is blank, `_` a space).
    fn heard(listener: &mut Listener, v: &Vocabulary, what: &str) {
        for c in what.chars() {
            let id = match c {
                '.' => 0,
                '_' => v.space,
                c => v.by_letter[&c],
            };
            let mut scores = vec![0.0; v.size()];
            scores[id] = 12.0;
            listener.hear(&scores);
        }
    }

    #[test]
    fn lines_get_the_moment_they_are_sung() {
        let v = Vocabulary::parse(TOKENS).unwrap();
        let mut l = Listener::general(&v, &["Ab, cd!", "", "dd a"]);
        heard(&mut l, &v, "....ab_cd......d.d_a....");
        assert_eq!(l.line_starts(50.0).unwrap(), vec![Some(4), None, Some(15)]);
    }

    #[test]
    fn a_line_that_is_not_heard_stays_untimed() {
        let v = Vocabulary::parse(TOKENS).unwrap();
        let mut l = Listener::general(&v, &["abab", "cccc", "dada"]);
        heard(&mut l, &v, "..abab..........dada....");
        let starts = l.line_starts(50.0).unwrap();
        assert_eq!(starts[0], Some(2));
        assert_eq!(starts[1], None);
        assert_eq!(starts[2], Some(16));
    }

    #[test]
    fn other_songs_words_time_nothing() {
        let v = Vocabulary::parse(TOKENS).unwrap();
        let mut l = Listener::general(&v, &["cccc", "cccc", "cccc", "cccc", "abab"]);
        heard(&mut l, &v, "..abab..dada..bdbd..abab..dada..abab..");
        assert!(l.line_starts(50.0).unwrap().iter().all(Option::is_none));
    }

    #[test]
    fn japanese_lines_are_read_as_sounds() {
        assert_eq!(
            japanese::phonemes("君の声"),
            ["k", "i", "m", "i", "n", "o", "k", "o", "e"]
        );
        // Each language goes to its own model, mostly English to the general one.
        assert_eq!(Hearing::of(&["君の声", "ずっと"]), Hearing::Japanese);
        assert_eq!(Hearing::of(&["город спит"]), Hearing::Russian);
        assert_eq!(Hearing::of(&["місто і я"]), Hearing::General);
        assert_eq!(
            Hearing::of(&["oh my love", "stay here", "君の声"]),
            Hearing::General
        );
        let l = Listener::japanese(&["君の声", "I love you"]);
        assert_eq!(l.looks_for().collect::<Vec<_>>(), [true, false]);
    }

    /// Sounds `1.0 s` apart at 10 moments a second; `strays` leading ones are
    /// pushed two seconds ahead of the rest.
    #[test]
    fn a_stray_first_letter_does_not_set_the_time() {
        let mut l = Listener::russian(&["город"]);
        let moment = |l: &mut Listener, c: Option<char>, sure: f32| {
            let mut scores = vec![0.0; RUSSIAN_BLANK + 1];
            scores[c.and_then(russian_letter).unwrap_or(RUSSIAN_BLANK)] = sure;
            l.hear(&scores);
        };
        // A faint "г" long before the word, which is then sung without one.
        moment(&mut l, None, 12.0);
        moment(&mut l, Some('г'), 3.0);
        (0..20).for_each(|_| moment(&mut l, None, 12.0));
        "ород".chars().for_each(|c| moment(&mut l, Some(c), 12.0));
        moment(&mut l, None, 12.0);
        assert_eq!(l.line_starts(10.0).unwrap(), vec![Some(22)]);
    }

    #[test]
    fn likeness_counts_letters_in_order() {
        assert_eq!(alike(&[1, 2, 3], &[1, 2, 3]), 1.0);
        assert_eq!(alike(&[1, 2, 3], &[4, 5]), 0.0);
        assert_eq!(alike(&[1, 2, 3, 4], &[1, 2, 9, 4]), 0.75);
    }
}
