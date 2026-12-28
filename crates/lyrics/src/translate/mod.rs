//! The user's language under lyrics in another one :
//! English unless they pick another. A translation the lyrics already carry
//! (the file's or the user's, a line and its translation at the same time)
//! comes first. Otherwise it's machine-translated on this PC with Mozilla's
//! Firefox Translations models, downloaded per language when the user asks.
//! The models go to or from English, so anything else takes two steps. No
//! lyrics are sent anywhere.

mod bilingual;
mod job;
mod models;

pub use bilingual::{bilingual, Bilingual};
pub use job::{Item, Jobs, Progress};
pub use models::{catalog, model, route, Model, ModelInfo, Models, DEFAULT_BASE};

use serde::Serialize;

/// A language lyrics can be translated from and into. Adding one is a row
/// here, its two models in `models.json` (`scripts/translation-models.mjs`
/// writes it) and a way to recognize it in [`crate::language`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Language {
    pub code: &'static str,
    pub name: &'static str,
    /// What its speakers call it.
    pub native: &'static str,
}

const fn lang(code: &'static str, name: &'static str, native: &'static str) -> Language {
    Language { code, name, native }
}

pub const ENGLISH: Language = lang("en", "English", "English");

/// English first, then by name, as the picker lists them.
pub const LANGUAGES: &[Language] = &[
    ENGLISH,
    lang("ar", "Arabic", "العربية"),
    lang("zh", "Chinese", "中文"),
    lang("cs", "Czech", "Čeština"),
    lang("da", "Danish", "Dansk"),
    lang("nl", "Dutch", "Nederlands"),
    lang("fi", "Finnish", "Suomi"),
    lang("fr", "French", "Français"),
    lang("de", "German", "Deutsch"),
    lang("el", "Greek", "Ελληνικά"),
    lang("he", "Hebrew", "עברית"),
    lang("hi", "Hindi", "हिन्दी"),
    lang("hu", "Hungarian", "Magyar"),
    lang("id", "Indonesian", "Bahasa Indonesia"),
    lang("it", "Italian", "Italiano"),
    lang("ja", "Japanese", "日本語"),
    lang("ko", "Korean", "한국어"),
    lang("nb", "Norwegian", "Norsk"),
    lang("pl", "Polish", "Polski"),
    lang("pt", "Portuguese", "Português"),
    lang("ro", "Romanian", "Română"),
    lang("ru", "Russian", "Русский"),
    lang("es", "Spanish", "Español"),
    lang("sv", "Swedish", "Svenska"),
    lang("th", "Thai", "ไทย"),
    lang("tr", "Turkish", "Türkçe"),
    lang("uk", "Ukrainian", "Українська"),
    lang("vi", "Vietnamese", "Tiếng Việt"),
];

pub fn language(code: &str) -> Option<Language> {
    LANGUAGES.iter().find(|l| l.code == code).copied()
}

/// What the UI can show in the user's language for a song's lyrics.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Offer {
    /// The language it's in.
    pub into: Language,
    /// `lyrics` (the file or the user's lyrics hold it) or `machine`.
    pub source: &'static str,
    /// The setting.
    pub on: bool,
    /// For `lyrics`, while on: one per line, empty where there's none. A
    /// machine translation is asked for on its own, as it takes a moment.
    pub lines: Vec<String>,
    /// For `lyrics`, while on: the lines that are the translations, not to be
    /// shown as lines of their own.
    pub hide: Vec<usize>,
}

/// What to offer for these lines (their times, when synced): `None` when
/// they're in that language already, or in one that isn't known for sure.
pub fn offer(lines: &[&str], times: Option<&[f64]>, into: Language, on: bool) -> Option<Offer> {
    let found = times.and_then(|t| bilingual(lines, t, into));
    if found.is_none() {
        source(lines, times, into)?;
    }
    let (source, b) = match found {
        Some(b) => ("lyrics", b),
        None => ("machine", Bilingual::default()),
    };
    Some(Offer {
        into,
        source,
        on,
        lines: if on { b.lines } else { Vec::new() },
        hide: if on { b.hide } else { Vec::new() },
    })
}

