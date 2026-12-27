//! Japanese in romaji. Kanji are read with the NAIST-jdic dictionary (built
//! into the app, BSD-3-Clause), words are spaced the way romaji lyrics
//! usually are ("aishite ita no ni"), and long vowels are spelled as kana
//! spells them ("toukyou").
//!
//! A dictionary gives a word's usual reading. Songs sometimes sing a kanji
//! another way (運命 as "sadame"), which no dictionary can know.

use std::sync::OnceLock;

use jpreprocess::kind::JPreprocessDictionaryKind;
use jpreprocess::{DefaultTokenizer, JPreprocess, SystemDictionaryConfig};
use jpreprocess_core::pos::{Doushi, Joshi, Keiyoushi, Meishi, POS};

fn dictionary() -> Option<&'static JPreprocess<DefaultTokenizer>> {
    static DICTIONARY: OnceLock<Option<JPreprocess<DefaultTokenizer>>> = OnceLock::new();
    DICTIONARY
        .get_or_init(|| {
            SystemDictionaryConfig::Bundled(JPreprocessDictionaryKind::NaistJdic)
                .load()
                .map(|d| JPreprocess::with_dictionaries(d, None))
                .map_err(|e| tracing::warn!(error = %e, "no Japanese dictionary"))
                .ok()
        })
        .as_ref()
}

pub(crate) fn is_japanese(c: char) -> bool {
    super::is_kana(c) || super::is_han(c) || matches!(c, 'ー' | '〆' | 'ヶ')
}

pub fn romaji(line: &str) -> String {
    // Written with a digit, they're still "hitori" and "futari".
    let line = ["1人", "１人"]
        .iter()
        .fold(line.to_string(), |l, n| l.replace(n, "一人"));
    let line = ["2人", "２人"]
        .iter()
        .fold(line, |l, n| l.replace(n, "二人"));
    super::by_runs(&line, is_japanese, run)
}

/// The sounds a line is sung with, in Open JTalk's names ("k", "a", "ky",
/// "cl" for a small tsu), pauses left out. Devoiced vowels are plain ones:
/// sung, they're voiced.
pub fn phonemes(line: &str) -> Vec<String> {
    let Some(labels) = dictionary().and_then(|d| d.extract_fullcontext(line).ok()) else {
        return Vec::new();
    };
    labels
        .iter()
        .filter_map(|l| {
            // A label reads "xx^xx-<phoneme>+a=…".
            let l = l.to_string();
            let p = l.split_once('-')?.1.split_once('+')?.0;
            (!matches!(p, "sil" | "pau")).then(|| match p {
                "I" => "i".into(),
                "U" => "u".into(),
                p => p.to_string(),
            })
        })
        .collect()
}

/// One word of the dictionary's reading of a run.
struct Token {
    surface: String,
    /// In katakana; `None` for a word the dictionary can't read.
    kana: Option<String>,
    pos: POS,
}

fn katakana(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ぁ'..='ゖ' => char::from_u32(c as u32 + 0x60).unwrap_or(c),
            c => c,
        })
        .collect()
}

fn is_katakana(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| matches!(c, 'ァ'..='ヶ' | 'ー'))
}

fn tokens(text: &str) -> Option<Vec<Token>> {
    let njd = dictionary()?
        .text_to_njd(text)
        .map_err(|e| tracing::debug!(error = %e, "couldn't read a Japanese line"))
        .ok()?;
    Some(
        njd.nodes
            .iter()
            .map(|n| {
                let surface = n.get_string().to_string();
                // Kana reads itself when the dictionary doesn't know the word.
                let kana = n
                    .get_read()
                    .map(str::to_string)
                    .filter(|r| is_katakana(r))
                    .or_else(|| Some(katakana(&surface)).filter(|k| is_katakana(k)));
                let pos = *n.get_pos();
                let mut t = Token { surface, kana, pos };
                said(&mut t, &n.get_pron().to_string());
                t
            })
            .collect(),
    )
}

/// Where a kana isn't said as written: the particles は, へ and を, and the
/// は that ends words like こんにちは.
fn said(t: &mut Token, pron: &str) {
    let Some(kana) = t.kana.as_mut() else {
        return;
    };
    let pron = pron.trim_end_matches('’');
    let swapped = if t.surface.ends_with('は') && pron.ends_with('ワ') {
        Some(('ハ', 'ワ'))
    } else if matches!(t.pos, POS::Joshi(_)) && t.surface == "へ" {
        Some(('ヘ', 'エ'))
    } else if t.surface == "を" {
        Some(('ヲ', 'オ'))
    } else {
        None
    };
    if let Some((from, to)) = swapped {
        if kana.ends_with(from) {
            kana.pop();
            kana.push(to);
        }
    }
}

