//! Which language a song's lyrics are in, and which of its lines. A wrong
//! guess is worse than none (its translation would be nonsense), so everything
//! here says nothing unless it's sure.
//!
//! The script settles most languages not in Latin letters. For the rest, two
//! independent looks have to agree: letter patterns (`whatlang`) and the small
//! words every sentence is made of ([`LATIN`]), which have to make up a normal
//! share of the text and turn up in most lines. Romanized lyrics (romaji, or
//! Hindi in Latin letters) fail the second, as they should.
//!
//! `tests/language_measure.rs` measures it on a file of labelled lyrics.

use std::collections::HashSet;

use whatlang::Lang;

use crate::translate::{language, Language, ENGLISH};

struct Latin {
    code: &'static str,
    lang: Lang,
    /// The least of the text its small words have to be. Languages that put
    /// endings on words (Finnish, Turkish) use fewer small ones.
    share: f64,
    /// The least of the lines that have to hold one.
    lines: f64,
    /// Small words that make up much of any text. Ones a close neighbour has
    /// too are fine: they're in its list as well, and the rest decide.
    words: &'static str,
}

/// The floors are where about 97% of real lyrics in that language are above.
const LATIN: &[Latin] = &[
    Latin {
        code: "en",
        lang: Lang::Eng,
        share: 0.26,
        lines: 0.75,
        words: "the you and to a i it my in me that of on we your is be for this all no but so \
         with don't it's i'm just like what know when can up get was she he they are \
         have if do at out got from not one now her his how there go oh see never as \
         been will would could gonna wanna ain't you're i'll i've can't that's let's",
    },
    Latin {
        code: "es",
        lang: Lang::Spa,
        share: 0.26,
        lines: 0.72,
        words: "que de no la y el en me te un es mi lo se una por con para tu yo si los como a \
         las pero ya más del al quiero cuando todo está estoy porque sin eres solo sé \
         nada soy muy hay ti qué le nos vida mí tú él esta este va voy tengo tiene su \
         mis tus",
    },
    Latin {
        code: "fr",
        lang: Lang::Fra,
        share: 0.26,
        lines: 0.72,
        words: "je de la que le et les pas tu dans des un on en est moi à pour mon ma une qui \
         j'ai ne me c'est du sur se plus comme mes si nous toi te il mais tout d'la \
         avec au ça elle suis t'es y'a quand j'suis sans fait vie sont l'on ses ce ils \
         faire ou vous où ton ta été leur",
    },
    Latin {
        code: "de",
        lang: Lang::Deu,
        share: 0.24,
        lines: 0.70,
        words: "ich und die der du nicht in das ist mir es ein so mich wir auf den was mit wie \
         zu dich dir ja war bin hab von im doch nur noch für wenn sie eine kein an aber \
         bist er dass auch mehr alles nie dein mein meine sind hat aus denn immer uns \
         weiß wird vom zum hast habe keine einen einem als da nichts",
    },
    Latin {
        code: "it",
        lang: Lang::Ita,
        share: 0.24,
        lines: 0.72,
        words: "e non che di la il un mi in è a per una sono ti io come se con ho le ma tu più \
         i si del cosa quando perché nel sei mia lo da al mio della hai poi c'è fa \
         questa anche tutto quello solo noi gli senza me te ci sai chi ora vita dove \
         ogni fare qui",
    },
    Latin {
        code: "pt",
        lang: Lang::Por,
        share: 0.25,
        lines: 0.72,
        words: "que não eu de e o a você do é no me da um se pra meu tá com em na mais minha \
         só uma tudo por te quem os vou ela tô mas quando meus sem ser seu tem as como \
         já foi aqui ele vai isso nós são ao dos tua sou está nunca nem até muito mim \
         também estou",
    },
    Latin {
        code: "nl",
        lang: Lang::Nld,
        share: 0.24,
        lines: 0.72,
        words: "ik de je het een en van dat is niet in me ben met op die we te maar zijn voor \
         jij mijn ze wat naar als er heb kan nog wil was bij zo hij weet geen ook aan \
         jou daar nu dan moet want hoe heeft uit om gaan mij kom haar altijd alles \
         nooit jouw wij doen",
    },
    Latin {
        code: "sv",
        lang: Lang::Swe,
        share: 0.24,
        lines: 0.70,
        words: "jag och att det är du i en som på för inte med mig har dig vi den av så min om \
         man ett kan när till vill mitt de ser alla var allt vad mina bara ska här ut \
         från nu hon han din aldrig där över ingen vara sen hur eller mot upp blir få \
         också varje",
    },
    Latin {
        code: "da",
        lang: Lang::Dan,
        share: 0.26,
        lines: 0.70,
        words: "jeg er det og i at du en på med mig ikke for den vi har dig til af så der min \
         som de når om ka kan det' jer' vil et mit hvad bare mine man op fra ud ham \
         skal hun alt være nu hvor aldrig kun os sig blev hvis selv din noget",
    },
    Latin {
        code: "nb",
        lang: Lang::Nob,
        share: 0.22,
        lines: 0.70,
        words: "jeg er det og i at du en på med meg ikke for den vi har deg til av så som min \
         de når om kan vil et mitt hva bare mine man opp fra ut han skal hun alt være \
         nå hvor aldri oss seg ble hvis din noe da ingen bli denne mot dere også etter \
         hver",
    },
    Latin {
        code: "fi",
        lang: Lang::Fin,
        share: 0.09,
        lines: 0.38,
        words: "on ja mä ei se en oon sä niin mun kun sun mut mitä jos vaan nyt oo että mua \
         sut ne joka kuin sen minä olen sinä minun sinun mutta kaikki me tää siis enää \
         vielä ku tän tuu sua vain mulla sulla ole sitä missä koko pois tämä saa ovat \
         eikä olet niinku aina yö miten",
    },
    Latin {
        code: "pl",
        lang: Lang::Pol,
        share: 0.19,
        lines: 0.65,
        words: "nie w to się i na że z jak co mi jest do ja za tak mnie tym mam a jestem o ale \
         po by ty tylko gdy dla ich już ze czy od być bo te są jej ten kiedy wszystko \
         go nas chcę wiem tu cię bez tego mój moje moja ciebie nic może żeby przez",
    },
    Latin {
        code: "cs",
        lang: Lang::Ces,
        share: 0.19,
        lines: 0.62,
        words: "já se to a je na v že si ty jsem jsi co jak mi tak s mě do ale když ne jen za \
         už z tě pro bych nás po kde by ten jsou ve mám být není nikdy všechno všichni \
         jako co tvý můj svět dál mně tebe tobě být ještě protože než pak bez od jenom",
    },
    Latin {
        code: "ro",
        lang: Lang::Ron,
        share: 0.22,
        lines: 0.68,
        words: "să nu și de că în e mă te cu ce pe la sunt o a mi am eu din dar ca tu pentru \
         când al le mai îmi doar cum ai fi un se fără asta vreau dacă tot sa si ma ca \
         toate viața eşti ești mea meu tine mine noi ei unde fost are bine asa",
    },
    Latin {
        code: "hu",
        lang: Lang::Hun,
        share: 0.18,
        lines: 0.65,
        words: "a az nem és hogy egy de ez van csak én meg ha már mert is mint minden te ami \
         vagy el most kell mi volt még nincs vagyok ne ki s ahogy úgy lesz engem rám \
         nekem soha itt sem ott azt ezt mindig akkor téged nélkül amikor tudom mikor \
         aki neked fel",
    },
    Latin {
        code: "tr",
        lang: Lang::Tur,
        share: 0.07,
        lines: 0.32,
        words: "bir bu ben ne sen ve da de gibi için yok var beni seni o her bana ki sana daha \
         değil kadar ama çok hiç ya olsun benim mi senin gel benden senden artık diye \
         nasıl gün şimdi hep biz zaman kendi mı sonra bile neden beri aşk ile yine onu",
    },
    Latin {
        code: "id",
        lang: Lang::Ind,
        share: 0.13,
        lines: 0.45,
        words: "yang aku kau ku dan di tak ini kita untuk itu dengan ada akan dalam kamu bila \
         dari hati cinta ke tapi mu jangan hanya lagi semua saat sudah karena tidak \
         bisa telah saja oh pernah jadi mereka bukan selalu engkau hidup pergi seperti \
         biar dia sampai apa takkan",
    },
    Latin {
        code: "vi",
        lang: Lang::Vie,
        share: 0.16,
        lines: 0.62,
        words: "em anh không là và một có những người yêu cho đi đã trong đời khi ta ai như \
         còn tình nhau mình với để cũng nào thì lại về đến của lòng này nếu tôi mà vẫn \
         sẽ sao đâu từ con ngày nhớ rồi hết được biết mãi thôi bao",
    },
];

