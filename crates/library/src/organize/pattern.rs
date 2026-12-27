//! Organize patterns: where a song's file goes, as folders and a file name
//! made from its tags ("{artist}/{album}/{track} {title}").

use serde::Serialize;

/// The fields a pattern can use.
pub const FIELDS: &[&str] = &["artist", "album", "year", "track", "disc", "title"];

/// Longest folder or file name made, in characters (before the extension).
pub const MAX_NAME: usize = 120;
/// Windows' classic path limit, which Explorer and many players still keep to.
pub const MAX_PATH: usize = 259;
/// What a song with no album goes into, instead of an album folder.
pub const SINGLES: &str = "Singles";

#[derive(Debug, Clone, Serialize)]
pub struct Preset {
    pub pattern: &'static str,
    pub label: &'static str,
}

pub const DEFAULT: &str = "{artist}/{album}/{track} {title}";

pub const PRESETS: &[Preset] = &[
    Preset {
        pattern: DEFAULT,
        label: "Artist / Album / 01 Title",
    },
    Preset {
        pattern: "{artist}/{album} ({year})/{track} {title}",
        label: "Artist / Album (Year) / 01 Title",
    },
    Preset {
        pattern: "{artist} - {album}/{track} {title}",
        label: "Artist - Album / 01 Title",
    },
    Preset {
        pattern: "{artist}/{artist} - {title}",
        label: "Artist / Artist - Title",
    },
];

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Text(String),
    Field(&'static str),
}

/// A checked pattern.
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    segments: Vec<Vec<Token>>,
}

/// What a song fills a pattern with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fields {
    pub artist: String,
    /// None: a single (no album, or its album is its own title).
    pub album: Option<String>,
    pub year: Option<i32>,
    pub track: Option<u32>,
    /// Only when the album has more than one disc.
    pub disc: Option<u32>,
    pub title: String,
}

const BAD_TEXT: &[char] = &['<', '>', ':', '"', '|', '?', '*'];

impl Pattern {
    pub fn parse(s: &str) -> Result<Pattern, String> {
        let s = s.trim();
        if s.is_empty() {
            return Err("Write a pattern, for example {artist}/{album}/{track} {title}.".into());
        }
        if s.chars().count() > 200 {
            return Err("That pattern is too long.".into());
        }
        let mut segments = Vec::new();
        for part in s.split(['/', '\\']) {
            let mut tokens = Vec::new();
            let mut rest = part;
            while !rest.is_empty() {
                match rest.find('{') {
                    Some(0) => {
                        let end = rest
                            .find('}')
                            .ok_or("A { has no } to close it.".to_string())?;
                        let name = rest[1..end].trim().to_lowercase();
                        let field = FIELDS
                            .iter()
                            .find(|f| **f == name)
                            .ok_or(format!("{{{name}}} isn't a field. Use {}.", field_list()))?;
                        tokens.push(Token::Field(field));
                        rest = &rest[end + 1..];
                    }
                    Some(i) => {
                        tokens.push(Token::Text(rest[..i].to_string()));
                        rest = &rest[i..];
                    }
                    None => {
                        tokens.push(Token::Text(rest.to_string()));
                        rest = "";
                    }
                }
            }
            for t in &tokens {
                if let Token::Text(x) = t {
                    if x.contains('}') {
                        return Err("A } has no { before it.".into());
                    }
                    if let Some(c) = x.chars().find(|c| BAD_TEXT.contains(c) || c.is_control()) {
                        return Err(format!("{c} can't be used in a file name."));
                    }
                }
            }
            let only_text: String = tokens
                .iter()
                .filter_map(|t| match t {
                    Token::Text(x) => Some(x.trim()),
                    _ => None,
                })
                .collect();
            let has_field = tokens.iter().any(|t| matches!(t, Token::Field(_)));
            if !has_field && (only_text.is_empty() || only_text.chars().all(|c| c == '.')) {
                return Err(
                    "Each folder in the pattern needs a name (no empty, . or .. parts).".into(),
                );
            }
            segments.push(tokens);
        }
        if segments.len() > 8 {
            return Err("That's too many folders.".into());
        }
        let last_has_title = segments
            .last()
            .is_some_and(|l| l.contains(&Token::Field("title")));
        if !last_has_title {
            return Err("The file name (after the last /) needs {title}.".into());
        }
        Ok(Pattern { segments })
    }