/// What a machine translation goes from. Where the lyrics carry an English
/// translation, those lines aren't the song's own: they stay as they are.
pub fn source(
    lines: &[&str],
    times: Option<&[f64]>,
    into: Language,
) -> Option<crate::language::Source> {
    let mut own = lines.to_vec();
    if let Some(b) = times.and_then(|t| bilingual(lines, t, ENGLISH)) {
        b.hide.iter().for_each(|&i| own[i] = "");
    }
    crate::language::source(&own, into)
}

/// A lyric line as the models like it: closed with a full stop. Without one
/// they take it for a heading or a scrap, and drop words or leave some in
/// English. [`tidy`] takes the stop off again.
pub fn closed(line: &str) -> String {
    let line = line.trim();
    let asian = |c: char| matches!(c, '\u{3041}'..='\u{30FF}' | '\u{4E00}'..='\u{9FFF}');
    match line.chars().last() {
        Some(c) if asian(c) => format!("{line}。"),
        Some(c) if c.is_alphanumeric() => format!("{line}."),
        _ => line.to_string(),
    }
}

/// A model's translation, tidied to read like a lyric line.
pub fn tidy(original: &str, translated: &str, into: Language) -> String {
    let stop = |c: char| matches!(c, '.' | '。' | '।');
    let mut out = translated.trim().to_string();
    // The models end lines with a full stop the lyric doesn't have.
    if out.ends_with(stop)
        && !out.ends_with("..")
        && !original.trim_end().ends_with(|c: char| stop(c) || c == '…')
    {
        out.pop();
    }
    let mut chars = out.chars();
    match chars.next() {
        // Turkish has a dotted capital.
        Some('i') if into.code == "tr" => format!("İ{}", chars.as_str()),
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => out,
    }
}

/// Whether a line came out as it went in ("La la la"): not worth showing twice.
pub fn same(a: &str, b: &str) -> bool {
    let letters = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    letters(a) == letters(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_lines_read_like_lyrics() {
        assert_eq!(tidy("君が好き", "i love you.", ENGLISH), "I love you");
        assert_eq!(tidy("好きだ。", "I love you.", ENGLISH), "I love you.");
        assert_eq!(tidy("ねえ…", "Hey...", ENGLISH), "Hey...");
        let (ja, tr) = (language("ja").unwrap(), language("tr").unwrap());
        assert_eq!(tidy("I love you", "愛しています。", ja), "愛しています");
        assert_eq!(tidy("two people", "iki kişi.", tr), "İki kişi");
        assert_eq!(closed("君が好き "), "君が好き。");
        assert_eq!(closed("I love you"), "I love you.");
        assert_eq!(closed("Do you?"), "Do you?");
        assert!(same("La la la!", "la, la, la"));
    }

    #[test]
    fn offers_a_machine_translation_only_for_known_languages() {
        let ru = language("ru").unwrap();
        let o = offer(&["Город засыпает"], None, ENGLISH, false).unwrap();
        assert_eq!((o.into, o.source), (ENGLISH, "machine"));
        assert!(offer(&["Город засыпает"], None, ru, true).is_none());
        assert!(offer(&["hello"], None, ENGLISH, true).is_none());
    }

    #[test]
    fn every_language_has_both_its_models() {
        for l in LANGUAGES.iter().filter(|l| **l != ENGLISH) {
            assert_eq!(route(*l, ENGLISH).unwrap().len(), 1, "{}", l.name);
            assert_eq!(route(ENGLISH, *l).unwrap().len(), 1, "{}", l.name);
        }
        assert_eq!(catalog().len(), (LANGUAGES.len() - 1) * 2);
    }
}