/// Fewest different words to go by, for a language in Latin letters.
const MIN_WORDS: usize = 15;
/// How far ahead of the next language its small words have to be.
const LEAD: f64 = 1.5;
/// The same between Danish and Norwegian, which share most of them.
const NEIGHBOUR_LEAD: f64 = 1.05;
/// Letters it takes before letter patterns say anything about a text.
const MIN_LETTERS: usize = 80;

/// What a line is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Script {
    Latin,
    Japanese,
    Korean,
    Han,
    Cyrillic,
    Greek,
    Arabic,
    Hebrew,
    Devanagari,
    Thai,
    /// One there's no model for.
    Other,
}

fn script_of(c: char) -> Option<Script> {
    Some(match c {
        _ if !c.is_alphabetic() => return None,
        // Signs like ー, which say nothing.
        '\u{02B0}'..='\u{036F}' | '\u{30FC}'..='\u{30FF}' | '\u{FF70}' => return None,
        '\u{3041}'..='\u{30FA}' | '\u{FF66}'..='\u{FF9D}' => Script::Japanese,
        '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{AC00}'..='\u{D7AF}' => {
            Script::Korean
        }
        '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '々' => {
            Script::Han
        }
        '\u{0400}'..='\u{052F}' => Script::Cyrillic,
        '\u{0370}'..='\u{03FF}' | '\u{1F00}'..='\u{1FFF}' => Script::Greek,
        '\u{0600}'..='\u{06FF}'
        | '\u{0750}'..='\u{077F}'
        | '\u{FB50}'..='\u{FDFF}'
        | '\u{FE70}'..='\u{FEFF}' => Script::Arabic,
        '\u{0590}'..='\u{05FF}' => Script::Hebrew,
        '\u{0900}'..='\u{097F}' => Script::Devanagari,
        '\u{0E00}'..='\u{0E7F}' => Script::Thai,
        // With its accents, full-width too.
        '\u{0000}'..='\u{024F}' | '\u{1E00}'..='\u{1EFF}' | '\u{FF21}'..='\u{FF5A}' => {
            Script::Latin
        }
        _ => Script::Other,
    })
}

