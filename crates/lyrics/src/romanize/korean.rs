//! Korean in Latin letters (Revised Romanization), with the sound changes
//! between syllables that matter most in lyrics: a final consonant carrying
//! over to a vowel, nasal and "l" assimilation, and ㅎ aspiration.

pub fn is_hangul(c: char) -> bool {
    matches!(c, '\u{AC00}'..='\u{D7A3}')
}

const INITIAL: [&str; 19] = [
    "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p",
    "h",
];
const VOWEL: [&str; 21] = [
    "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we",
    "wi", "yu", "eu", "ui", "i",
];

// Initial consonants, by index.
const G: usize = 0;
const N: usize = 2;
const D: usize = 3;
const R: usize = 5;
const M: usize = 6;
const B: usize = 7;
const S: usize = 9;
const NONE: usize = 11;
const J: usize = 12;
const CH: usize = 14;
const K: usize = 15;
const T: usize = 16;
const P: usize = 17;
const H: usize = 18;

/// A final consonant: how it sounds at the end, and, before a vowel, what
/// stays and what moves over (as an initial).
fn finals(t: usize) -> (&'static str, &'static str, Option<usize>) {
    match t {
        1 => ("k", "", Some(G)),
        2 => ("k", "", Some(1)),
        3 => ("k", "k", Some(S)),
        4 => ("n", "", Some(N)),
        5 => ("n", "n", Some(J)),
        6 => ("n", "", Some(N)),
        7 => ("t", "", Some(D)),
        8 => ("l", "", Some(R)),
        9 => ("k", "l", Some(G)),
        10 => ("m", "l", Some(M)),
        11 => ("l", "l", Some(B)),
        12 => ("l", "l", Some(S)),
        13 => ("l", "l", Some(T)),
        14 => ("p", "l", Some(P)),
        15 => ("l", "", Some(R)),
        16 => ("m", "", Some(M)),
        17 => ("p", "", Some(B)),
        18 => ("p", "p", Some(S)),
        19 => ("t", "", Some(S)),
        20 => ("t", "", Some(10)),
        21 => ("ng", "ng", None),
        22 => ("t", "", Some(J)),
        23 => ("t", "", Some(CH)),
        24 => ("k", "", Some(K)),
        25 => ("t", "", Some(T)),
        26 => ("p", "", Some(P)),
        27 => ("t", "", None),
        _ => ("", "", None),
    }
}

fn word(syllables: &str) -> String {
    let mut parts: Vec<(usize, usize, usize)> = syllables
        .chars()
        .map(|c| {
            let i = c as usize - 0xAC00;
            (i / 588, (i % 588) / 28, i % 28)
        })
        .collect();
    let mut out = String::new();
    let mut initial: Option<&str> = None;
    for i in 0..parts.len() {
        let (l, v, t) = parts[i];
        out.push_str(initial.take().unwrap_or(INITIAL[l]));
        out.push_str(VOWEL[v]);
        if t == 0 {
            continue;
        }
        let (end, stays, moves) = finals(t);
        let Some(next) = parts.get(i + 1).copied() else {
            out.push_str(end);
            continue;
        };
        let (mut coda, mut onset) = (end, None);
        if next.0 == NONE {
            // Carries over to the vowel; ㅎ just falls silent.
            coda = stays;
            onset = moves.map(|m| match (t, m, next.1) {
                // 같이 is "gachi", 굳이 "guji".
                (25, _, 20) => "ch",
                (7, _, 20) => "j",
                (_, R, _) => "r",
                _ => INITIAL[m],
            });
            onset = onset.or(Some(""));
        } else if next.0 == H && matches!(end, "k" | "t" | "p") {
            coda = "";
            onset = Some(match end {
                "k" => "k",
                "p" => "p",
                _ => "t",
            });
        } else if t == 27 && matches!(next.0, G | D | J) {
            coda = "";
            onset = Some(match next.0 {
                G => "k",
                D => "t",
                _ => "ch",
            });
        } else if matches!(next.0, N | M) {
            coda = match end {
                "k" => "ng",
                "t" => "n",
                "p" => "m",
                other => other,
            };
            if end == "l" && next.0 == N {
                onset = Some("l");
            }
        } else if next.0 == R {
            match end {
                "l" | "n" => {
                    coda = "l";
                    onset = Some("l");
                }
                "m" | "ng" => onset = Some("n"),
                _ => {}
            }
        }
        out.push_str(coda);
        initial = onset;
        parts[i].2 = 0;
    }
    out
}

pub fn romanize(line: &str) -> String {
    super::by_runs(line, is_hangul, word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn korean() {
        assert_eq!(romanize("사랑해"), "saranghae");
        assert_eq!(romanize("좋아 같이"), "joa gachi");
        assert_eq!(romanize("합니다, 신라"), "hamnida, silla");
        assert_eq!(romanize("먹어 love"), "meogeo love");
    }
}