/// Whether a token belongs to the word before it.
fn joins(before: &Token, t: &Token) -> bool {
    let s = t.surface.as_str();
    // A doubled consonant can't end a word (言っ + て).
    if before.kana.as_ref().is_some_and(|k| k.ends_with('ッ')) || s.starts_with('っ') {
        return true;
    }
    let inflects = matches!(
        before.pos,
        POS::Doushi(_) | POS::Keiyoushi(_) | POS::Jodoushi
    );
    match t.pos {
        POS::Jodoushi => {
            let apart = ["です", "でし", "だろ", "らし", "みたい", "よう"]
                .iter()
                .any(|a| s.starts_with(a));
            inflects && !apart
        }
        POS::Joshi(Joshi::SetsuzokuJoshi) => {
            matches!(s, "て" | "で" | "ば" | "ちゃ" | "じゃ" | "たら" | "だら")
        }
        // Spoken short forms: してる, しちゃう, しとく.
        POS::Doushi(Doushi::Hijiritsu) => {
            ["て", "で", "ちゃ", "じゃ", "と", "ど"]
                .iter()
                .any(|a| s.starts_with(a))
                && inflects
        }
        POS::Doushi(Doushi::Setsubi)
        | POS::Keiyoushi(Keiyoushi::Setsubi)
        | POS::Meishi(Meishi::Setsubi(_)) => true,
        POS::Meishi(Meishi::Hijiritsu(_)) => s == "ん",
        _ => false,
    }
}

fn run(text: &str) -> String {
    let Some(mut tokens) = tokens(text) else {
        return text.to_string();
    };
    people(&mut tokens);
    // Each word: its kana, joined before it's spelled so っ and ー see across.
    let mut words: Vec<(String, bool)> = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        let (piece, kana) = match &t.kana {
            Some(k) => (k.as_str(), true),
            None => (t.surface.as_str(), false),
        };
        match words.last_mut() {
            Some((word, true)) if kana && i > 0 && joins(&tokens[i - 1], t) => word.push_str(piece),
            _ => words.push((piece.to_string(), kana)),
        }
    }
    words
        .into_iter()
        .map(|(w, kana)| if kana { spell(&w) } else { w })
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// 一人 and 二人 are "hitori" and "futari"; the dictionary reads each half.
fn people(tokens: &mut Vec<Token>) {
    let mut i = 0;
    while i + 1 < tokens.len() {
        let reading = match tokens[i].surface.as_str() {
            "一" => Some("ヒトリ"),
            "二" => Some("フタリ"),
            _ => None,
        };
        if let Some(r) = reading.filter(|_| tokens[i + 1].surface == "人") {
            let next = tokens.remove(i + 1);
            tokens[i].surface.push_str(&next.surface);
            tokens[i].kana = Some(r.to_string());
            tokens[i].pos = POS::Unknown;
        }
        i += 1;
    }
}

fn syllable(kana: char) -> Option<&'static str> {
    Some(match kana {
        'ア' | 'ァ' => "a",
        'イ' | 'ィ' | 'ヰ' => "i",
        'ウ' | 'ゥ' => "u",
        'エ' | 'ェ' | 'ヱ' => "e",
        'オ' | 'ォ' => "o",
        'カ' | 'ヵ' => "ka",
        'キ' => "ki",
        'ク' => "ku",
        'ケ' | 'ヶ' => "ke",
        'コ' => "ko",
        'ガ' => "ga",
        'ギ' => "gi",
        'グ' => "gu",
        'ゲ' => "ge",
        'ゴ' => "go",
        'サ' => "sa",
        'シ' => "shi",
        'ス' => "su",
        'セ' => "se",
        'ソ' => "so",
        'ザ' => "za",
        'ジ' | 'ヂ' => "ji",
        'ズ' | 'ヅ' => "zu",
        'ゼ' => "ze",
        'ゾ' => "zo",
        'タ' => "ta",
        'チ' => "chi",
        'ツ' => "tsu",
        'テ' => "te",
        'ト' => "to",
        'ダ' => "da",
        'デ' => "de",
        'ド' => "do",
        'ナ' => "na",
        'ニ' => "ni",
        'ヌ' => "nu",
        'ネ' => "ne",
        'ノ' => "no",
        'ハ' => "ha",
        'ヒ' => "hi",
        'フ' => "fu",
        'ヘ' => "he",
        'ホ' => "ho",
        'バ' => "ba",
        'ビ' => "bi",
        'ブ' => "bu",
        'ベ' => "be",
        'ボ' => "bo",
        'パ' => "pa",
        'ピ' => "pi",
        'プ' => "pu",
        'ペ' => "pe",
        'ポ' => "po",
        'マ' => "ma",
        'ミ' => "mi",
        'ム' => "mu",
        'メ' => "me",
        'モ' => "mo",
        'ヤ' | 'ャ' => "ya",
        'ユ' | 'ュ' => "yu",
        'ヨ' | 'ョ' => "yo",
        'ラ' => "ra",
        'リ' => "ri",
        'ル' => "ru",
        'レ' => "re",
        'ロ' => "ro",
        'ワ' | 'ヮ' => "wa",
        'ヲ' => "o",
        'ヴ' => "vu",
        _ => return None,
    })
}