/// The line's script: any other than Latin counts before Latin, and kana
/// before kanji. Lyrics sites swap single Latin letters for Cyrillic or Greek
/// ones that look the same, so those only count as words of their own. A
/// credit ("翻译：…") says nothing about what's sung, and a note beside a Latin
/// line doesn't change it.
pub(crate) fn script(line: &str) -> Option<Script> {
    if crate::lrc::is_credit(line) {
        return None;
    }
    if crate::romanize::mostly_latin(line) {
        return Some(Script::Latin);
    }
    let mut found = None;
    let mut latin = false;
    let mut lone = None;
    for word in line.split(|c: char| !c.is_alphabetic()) {
        let ours: Vec<Script> = word.chars().filter_map(script_of).collect();
        let has_latin = ours.contains(&Script::Latin);
        latin |= has_latin;
        for &s in &ours {
            match s {
                Script::Japanese | Script::Korean => return Some(s),
                Script::Latin => {}
                Script::Cyrillic | Script::Greek if has_latin => {}
                Script::Cyrillic | Script::Greek if ours.len() == 1 => lone = Some(s),
                _ => found = found.or(Some(s)),
            }
        }
    }
    found.or(if latin { Some(Script::Latin) } else { lone })
}

/// Every line's script. Kanji alone could be Japanese or Chinese: it's
/// Japanese when the song has kana.
fn scripts(lines: &[&str]) -> Vec<Option<Script>> {
    let mut out: Vec<_> = lines.iter().map(|l| script(l)).collect();
    if out.contains(&Some(Script::Japanese)) {
        for s in out.iter_mut().filter(|s| **s == Some(Script::Han)) {
            *s = Some(Script::Japanese);
        }
    }
    out
}