    /// The folders and file name (without extension) for a song, made safe
    /// for Windows. Empty fields drop out with the spaces, dashes and
    /// brackets around them.
    pub fn render(&self, f: &Fields) -> Vec<String> {
        let album = f.album.clone().unwrap_or_else(|| SINGLES.to_string());
        let value = |name: &str| -> String {
            let v = match name {
                "artist" => f.artist.clone(),
                "album" => album.clone(),
                "year" => f.year.map(|y| y.to_string()).unwrap_or_default(),
                "track" => f
                    .album
                    .as_ref()
                    .and(f.track)
                    .map(|n| format!("{n:02}"))
                    .unwrap_or_default(),
                "disc" => f
                    .album
                    .as_ref()
                    .and(f.disc)
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
                "title" => f.title.clone(),
                _ => String::new(),
            };
            safe_value(&v)
        };
        let n = self.segments.len();
        let mut out = Vec::new();
        for (i, seg) in self.segments.iter().enumerate() {
            let mut parts: Vec<(bool, String)> = seg
                .iter()
                .map(|t| match t {
                    Token::Text(x) => (false, x.clone()),
                    Token::Field(name) => (true, value(name)),
                })
                .collect();
            drop_empty_fields(&mut parts);
            let joined: String = parts.into_iter().map(|(_, s)| s).collect();
            let name = finish_name(&joined);
            if !name.is_empty() {
                out.push(name);
            } else if i == n - 1 {
                out.push("Untitled".into());
            }
        }
        out
    }
}

fn field_list() -> String {
    FIELDS
        .iter()
        .map(|f| format!("{{{f}}}"))
        .collect::<Vec<_>>()
        .join(", ")
}

const SEPARATORS: &[char] = &[' ', '-', '–', '—', '_', '.', ',', '·'];

fn closing(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

/// Takes empty fields out with the pattern's own text around them: a
/// bracket pair around just that field, else the separator before it (or
/// after it, when nothing came before). A song's own names are never cut.
fn drop_empty_fields(parts: &mut [(bool, String)]) {
    for i in 0..parts.len() {
        if !parts[i].0 || !parts[i].1.is_empty() {
            continue;
        }
        let prev_open = i
            .checked_sub(1)
            .filter(|p| !parts[*p].0)
            .and_then(|p| parts[p].1.trim_end().chars().last().map(|c| (p, c)))
            .and_then(|(p, c)| closing(c).map(|close| (p, close)));
        let next = (i + 1 < parts.len() && !parts[i + 1].0).then_some(i + 1);
        if let (Some((p, close)), Some(nx)) = (prev_open, next) {
            if parts[nx].1.trim_start().starts_with(close) {
                let t = parts[p].1.trim_end();
                let t = t[..t.len() - 1].trim_end().to_string();
                parts[p].1 = t;
                let rest = parts[nx].1.trim_start();
                parts[nx].1 = rest[close.len_utf8()..].to_string();
                continue;
            }
        }
        let something_before = parts[..i].iter().any(|(_, s)| !s.trim().is_empty());
        if something_before {
            if let Some(p) = (0..i).rev().find(|p| !parts[*p].0) {
                if p == i - 1 {
                    parts[p].1 = parts[p].1.trim_end_matches(SEPARATORS).to_string();
                }
            }
        } else if let Some(nx) = next {
            parts[nx].1 = parts[nx].1.trim_start_matches(SEPARATORS).to_string();
        }
    }
}

/// A song's name made safe to use in a folder or file name: characters
/// Windows doesn't allow become the look-alikes yt-dlp uses.
pub fn safe_value(s: &str) -> String {
    let mapped: String = s
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '<' => '＜',
            '>' => '＞',
            ':' => '：',
            '"' => '＂',
            '/' => '／',
            '\\' => '＼',
            '|' => '｜',
            '?' => '？',
            '*' => '＊',
            c => c,
        })
        .collect();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// One folder or file name: spaces tidied, no trailing dots or spaces,
