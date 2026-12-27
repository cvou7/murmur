//! English under lyrics in another language. A translation the
//! lyrics already carry (the file's or the user's, a line and its English at
//! the same time) comes first. Otherwise it's machine-translated on this PC
//! with Mozilla's Firefox Translations models, downloaded per language when
//! the user asks. No lyrics are sent anywhere.

mod bilingual;
mod models;

pub use bilingual::{bilingual, Bilingual};
pub use models::{model, Model, ModelInfo, Models, CATALOG, DEFAULT_BASE};

use serde::Serialize;

/// A language there is a model for. Adding one is a row here and in
/// [`models::CATALOG`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Language {
    pub code: &'static str,
    pub name: &'static str,
}

pub const JAPANESE: Language = Language {
    code: "ja",
    name: "Japanese",
};
pub const RUSSIAN: Language = Language {
    code: "ru",
    name: "Russian",
};
pub const KOREAN: Language = Language {
    code: "ko",
    name: "Korean",
};
pub const CHINESE: Language = Language {
    code: "zh",
    name: "Chinese",
};

/// What the UI can show in English for a song's lyrics.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Offer {
    pub language: Language,
    /// `lyrics` (the file or the user's lyrics hold it) or `machine`.
    pub source: &'static str,
    /// The setting.
    pub on: bool,
    /// For `lyrics`, while on: one per line, empty where there's none. A
    /// machine translation is asked for on its own, as it takes a moment.
    pub lines: Vec<String>,
    /// For `lyrics`, while on: the lines that are the English ones, not to be
    /// shown as lines of their own.
    pub hide: Vec<usize>,
}

/// What to offer for these lines (their times, when synced): `None` when
/// they're in no language we know, or already all English.
pub fn offer(lines: &[&str], times: Option<&[f64]>, on: bool) -> Option<Offer> {
    let language = crate::romanize::language(lines)?;
    let found = times.and_then(|t| bilingual(lines, t));
    Some(match found {
        Some(b) => Offer {
            language,
            source: "lyrics",
            on,
            lines: if on { b.lines } else { Vec::new() },
            hide: if on { b.hide } else { Vec::new() },
        },
        None => Offer {
            language,
            source: "machine",
            on,
            lines: Vec::new(),
            hide: Vec::new(),
        },
    })
}

/// A model's English, tidied to read like a lyric line.
pub fn tidy(original: &str, english: &str) -> String {
    let mut out = english.trim().to_string();
    // The models end lines with a full stop the lyric doesn't have.
    if out.ends_with('.')
        && !out.ends_with("..")
        && !original.trim_end().ends_with(['.', '。', '…'])
    {
        out.pop();
    }
    let mut chars = out.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_lines_read_like_lyrics() {
        assert_eq!(tidy("君が好き", "i love you."), "I love you");
        assert_eq!(tidy("好きだ。", "I love you."), "I love you.");
        assert_eq!(tidy("ねえ…", "Hey..."), "Hey...");
    }

    #[test]
    fn offers_a_machine_translation_only_for_known_languages() {
        let o = offer(&["Город засыпает"], None, false).unwrap();
        assert_eq!((o.language.code, o.source), ("ru", "machine"));
        assert!(offer(&["hello"], None, true).is_none());
        // Ukrainian has no model here, and Russian's would garble it.
        assert!(offer(&["Місто засинає, і я"], None, true).is_none());
    }
}
