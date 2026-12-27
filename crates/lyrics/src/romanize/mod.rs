//! Lyrics in Latin letters: romaji for Japanese, transliteration for Russian
//! (and other Cyrillic), romanization for Korean and pinyin for Chinese.
//! Everything is worked out here, on this PC: no lyrics are sent anywhere.
//!
//! A new language is a new module here plus its case in [`Script`].

mod chinese;
mod cyrillic;
pub(crate) mod japanese;
mod korean;

use serde::Serialize;

use crate::translate::{Language, CHINESE, JAPANESE, KOREAN, RUSSIAN};

/// What a line is written in, as far as romanizing it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    Japanese,
    Korean,
    Chinese,
    Cyrillic,
}

/// A song's lyrics in Latin letters.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Romanized {
    /// What the UI calls it: `romaji`, `pinyin`, `korean` or `cyrillic`
    /// (the song's main one).
    pub kind: &'static str,
    /// One per lyrics line, empty where a line needs none. No lines at all
    /// when the user has romanizing off.
    pub lines: Vec<String>,
}

fn is_kana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{3096}' | '\u{30A1}'..='\u{30FA}' | '\u{FF66}'..='\u{FF9D}')
}

fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '々')
}

/// Kanji alone could be Japanese or Chinese: it's Japanese when the song has
/// kana anywhere.
fn script(line: &str, has_kana: bool) -> Option<Script> {
    // A translator's signature or a note beside an English line says nothing
    // about what's sung.
    if crate::lrc::is_credit(line) || mostly_latin(line) {
        None
    } else if line.chars().any(korean::is_hangul) {
        Some(Script::Korean)
    } else if line.chars().any(is_kana) || (has_kana && line.chars().any(is_han)) {
        Some(Script::Japanese)
    } else if line.chars().any(is_han) {
        Some(Script::Chinese)
    } else if line.chars().any(cyrillic::is_cyrillic) {
        Some(Script::Cyrillic)
    } else {
        None
    }
}

/// A line of Latin words with only a little of another writing beside them.
/// A kanji or kana counts as half a word at least; Cyrillic and Hangul count
/// by the word.
fn mostly_latin(line: &str) -> bool {
    let (mut latin, mut other) = (0, 0);
    for word in line.split(|c: char| !c.is_alphabetic() && c != '\'' && c != '’') {
        let ideographs = word.chars().filter(|c| is_kana(*c) || is_han(*c)).count();
        other += ideographs;
        if ideographs > 0 {
            continue;
        }
        if word.chars().any(|c| c.is_ascii_alphabetic()) {
            latin += 1;
        } else if word.chars().any(char::is_alphabetic) {
            other += 1;
        }
    }
    latin > 2 * other
}

/// A title without its own reading added after it ("大深海の宛名 -
/// daishinkainoatena"), so it matches the sites' plain title. Anything else
/// after a dash ("- Remix") stays.
pub fn without_reading(title: &str) -> &str {
    let Some((name, reading)) = title.split_once(" - ") else {
        return title;
    };
    let japanese = name.chars().any(is_kana) || name.chars().any(is_han);
    let letters = |s: &str| {
        s.chars()
            .filter(char::is_ascii_alphabetic)
            .collect::<String>()
            .to_lowercase()
    };
    if japanese
        && reading.is_ascii()
        && !letters(reading).is_empty()
        && letters(&japanese::romaji(name)) == letters(reading)
    {
        name.trim()
    } else {
        title
    }
}

/// The script most of the lines are in.
fn main_script(scripts: &[Option<Script>]) -> Option<Script> {
    let count = |s: Script| scripts.iter().filter(|x| **x == Some(s)).count();
    [
        Script::Japanese,
        Script::Korean,
        Script::Chinese,
        Script::Cyrillic,
    ]
    .into_iter()
    .filter(|s| count(*s) > 0)
    // The earlier one wins a tie.
    .rev()
    .max_by_key(|s| count(*s))
}

fn scripts(lines: &[&str]) -> Vec<Option<Script>> {
    let has_kana = lines.iter().any(|l| l.chars().any(is_kana));
    lines.iter().map(|l| script(l, has_kana)).collect()
}

fn language_of(script: Script) -> Language {
    match script {
        Script::Japanese => JAPANESE,
        Script::Korean => KOREAN,
        Script::Chinese => CHINESE,
        Script::Cyrillic => RUSSIAN,
    }
}

/// Letters Russian doesn't have: Ukrainian or Belarusian.
fn not_russian(lines: &[&str]) -> bool {
    lines
        .iter()
        .any(|l| l.to_lowercase().contains(['і', 'ї', 'є', 'ґ', 'ў']))
}

/// The language most of the song is in, of those there's a translation for.
pub fn language(lines: &[&str]) -> Option<Language> {
    let main = main_script(&scripts(lines))?;
    (main != Script::Cyrillic || !not_russian(lines)).then(|| language_of(main))
}

/// Which lines are in that language (the others need no translating).
pub fn lines_in(lines: &[&str], language: Language) -> Vec<bool> {
    scripts(lines)
        .into_iter()
        .map(|s| s.map(language_of) == Some(language))
        .collect()
}