/// What the translation goes from.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    /// The song's language, never the one it goes into.
    pub language: Language,
    /// The lines in it, by number.
    pub lines: Vec<usize>,
    /// The lines in English of a song in another language, when it isn't
    /// going into English: they need translating too.
    pub english: Vec<usize>,
}

/// The language to translate these lines from, or `None` when they're in
/// `into` already, or in one that isn't known for sure.
pub fn source(lines: &[&str], into: Language) -> Option<Source> {
    let scripts = scripts(lines);
    let of = |s: Script| -> Vec<usize> {
        (0..lines.len())
            .filter(|&i| scripts[i] == Some(s))
            .collect()
    };
    let text = |which: &[usize]| -> Vec<&str> { which.iter().map(|&i| lines[i]).collect() };

    let lettered = scripts.iter().flatten().count();
    let latin = of(Script::Latin);
    let latin_known = latin_language(&text(&latin));
    let latin_language = latin_known.filter(|l| *l != into);
    // One stray line (a title in kanji over romaji) says nothing about a song.
    let enough =
        |n: usize| n * 5 >= lettered || (n > 1 && (latin_known.is_some() || n * 10 >= lettered));

    // The script, other than Latin and the target's own, most lines are in.
    let mut other: Option<(Language, Vec<usize>)> = None;
    for s in [
        Script::Japanese,
        Script::Korean,
        Script::Han,
        Script::Cyrillic,
        Script::Greek,
        Script::Arabic,
        Script::Hebrew,
        Script::Devanagari,
        Script::Thai,
    ] {
        let which = of(s);
        if which.is_empty()
            || !enough(which.len())
            || other.as_ref().is_some_and(|(_, o)| o.len() >= which.len())
        {
            continue;
        }
        if let Some(l) = script_language(s, &text(&which)).filter(|l| *l != into) {
            other = Some((l, which));
        }
    }
    // Latin lines are the song's own words only when they're most of it: a
    // hook in English doesn't make a Russian song one to translate for a
    // Russian. A few lines of another script in an English song do count for
    // someone reading English.
    let latin_language = latin_language.filter(|_| latin.len() * 2 >= lettered);
    let by_script = other.filter(|(_, o)| latin_language.is_none() || o.len() * 5 >= lettered);
    if let Some((language, which)) = by_script {
        let english = into != ENGLISH && mostly_english(&text(&latin));
        return Some(Source {
            language,
            lines: which,
            english: if english { latin } else { Vec::new() },
        });
    }
    let language = latin_language?;
    let own = latin
        .into_iter()
        .filter(|&i| !leans_away(lines[i], language.code))
        .collect();
    Some(Source {
        language,
        lines: own,
        english: Vec::new(),
    })
}