/// reserved names avoided, at most [`MAX_NAME`] characters.
fn finish_name(s: &str) -> String {
    let mut name = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.chars().count() > MAX_NAME {
        name = name.chars().take(MAX_NAME).collect();
    }
    let name = name.trim_end_matches(['.', ' ']).trim_start().to_string();
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        return format!("{name}_");
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> Fields {
        Fields {
            artist: "Otuka".into(),
            album: Some("Mirror Lake".into()),
            year: Some(2023),
            track: Some(3),
            disc: None,
            title: "Glass".into(),
        }
    }

    fn render(p: &str, f: &Fields) -> String {
        Pattern::parse(p).unwrap().render(f).join("/")
    }

    #[test]
    fn the_default_layout() {
        assert_eq!(render(DEFAULT, &song()), "Otuka/Mirror Lake/03 Glass");
    }

    #[test]
    fn singles_go_to_singles_without_a_number() {
        let mut f = song();
        f.album = None;
        assert_eq!(render(DEFAULT, &f), "Otuka/Singles/Glass");
    }

    #[test]
    fn empty_fields_drop_out_with_what_is_around_them() {
        let mut f = song();
        f.year = None;
        f.track = None;
        assert_eq!(
            render("{artist}/{album} ({year})/{track} {title}", &f),
            "Otuka/Mirror Lake/Glass"
        );
        assert_eq!(
            render("{artist}/{album} [{year}]/{disc}-{track} - {title}", &f),
            "Otuka/Mirror Lake/Glass"
        );
        f.track = Some(1);
        f.disc = Some(2);
        assert_eq!(
            render("{artist}/{album}/{disc}-{track} {title}", &f),
            "Otuka/Mirror Lake/2-01 Glass"
        );
        f.disc = None;
        assert_eq!(
            render("{artist}/{album}/{disc}-{track} {title}", &f),
            "Otuka/Mirror Lake/01 Glass"
        );
    }

    #[test]
    fn names_are_never_cut() {
        let f = Fields {
            artist: "-ezra_".into(),
            album: None,
            title: "...and so on.".into(),
            ..Default::default()
        };
        // Trailing dots go (Windows drops them); the rest of the names stay.
        assert_eq!(render(DEFAULT, &f), "-ezra_/Singles/...and so on");
    }

    #[test]
    fn windows_safe_names() {
        let f = Fields {
            artist: "AC/DC".into(),
            album: Some("Who: \"Why?\"".into()),
            track: Some(1),
            title: "CON".into(),
            ..Default::default()
        };
        assert_eq!(render(DEFAULT, &f), "AC／DC/Who： ＂Why？＂/01 CON");
        let f = Fields {
            artist: "CON".into(),
            title: "x".into(),
            ..Default::default()
        };
        assert_eq!(render("{artist}/{title}", &f), "CON_/x");
        let long = "a".repeat(300);
        let f = Fields {
            artist: long,
            title: "x".into(),
            ..Default::default()
        };
        assert_eq!(
            render("{artist}/{title}", &f)
                .split('/')
                .next()
                .unwrap()
                .chars()
                .count(),
            MAX_NAME
        );
    }

    #[test]
    fn bad_patterns_are_refused() {
        for p in [
            "",
            "{artist}/{album}",
            "{artist}/../{title}",
            "{artist}//{title}",
            "{nope}/{title}",
            "{artist/{title}",
            "a:b/{title}",
            "{title}}",
        ] {
            assert!(Pattern::parse(p).is_err(), "{p}");
        }
        assert!(Pattern::parse("Music\\{ARTIST}\\{title}").is_ok());
        for p in PRESETS {
            assert!(Pattern::parse(p.pattern).is_ok());
        }
    }
}