/// The lines in Latin letters, or `None` when they're all in them already.
/// With `write` false only says which kind the song is, which is cheap: the
/// Japanese dictionary isn't touched.
pub fn romanize(lines: &[&str], write: bool) -> Option<Romanized> {
    let scripts = scripts(lines);
    let main = main_script(&scripts)?;
    let out = if write {
        lines
            .iter()
            .zip(&scripts)
            .map(|(line, s)| match s {
                Some(Script::Japanese) => capitalized(&japanese::romaji(line)),
                Some(Script::Korean) => capitalized(&korean::romanize(line)),
                Some(Script::Chinese) => capitalized(&chinese::pinyin(line)),
                // Keeps the line's own capitals.
                Some(Script::Cyrillic) => cyrillic::transliterate(line),
                None => String::new(),
            })
            .collect()
    } else {
        Vec::new()
    };
    Some(Romanized {
        kind: match main {
            Script::Japanese => "romaji",
            Script::Korean => "korean",
            Script::Chinese => "pinyin",
            Script::Cyrillic => "cyrillic",
        },
        lines: out,
    })
}

fn capitalized(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut done = false;
    for c in s.chars() {
        // A line starting with a number stays as it is.
        if !done && c.is_alphanumeric() {
            out.extend(c.to_uppercase());
            done = true;
        } else {
            out.push(c);
        }
    }
    out
}

/// Adds the ASCII form of East Asian punctuation and full-width characters.
fn narrow(c: char, out: &mut String) {
    let s = match c {
        '、' => ", ",
        '。' => ". ",
        '「' | '『' => " \"",
        '」' | '』' => "\" ",
        '　' | '・' => " ",
        '〜' => "~",
        '\u{FF01}'..='\u{FF5E}' => {
            return out.extend(char::from_u32(c as u32 - 0xFEE0));
        }
        other => return out.push(other),
    };
    out.push_str(s);
}

/// Puts romanized pieces and the text between them back together, with a
/// space where two words would otherwise run into each other.
fn join(out: &mut String, piece: &str) {
    let word = |c: char| c.is_alphanumeric();
    let ends = |c: char| word(c) || matches!(c, ',' | '.' | '!' | '?');
    if out.chars().last().is_some_and(ends) && piece.chars().next().is_some_and(word) {
        out.push(' ');
    }
    out.push_str(piece);
}

/// Splits a line into runs that are `ours` and runs that aren't, romanizing
/// ours and keeping the rest.
fn by_runs(line: &str, ours: impl Fn(char) -> bool, with: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut run = String::new();
    let mut other = String::new();
    for c in line.chars() {
        if ours(c) {
            if !other.is_empty() {
                join(&mut out, &std::mem::take(&mut other));
            }
            run.push(c);
        } else {
            if !run.is_empty() {
                join(&mut out, &with(&std::mem::take(&mut run)));
            }
            narrow(c, &mut other);
        }
    }
    if !run.is_empty() {
        join(&mut out, &with(&run));
    }
    join(&mut out, &other);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn credits_and_notes_do_not_make_english_foreign() {
        let english = [
            "i feel so much pain but i can never let it show",
            "gotta keep it on me when im steppin in that zone（指枪）",
            "翻译：LloydGarcester",
        ];
        assert_eq!(super::language(&english), None);
        assert!(super::romanize(&english, true).is_none());
        // Japanese with English in it is still Japanese.
        assert_eq!(
            super::lines_in(&["I love you 君が好き"], super::JAPANESE),
            [true]
        );
    }

    #[test]
    fn a_title_drops_only_its_own_reading() {
        use super::without_reading;
        assert_eq!(
            without_reading("大深海の宛名 - daishinkainoatena"),
            "大深海の宛名"
        );
        assert_eq!(
            without_reading("大深海の宛名 - Remix"),
            "大深海の宛名 - Remix"
        );
        assert_eq!(without_reading("Song - Live"), "Song - Live");
    }

    use super::*;

    fn of(lines: &[&str]) -> Romanized {
        romanize(lines, true).expect("needs romanizing")
    }

    #[test]
    fn latin_lyrics_need_nothing() {
        assert_eq!(romanize(&["hello there", "à la mode", ""], true), None);
    }

    #[test]
    fn kanji_follows_the_song() {
        let japanese = of(&["運命", "君の声"]);
        assert_eq!(japanese.kind, "romaji");
        assert_eq!(japanese.lines[0], "Unmei");
        let chinese = of(&["我爱你"]);
        assert_eq!(chinese.kind, "pinyin");
        assert_eq!(chinese.lines, vec!["Wǒ ài nǐ"]);
    }

    #[test]
    fn mixed_songs_go_line_by_line() {
        let r = of(&["Ты и я", "oh yeah", "Мы"]);
        assert_eq!(r.kind, "cyrillic");
        assert_eq!(r.lines, vec!["Ty i ya", "", "My"]);
    }

    #[test]
    fn only_the_kind_when_off() {
        let r = romanize(&["君の声"], false).unwrap();
        assert_eq!(r.kind, "romaji");
        assert!(r.lines.is_empty());
    }
}