/// Two kana said as one (キャ, ファ, ティ).
fn pair(first: char, small: char) -> Option<String> {
    let base = syllable(first)?;
    let vowel = syllable(small)?;
    match small {
        'ャ' | 'ュ' | 'ョ' if base.ends_with('i') && base.len() > 1 => {
            let stem = &base[..base.len() - 1];
            // sha, cha, ja; but kya, rya.
            Some(if matches!(stem, "sh" | "ch" | "j") {
                format!("{stem}{}", &vowel[1..])
            } else {
                format!("{stem}{vowel}")
            })
        }
        // ねぇ, なぁ: the small vowel draws the sound out.
        'ァ' | 'ィ' | 'ゥ' | 'ェ' | 'ォ'
            if base.ends_with(vowel) && !matches!(first, 'ウ' | 'イ') =>
        {
            Some(format!("{base}{vowel}"))
        }
        'ュ' if matches!(first, 'テ' | 'デ') => Some(format!("{}yu", &base[..1])),
        'ァ' | 'ィ' | 'ゥ' | 'ェ' | 'ォ' => Some(match first {
            'ウ' => format!("w{vowel}"),
            'イ' => format!("y{vowel}"),
            'ヴ' => format!("v{vowel}"),
            _ if base.len() > 1 => format!("{}{vowel}", &base[..base.len() - 1]),
            _ => return None,
        }),
        _ => None,
    }
}

/// Katakana in Hepburn romaji.
fn spell(kana: &str) -> String {
    let kana: Vec<char> = kana.chars().collect();
    let mut out = String::new();
    let mut double = false;
    let mut n = false;
    let mut i = 0;
    while i < kana.len() {
        let c = kana[i];
        match c {
            'ッ' => double = true,
            'ー' => {
                if let Some(v) = out.chars().last().filter(|v| "aiueo".contains(*v)) {
                    out.push(v);
                }
            }
            'ン' => {
                out.push('n');
                n = true;
            }
            _ => {
                let both = kana.get(i + 1).and_then(|s| pair(c, *s));
                let s = match both {
                    Some(s) => {
                        i += 1;
                        s
                    }
                    None => syllable(c).map_or_else(|| c.to_string(), str::to_string),
                };
                // こんや is "kon'ya", not "konya" (こにゃ).
                if n && s.starts_with(['a', 'i', 'u', 'e', 'o', 'y']) {
                    out.push('\'');
                }
                if double {
                    match s.chars().next() {
                        Some('c') => out.push('t'),
                        Some(f) if !"aiueon".contains(f) => out.push(f),
                        _ => {}
                    }
                    double = false;
                }
                out.push_str(&s);
                n = false;
            }
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spelling() {
        assert_eq!(spell("キョウ"), "kyou");
        assert_eq!(spell("シャッター"), "shattaa");
        assert_eq!(spell("マッチャ"), "matcha");
        assert_eq!(spell("コンヤ"), "kon'ya");
        assert_eq!(spell("ファンタジー"), "fantajii");
        assert_eq!(spell("ティッシュ"), "tisshu");
        assert_eq!(spell("ネェ"), "nee");
    }

    #[test]
    fn lines_read_like_romaji_lyrics() {
        for (japanese, latin) in [
            ("君のことが好きだったんだ", "kimi no koto ga suki dattan da"),
            ("私は東京へ行きたい", "watashi wa toukyou e ikitai"),
            ("一人で泣いてる", "hitori de naiteru"),
            ("運命の糸を辿って", "unmei no ito o tadotte"),
            (
                "ずっと忘れないよ、この想いを",
                "zutto wasurenai yo, kono omoi o",
            ),
            (
                "言ってしまえば愛していました",
                "itte shimaeba aishite imashita",
            ),
            ("キミのloveが欲しい", "kimi no love ga hoshii"),
            ("「好き」って、言った", "\"suki\" tte, itta"),
            ("2人の夜", "futari no yoru"),
        ] {
            assert_eq!(romaji(japanese), latin, "{japanese}");
        }
    }
}
