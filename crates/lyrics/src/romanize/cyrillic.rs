//! Russian (and other Cyrillic) in Latin letters, the way it's usually typed
//! for listeners: a transliteration, not how each word sounds.

pub fn is_cyrillic(c: char) -> bool {
    matches!(c, '\u{0400}'..='\u{04FF}')
}

fn letter(c: char) -> Option<&'static str> {
    Some(match c {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => "g",
        'д' => "d",
        'е' => "e",
        'ё' => "yo",
        'ж' => "zh",
        'з' => "z",
        'и' => "i",
        'й' => "y",
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ф' => "f",
        'х' => "kh",
        'ц' => "ts",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "shch",
        'ъ' | 'ь' => "",
        'ы' => "y",
        'э' => "e",
        'ю' => "yu",
        'я' => "ya",
        // Ukrainian and Belarusian.
        'є' => "ye",
        'і' => "i",
        'ї' => "yi",
        'ґ' => "g",
        'ў' => "w",
        _ => return None,
    })
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

pub fn transliterate(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let low: Vec<char> = chars.iter().map(|c| lower(*c)).collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = low[i];
        let upper = chars[i].is_uppercase();
        let ends = |at: usize| low.get(at).is_none_or(|n| !n.is_alphabetic());
        // "-ый" reads as one "y" at the end of a word (красный, krasny).
        let (latin, took) = if c == 'ы' && low.get(i + 1) == Some(&'й') && ends(i + 2) {
            ("y", 2)
        } else if c == 'е' && starts_syllable(&low, i) {
            ("ye", 1)
        } else {
            match letter(c) {
                Some(l) => (l, 1),
                None => {
                    out.push(chars[i]);
                    i += 1;
                    continue;
                }
            }
        };
        if upper {
            // All-caps words stay all caps; otherwise only the first letter.
            let shouted = chars
                .get(i + 1)
                .or_else(|| i.checked_sub(1).and_then(|p| chars.get(p)))
                .is_some_and(|n| n.is_uppercase());
            if shouted {
                out.push_str(&latin.to_uppercase());
            } else {
                let mut l = latin.chars();
                if let Some(first) = l.next() {
                    out.extend(first.to_uppercase());
                    out.push_str(l.as_str());
                }
            }
        } else {
            out.push_str(latin);
        }
        i += took;
    }
    out
}

/// "е" sounds "ye" at the start of a word and after a vowel, ъ or ь.
fn starts_syllable(low: &[char], i: usize) -> bool {
    match i.checked_sub(1).map(|p| low[p]) {
        None => true,
        Some(p) => !p.is_alphabetic() || "аеёиоуыэюяъьіїє".contains(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian() {
        assert_eq!(
            transliterate("Я не могу забыть твои глаза"),
            "Ya ne mogu zabyt tvoi glaza"
        );
        assert_eq!(transliterate("Ещё, если"), "Yeshchyo, yesli");
        assert_eq!(transliterate("красный день"), "krasny den");
        assert_eq!(transliterate("Щука и ЖАРА"), "Shchuka i ZHARA");
        assert_eq!(transliterate("Мой hood"), "Moy hood");
    }
}