/// Whether these lines, taken together, are in that language.
pub fn all_in(lines: &[&str], wanted: Language) -> bool {
    let scripts = scripts(lines);
    let Some(first) = scripts.iter().flatten().next().copied() else {
        return false;
    };
    scripts.iter().all(|s| s.is_none_or(|s| s == first))
        && match first {
            Script::Latin => latin_language(lines),
            s => script_language(s, lines),
        } == Some(wanted)
}

/// The language of text in a script of its own.
fn script_language(s: Script, lines: &[&str]) -> Option<Language> {
    let text = lines.join("\n").to_lowercase();
    let has = |letters: &str| text.chars().any(|c| letters.contains(c));
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    // Letter patterns can rule a language out, once there's enough text.
    let not = |lang: Lang| {
        letters >= MIN_LETTERS && whatlang::detect(&text).is_some_and(|i| i.lang() != lang)
    };
    let code = match s {
        Script::Japanese => {
            // A Chinese song with a の for looks isn't Japanese.
            let count = |s| text.chars().filter(|c| script_of(*c) == Some(s)).count();
            let (kana, han) = (count(Script::Japanese), count(Script::Han));
            if kana * 10 < han {
                return None;
            }
            "ja"
        }
        Script::Korean => "ko",
        Script::Han => "zh",
        Script::Greek => "el",
        Script::Thai => "th",
        // Persian, Urdu and Kurdish letters.
        Script::Arabic if has("پچژگکیےٹڈڑںەۆێڵ") || not(Lang::Ara) => return None,
        Script::Arabic => "ar",
        Script::Hebrew if not(Lang::Heb) => return None,
        Script::Hebrew => "he",
        Script::Devanagari if has("ळ") || not(Lang::Hin) => return None,
        Script::Devanagari => "hi",
        Script::Cyrillic => {
            // Belarusian, Serbian, Macedonian and the Turkic languages'.
            if has("ўђјљњћџѓќѕәғқңөұүһӣӯҳҷ") {
                return None;
            }
            let ukrainian = has("іїєґ");
            if ukrainian && has("ыэъё") {
                return None;
            }
            // Bulgarian has no letter of its own, but uses ъ as a vowel.
            let bulgarian = !has("ыэё") && has("ъ");
            let lang = if ukrainian { Lang::Ukr } else { Lang::Rus };
            if bulgarian || not(lang) {
                return None;
            }
            if ukrainian {
                "uk"
            } else {
                "ru"
            }
        }
        Script::Latin | Script::Other => return None,
    };
    language(code)
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphabetic() && c != '\'' && c != '’')
        .map(|w| w.replace('’', "'").trim_matches('\'').to_lowercase())
        .filter(|w| !w.is_empty())
}

fn list(l: &Latin) -> HashSet<&'static str> {
    l.words.split(' ').collect()
}

fn hits<'a>(words: impl IntoIterator<Item = &'a String>, list: &HashSet<&str>) -> usize {
    words
        .into_iter()
        .filter(|w| list.contains(w.as_str()))
        .count()
}

