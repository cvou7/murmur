//! Lyrics that already carry their translation: each line, then its
//! translation at the same time (how bilingual `.lrc` files are written).

use super::{Language, ENGLISH};
use crate::language::all_in;

/// Which lines translate which.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bilingual {
    /// One per line: the translation of that line, or empty.
    pub lines: Vec<String>,
    /// The translations themselves.
    pub hide: Vec<usize>,
}

/// Words English lines are full of and romaji (which bilingual files also
/// carry) isn't.
const ENGLISH_WORDS: &[&str] = &[
    "the", "you", "and", "my", "is", "of", "your", "it", "that", "i'm", "don't", "we", "are",
    "was", "with", "for", "this", "can't", "have", "be",
];

/// In letters other than Latin.
fn foreign(line: &str) -> bool {
    line.chars()
        .any(|c| c.is_alphabetic() && !matches!(c, '\0'..='\u{02FF}' | '\u{1E00}'..='\u{1EFF}'))
}

fn latin(line: &str) -> bool {
    !foreign(line) && line.chars().any(char::is_alphabetic)
}

fn english_word(line: &str) -> bool {
    line.to_lowercase()
        .replace('’', "'")
        .split(|c: char| !c.is_alphabetic() && c != '\'')
        .any(|w| ENGLISH_WORDS.contains(&w))
}

/// `None` unless most of the song's own lines are followed by one at the same
/// time in the other kind of letters, and those read as `into`. Two languages
/// in the same letters aren't told apart here.
pub fn bilingual(lines: &[&str], times: &[f64], into: Language) -> Option<Bilingual> {
    let theirs = |l: &str| {
        if foreign(into.native) {
            foreign(l)
        } else {
            latin(l)
        }
    };
    let ours = |l: &str| {
        if foreign(into.native) {
            latin(l)
        } else {
            foreign(l)
        }
    };
    let n = lines.len().min(times.len());
    let pairs: Vec<usize> = (1..n)
        .filter(|&i| {
            (times[i] - times[i - 1]).abs() < 0.01 && ours(lines[i - 1]) && theirs(lines[i])
        })
        .collect();
    let originals = lines.iter().filter(|l| ours(l)).count();
    if pairs.len() < 2 || pairs.len() * 10 < originals * 6 {
        return None;
    }
    let reads = if into == ENGLISH {
        let english = pairs.iter().filter(|&&i| english_word(lines[i])).count();
        english * 10 >= pairs.len() * 3
    } else {
        all_in(&pairs.iter().map(|&i| lines[i]).collect::<Vec<_>>(), into)
    };
    if !reads {
        return None;
    }
    let mut out = vec![String::new(); lines.len()];
    for &i in &pairs {
        out[i - 1] = lines[i].to_string();
    }
    Some(Bilingual {
        lines: out,
        hide: pairs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_and_its_english() {
        let lines = ["君が好き", "I love you", "夜の空", "The night sky", "oh"];
        let b = bilingual(&lines, &[1.0, 1.0, 5.0, 5.0, 9.0], ENGLISH).unwrap();
        assert_eq!(b.lines, ["I love you", "", "The night sky", "", ""]);
        assert_eq!(b.hide, [1, 3]);
    }

    #[test]
    fn romaji_or_separate_lines_are_not_a_translation() {
        let romaji = ["君が好き", "kimi ga suki", "夜の空", "yoru no sora"];
        assert_eq!(bilingual(&romaji, &[1.0, 1.0, 5.0, 5.0], ENGLISH), None);
        let verses = ["君が好き", "I love you", "夜の空", "The night sky"];
        assert_eq!(bilingual(&verses, &[1.0, 3.0, 5.0, 7.0], ENGLISH), None);
    }

    #[test]
    fn a_line_and_its_russian() {
        let ru = crate::translate::language("ru").unwrap();
        let lines = ["I'm waiting", "Я жду", "My city", "Мой город"];
        let times = [1.0, 1.0, 5.0, 5.0];
        let b = bilingual(&lines, &times, ru).unwrap();
        assert_eq!(b.lines, ["Я жду", "", "Мой город", ""]);
        assert_eq!(bilingual(&lines, &times, ENGLISH), None);
        let uk = crate::translate::language("uk").unwrap();
        assert_eq!(bilingual(&lines, &times, uk), None);
    }
}
