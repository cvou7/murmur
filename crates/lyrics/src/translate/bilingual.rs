//! Lyrics that already carry their English: each line, then its translation
//! at the same time (how bilingual `.lrc` files are written).

/// Which lines translate which.
#[derive(Debug, Clone, PartialEq)]
pub struct Bilingual {
    /// One per line: the English of that line, or empty.
    pub lines: Vec<String>,
    /// The English lines themselves.
    pub hide: Vec<usize>,
}

/// Words English lines are full of and romaji (which bilingual files also
/// carry) isn't.
const ENGLISH: &[&str] = &[
    "the", "you", "and", "my", "is", "of", "your", "it", "that", "i'm", "don't", "we", "are",
    "was", "with", "for", "this", "can't", "have", "be",
];

fn foreign(line: &str) -> bool {
    crate::romanize::language(&[line]).is_some()
}

fn latin(line: &str) -> bool {
    !foreign(line) && line.chars().any(|c| c.is_ascii_alphabetic())
}

fn english_word(line: &str) -> bool {
    line.to_lowercase()
        .replace('’', "'")
        .split(|c: char| !c.is_alphabetic() && c != '\'')
        .any(|w| ENGLISH.contains(&w))
}

/// `None` unless most foreign lines are followed by a Latin line at the same
/// time, and enough of those read as English.
pub fn bilingual(lines: &[&str], times: &[f64]) -> Option<Bilingual> {
    let n = lines.len().min(times.len());
    let pairs: Vec<usize> = (1..n)
        .filter(|&i| {
            (times[i] - times[i - 1]).abs() < 0.01 && foreign(lines[i - 1]) && latin(lines[i])
        })
        .collect();
    let originals = lines.iter().filter(|l| foreign(l)).count();
    let english = pairs.iter().filter(|&&i| english_word(lines[i])).count();
    if pairs.len() < 2 || pairs.len() * 10 < originals * 6 || english * 10 < pairs.len() * 3 {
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
        let b = bilingual(&lines, &[1.0, 1.0, 5.0, 5.0, 9.0]).unwrap();
        assert_eq!(b.lines, ["I love you", "", "The night sky", "", ""]);
        assert_eq!(b.hide, [1, 3]);
    }

    #[test]
    fn romaji_or_separate_lines_are_not_a_translation() {
        let romaji = ["君が好き", "kimi ga suki", "夜の空", "yoru no sora"];
        assert_eq!(bilingual(&romaji, &[1.0, 1.0, 5.0, 5.0]), None);
        let verses = ["君が好き", "I love you", "夜の空", "The night sky"];
        assert_eq!(bilingual(&verses, &[1.0, 3.0, 5.0, 7.0]), None);
    }
}