/// The language of text in Latin letters, when both looks agree on it.
fn latin_language(lines: &[&str]) -> Option<Language> {
    // A chorus counts once.
    let mut seen = HashSet::new();
    let lines: Vec<Vec<String>> = lines
        .iter()
        .map(|l| words(l).collect::<Vec<_>>())
        .filter(|w| seen.insert(w.clone()))
        .collect();
    let all: Vec<&String> = lines.iter().flatten().collect();
    if all.iter().collect::<HashSet<_>>().len() < MIN_WORDS {
        return None;
    }
    let share = |l: &Latin| hits(all.iter().copied(), &list(l)) as f64 / all.len() as f64;
    let text = lines
        .iter()
        .map(|w| w.join(" "))
        .collect::<Vec<_>>()
        .join("\n");
    let seems = whatlang::detect(&text)?.lang();
    let best = LATIN.iter().find(|l| l.lang == seems)?;
    let ours = share(best);
    let ahead = LATIN.iter().filter(|l| l.code != best.code).all(|l| {
        let neighbours = matches!((best.code, l.code), ("da", "nb") | ("nb", "da"));
        ours >= share(l) * if neighbours { NEIGHBOUR_LEAD } else { LEAD }
    });
    // Most lines have to hold its words, and no more of another language's: a
    // song that switches halfway is neither.
    let known = list(best);
    let lists: Vec<_> = LATIN.iter().map(list).collect();
    let long: Vec<_> = lines.iter().filter(|w| w.len() >= 4).collect();
    let covered = long
        .iter()
        .filter(|w| {
            let n = hits(**w, &known);
            n > 0 && lists.iter().all(|other| hits(**w, other) <= n)
        })
        .count();
    (ours >= best.share && ahead && covered as f64 >= long.len() as f64 * best.lines)
        .then(|| language(best.code))
        .flatten()
}

/// English lines in a song in another language are too few and too broken
/// up for [`latin_language`]: here its small words are enough, as long as no
/// other language's come close.
fn mostly_english(lines: &[&str]) -> bool {
    let all: Vec<String> = lines.iter().flat_map(|l| words(l)).collect();
    let share = |l: &Latin| hits(&all, &list(l)) as f64 / all.len().max(1) as f64;
    let english = LATIN.iter().find(|l| l.code == "en").map_or(0.0, share);
    english >= 0.25
        && LATIN
            .iter()
            .filter(|l| l.code != "en")
            .all(|l| english >= share(l) * LEAD)
}

