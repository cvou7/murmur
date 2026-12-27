//! Chinese in pinyin, one syllable per character. A character with several
//! readings gets its most common one.

use pinyin::ToPinyin;

pub fn pinyin(line: &str) -> String {
    super::by_runs(line, super::is_han, |run| {
        run.chars()
            .map(|c| match c.to_pinyin() {
                Some(p) => p.with_tone().to_string(),
                None => c.to_string(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    })
}