/// A line in a song's language that is plainly another one's instead (the
/// Spanish line of an English song).
fn leans_away(line: &str, code: &str) -> bool {
    let words: Vec<String> = words(line).collect();
    let of = |l: &Latin| hits(&words, &list(l));
    LATIN
        .iter()
        .find(|l| l.code == code)
        .is_some_and(|l| of(l) == 0)
        && LATIN.iter().any(|l| of(l) >= 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(lines: &[&str], into: &str) -> Option<&'static str> {
        source(lines, language(into).unwrap()).map(|s| s.language.code)
    }

    const ENGLISH_SONG: &[&str] = &[
        "I left the light on in the hall for you",
        "But you were never coming home",
        "And all the things I meant to say",
        "Are only echoes on the phone",
    ];
    const SPANISH_SONG: &[&str] = &[
        "Dejé la luz encendida para ti",
        "Pero no ibas a volver a casa",
        "Y todo lo que te quería decir",
        "Es solo un eco que se va y me pasa",
    ];

    #[test]
    fn a_song_already_in_the_language_has_no_source() {
        assert_eq!(of(ENGLISH_SONG, "en"), None);
        assert_eq!(of(ENGLISH_SONG, "ru"), Some("en"));
        assert_eq!(of(SPANISH_SONG, "es"), None);
        assert_eq!(of(SPANISH_SONG, "en"), Some("es"));
        assert_eq!(of(&["Город засыпает", "Я жду"], "ru"), None);
        // Nor one with a hook in English.
        let mut hook = vec![
            "Город засыпает",
            "Я жду тебя у моря",
            "Мы были вчера",
            "Ты и я",
        ];
        hook.extend(&ENGLISH_SONG[..2]);
        assert_eq!(of(&hook, "ru"), None);
        assert_eq!(of(&hook, "en"), Some("ru"));
    }

    #[test]
    fn unsure_is_nothing() {
        // Too little to go by.
        assert_eq!(of(&["La la la", "Oh baby"], "ru"), None);
        // Romaji isn't Italian, or anything else.
        let romaji = [
            "Kimi no koe ga kikoeru yoru ni",
            "Boku wa hitori de aruite iru",
            "Hoshi no nai sora no shita de",
            "Mada yume no tsuzuki wo miteru",
        ];
        assert_eq!(of(&romaji, "en"), None);
        // Half one, half the other.
        let both = [&ENGLISH_SONG[..2], &SPANISH_SONG[..2]].concat();
        assert_eq!(of(&both, "ru"), None);
        // No model for Belarusian, Bulgarian, Serbian or Persian.
        assert_eq!(of(&["Мой горад спіць, і я ўжо сплю"], "en"), None);
        assert_eq!(of(&["Къде си ти сега, любов моя"], "en"), None);
        assert_eq!(of(&["Љубав је само реч"], "en"), None);
        assert_eq!(of(&["دلم برای تو تنگ شده پس بیا"], "en"), None);
    }

    #[test]
    fn scripts_settle_the_rest() {
        assert_eq!(of(&["Місто засинає, і я"], "en"), Some("uk"));
        assert_eq!(of(&["Город засыпает"], "en"), Some("ru"));
        assert_eq!(of(&["運命", "君の声"], "en"), Some("ja"));
        assert_eq!(of(&["我爱你"], "en"), Some("zh"));
        // A の for looks in a Chinese song.
        assert_eq!(of(&["我の爱在这个城市里等你回来"], "en"), None);
        // Its title in kanji doesn't make a song in romaji Chinese.
        let romaji = [
            "虹",
            "Boku wa hitori de",
            "Sora wo miteru",
            "Kimi no koe",
            "Yoru ga kuru",
            "Asa made",
        ];
        assert_eq!(of(&romaji, "en"), None);
        assert_eq!(of(&["Σ' αγαπώ"], "en"), Some("el"));
        assert_eq!(of(&["사랑해"], "ja"), Some("ko"));
    }

    #[test]
    fn lookalike_letters_are_not_russian() {
        // Cyrillic е, а and о in English words, and Cyrillic а on its own.
        assert_eq!(script("Thе night wаs lоng"), Some(Script::Latin));
        assert_eq!(script("Such а night"), Some(Script::Latin));
        assert_eq!(script("Я"), Some(Script::Cyrillic));
        assert_eq!(script("Я и love"), Some(Script::Latin));
        assert_eq!(script("Моя love"), Some(Script::Cyrillic));
    }

    #[test]
    fn credits_and_notes_do_not_make_english_foreign() {
        let mut song = ENGLISH_SONG.to_vec();
        song.extend([
            "Gotta keep it on me when I'm in that zone（指枪）",
            "翻译：LloydGarcester",
        ]);
        assert_eq!(of(&song, "en"), None);
        let ru = source(&song, language("ru").unwrap()).unwrap();
        assert_eq!((ru.language.code, ru.lines), ("en", vec![0, 1, 2, 3, 4]));
        // Japanese with English in it is still Japanese.
        assert_eq!(of(&["I love you 君が好き"], "en"), Some("ja"));
    }

    #[test]
    fn a_mixed_song_goes_line_by_line() {
        let song = [
            "君の声が聞こえる",
            "I hear you in the night and you are gone",
            "星のない空",
            "",
        ];
        let en = source(&song, ENGLISH).unwrap();
        assert_eq!((en.lines, en.english), (vec![0, 2], vec![]));
        let ru = source(&song, language("ru").unwrap()).unwrap();
        assert_eq!(ru.language.code, "ja");
        assert_eq!((ru.lines, ru.english), (vec![0, 2], vec![1]));
    }

    #[test]
    fn a_line_in_another_language_is_left_alone() {
        let mut song = [ENGLISH_SONG, ENGLISH_SONG].concat();
        song.push("Y todo lo que te quería");
        let s = source(&song, language("ru").unwrap()).unwrap();
        assert!(!s.lines.contains(&8));
        assert_eq!(s.lines.len(), 8);
    }

    #[test]
    fn every_latin_language_can_be_translated() {
        for l in LATIN {
            assert!(language(l.code).is_some(), "{}", l.code);
        }
    }
}
