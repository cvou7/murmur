//! Lyrics as Murmur keeps them, and reading LRC text.
//!
//! LRC is the common synced-lyrics format: `[mm:ss.xx]line`. A line can carry
//! several times (a repeated chorus), and a file can start with tags like
//! `[ar:Artist]` or `[offset:+200]`. Enhanced LRC also times each word
//! (`[00:12.00]<00:12.00>hey <00:12.40>you`): those times are kept, for
//! karaoke-style lyrics. Anything that isn't LRC is plain text.

use serde::{Deserialize, Serialize};

/// One synced line: when it starts (seconds) and what's sung.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub time: f64,
    pub text: String,
    /// Each word's timing, when the source has it (karaoke-style).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<Vec<Word>>,
    /// The line has no time of its own: it keeps the one before
    /// for its place, and is never lit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untimed: bool,
}

impl Line {
    pub fn new(time: f64, text: impl Into<String>) -> Line {
        Line {
            time,
            text: text.into(),
            words: None,
            untimed: false,
        }
    }
}

/// One timed word (or syllable) of a line: when it starts and ends
/// (seconds). Its text keeps the space after it, so a line's words joined
/// give the line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub time: f64,
    pub end: f64,
    pub text: String,
}

/// How long a line's last word lasts when nothing says (no end mark and the
/// next line is far off).
const LAST_WORD_S: f64 = 1.5;

/// Words with their start times, ends set from the next word's start; the
/// last ends at `end`. `None` with fewer than two words.
pub fn timed_words(starts: Vec<(f64, String)>, end: f64) -> Option<Vec<Word>> {
    let starts: Vec<(f64, String)> = starts
        .into_iter()
        .filter(|(_, t)| !t.trim().is_empty())
        .collect();
    if starts.len() < 2 {
        return None;
    }
    let mut words = Vec::with_capacity(starts.len());
    for (i, (t, text)) in starts.iter().enumerate() {
        let next = starts.get(i + 1).map(|n| n.0).unwrap_or(end.max(*t));
        words.push(Word {
            time: *t,
            end: next.max(*t),
            text: text.clone(),
        });
    }
    Some(words)
}

/// A song's lyrics: synced lines when there's a synced version, and the
/// plain text either way (built from the lines when only synced exists).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Lyrics {
    pub synced: Option<Vec<Line>>,
    pub plain: String,
    /// The song has no words (LRCLIB's mark).
    #[serde(default)]
    pub instrumental: bool,
}

impl Lyrics {
    pub fn is_empty(&self) -> bool {
        !self.instrumental && self.plain.trim().is_empty() && self.synced.is_none()
    }

    pub fn from_plain(text: &str) -> Lyrics {
        Lyrics {
            synced: None,
            plain: tidy_text(text),
            instrumental: false,
        }
    }

    /// Reads text that may be LRC: synced when at least a few lines carry
    /// times, plain otherwise.
    pub fn from_text(text: &str) -> Lyrics {
        match parse(text) {
            Some(lines) => Lyrics {
                plain: plain_of(&lines),
                synced: Some(lines),
                instrumental: false,
            },
            None => Lyrics::from_plain(text),
        }
    }

    pub fn from_lines(lines: Vec<Line>) -> Lyrics {
        Lyrics {
            plain: plain_of(&lines),
            synced: Some(lines),
            instrumental: false,
        }
    }
}

/// A credit line the lyric sites put around the words ("作词 : …",
/// "Producer : …", "翻译：…").
pub fn is_credit(text: &str) -> bool {
    const LABELS: &[&str] = &[
        "作词",
        "作曲",
        "编曲",
        "制作人",
        "制作",
        "混音",
        "母带",
        "录音",
        "和声",
        "吉他",
        "贝斯",
        "鼓",
        "监制",
        "出品",
        "发行",
        "词",
        "曲",
        "翻译",
        "翻譯",
        "译",
        "譯",
        "校对",
        "歌词",
        "歌词贡献者",
        "翻译贡献者",
        "lyrics",
        "lyricist",
        "lyrics by",
        "written by",
        "writer",
        "composer",
        "composed by",
        "music",
        "music by",
        "producer",
        "produced by",
        "prod",
        "prod.",
        "arranger",
        "arranged by",
        "mixed by",
        "mixing",
        "mastered by",
        "mastering",
        "recorded by",
        "engineer",
        "translation",
        "translated by",
        "vocals",
        "artist",
        "op",
        "sp",
    ];
    let Some(i) = text.find([':', '：']) else {
        return false;
    };
    let label = text[..i].trim().to_lowercase();
    let rest = text[i..].trim_start_matches([':', '：']).trim();
    !rest.is_empty() && LABELS.contains(&label.as_str())
}

/// Line ends evened out, spaces trimmed, no runs of blank lines, nothing
/// before the first line or after the last.
pub fn tidy_text(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    for l in text.split('\n') {
        let l = l.trim();
        if l.is_empty() && out.last().is_none_or(|p| p.is_empty()) {
            continue;
        }
        out.push(l);
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

fn plain_of(lines: &[Line]) -> String {
    tidy_text(
        &lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// `mm:ss`, `mm:ss.xx`, `mm:ss.xxx` or `mm:ss:xx`, in seconds.
fn time(s: &str) -> Option<f64> {
    let (m, rest) = s.split_once(':')?;
    let m: u32 = m.trim().parse().ok()?;
    let (sec, frac) = match rest.split_once(['.', ':']) {
        Some((a, b)) => (a, Some(b)),
        None => (rest, None),
    };
    let sec: u32 = sec.trim().parse().ok()?;
    if sec >= 60 {
        return None;
    }
    let frac = match frac {
        Some(f) if !f.is_empty() && f.len() <= 3 && f.chars().all(|c| c.is_ascii_digit()) => {
            f.parse::<f64>().ok()? / 10f64.powi(f.len() as i32)
        }
        Some(_) => return None,
        None => 0.0,
    };
    Some(m as f64 * 60.0 + sec as f64 + frac)
}

/// The synced lines of LRC text, in time order, or `None` when it isn't LRC
/// (fewer than two timed lines).
pub fn parse(text: &str) -> Option<Vec<Line>> {
    let mut offset = 0.0;
    let mut lines: Vec<Line> = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut times: Vec<f64> = Vec::new();
        while let Some(after) = rest.strip_prefix('[') {
            let Some(end) = after.find(']') else { break };
            let inner = &after[..end];
            if let Some(t) = time(inner) {
                times.push(t);
            } else if let Some(v) = inner.strip_prefix("offset:") {
                // Milliseconds; positive means the lyrics come earlier.
                if let Ok(ms) = v.trim().parse::<f64>() {
                    offset = ms / 1000.0;
                }
            }
            rest = after[end + 1..].trim_start();
        }
        let text = strip_word_times(rest);
        // Word times ("<00:12.34>word") only mean something on a line sung once.
        let words = if times.len() == 1 {
            word_times(rest)
        } else {
            None
        };
        for t in times {
            lines.push(Line {
                time: t,
                text: text.clone(),
                words: words.clone(),
                untimed: false,
            });
        }
    }
    if lines.len() < 2 {
        return None;
    }
    for l in &mut lines {
        l.time = (l.time - offset).max(0.0);
    }
    lines.sort_by(|a, b| a.time.total_cmp(&b.time));
    // Word times get the offset too; a line's last word ends at its end mark,
    // or at the next line (not too far off).
    for i in 0..lines.len() {
        let next_line = lines.get(i + 1).map(|l| l.time);
        let l = &mut lines[i];
        let Some((starts, end_mark)) = l.words_raw() else {
            continue;
        };
        let shifted: Vec<(f64, String)> = starts
            .into_iter()
            .map(|(t, w)| ((t - offset).max(0.0), w))
            .collect();
        let last = shifted.last().map(|w| w.0).unwrap_or(l.time);
        let end = match (end_mark, next_line) {
            (Some(e), _) => (e - offset).max(0.0),
            (None, Some(n)) => n.min(last + LAST_WORD_S),
            (None, None) => last + LAST_WORD_S,
        };
        l.words = timed_words(shifted, end);
    }
    // A blank timed line at the very start is only a pause.
    while lines.first().is_some_and(|l| l.text.is_empty()) {
        lines.remove(0);
    }
    (lines.len() >= 2).then_some(lines)
}

/// Raw word starts kept in a line by [`word_times`] (ends still unknown,
/// marked as NaN), and the end mark if the line has one.
type RawWords = (Vec<(f64, String)>, Option<f64>);

impl Line {
    fn words_raw(&self) -> Option<RawWords> {
        let words = self.words.as_ref()?;
        let mut starts = Vec::new();
        let mut end = None;
        for w in words {
            if w.text.is_empty() {
                end = Some(w.time);
            } else {
                starts.push((w.time, w.text.clone()));
            }
        }
        Some((starts, end))
    }
}

/// The words of an enhanced-LRC line with their start times (unfinished:
/// ends are filled in once every line is read). A trailing `<mm:ss>` with no
/// word marks when the last word ends.
fn word_times(s: &str) -> Option<Vec<Word>> {
    let mut words: Vec<Word> = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        let Some(j) = rest[i..].find('>') else { break };
        // Anything else in angle brackets: not enhanced LRC.
        let t = time(&rest[i + 1..i + j])?;
        let after = &rest[i + j + 1..];
        let text_end = after.find('<').unwrap_or(after.len());
        let text = &after[..text_end];
        if !words.is_empty() || rest[..i].trim().is_empty() {
            words.push(Word {
                time: t,
                end: f64::NAN,
                text: if text.trim().is_empty() {
                    String::new()
                } else {
                    // One space after a word, none before.
                    let t = text.trim_start();
                    if t.ends_with(char::is_whitespace) {
                        format!("{} ", t.trim_end())
                    } else {
                        t.to_string()
                    }
                },
            });
        }
        rest = &after[text_end..];
    }
    (words.iter().filter(|w| !w.text.is_empty()).count() >= 2).then_some(words)
}

fn strip_word_times(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        match rest[i..].find('>') {
            Some(j) if time(&rest[i + 1..i + j]).is_some() => rest = &rest[i + j + 1..],
            _ => {
                out.push('<');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lrc_with_tags_repeats_and_offset() {
        let t = "[ar:someone]\n[ti:song]\n[offset:500]\n[00:12.50]first line\n[00:20.00][01:05.25]chorus\n[00:30:10]third\n";
        let lines = parse(t).unwrap();
        let got: Vec<(f64, &str)> = lines.iter().map(|l| (l.time, l.text.as_str())).collect();
        assert_eq!(
            got,
            vec![
                (12.0, "first line"),
                (19.5, "chorus"),
                (29.6, "third"),
                (64.75, "chorus")
            ]
        );
    }

    #[test]
    fn plain_text_is_not_lrc() {
        assert!(parse("just words\nmore words").is_none());
        let l = Lyrics::from_text("  just words \r\n\r\n\r\nmore words\n\n");
        assert_eq!(l.synced, None);
        assert_eq!(l.plain, "just words\n\nmore words");
    }

    #[test]
    fn word_times_and_three_digit_fractions() {
        let lines = parse("[00:01.123]<00:01.123>hey <00:01.500>you\n[00:02]next").unwrap();
        assert_eq!(lines[0].text, "hey you");
        assert!((lines[0].time - 1.123).abs() < 1e-9);
        assert_eq!(lines[1].time, 2.0);
        let w = lines[0].words.as_ref().unwrap();
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].text, "hey ");
        assert_eq!(w[0].end, 1.5);
        assert_eq!(w[1].text, "you");
        // The next line starts within the usual length: the word ends there.
        assert_eq!(w[1].end, 2.0);
        assert!(lines[1].words.is_none());
    }

    #[test]
    fn word_end_marks_and_offset() {
        let lines = parse(
            "[offset:1000]\n[00:10.00]<00:10.00>one <00:10.50>two <00:11.20>\n[00:30.00]later\n",
        )
        .unwrap();
        let w = lines[0].words.as_ref().unwrap();
        assert_eq!((w[0].time, w[0].end), (9.0, 9.5));
        assert_eq!((w[1].time, w[1].end), (9.5, 10.2));
        assert_eq!(w.len(), 2);
        // A repeated line has no word times (they'd be wrong the second time).
        let rep = parse("[00:01.00][00:09.00]<00:01.00>a <00:01.50>b\n[00:03.00]c").unwrap();
        assert!(rep.iter().all(|l| l.words.is_none()));
    }

    #[test]
    fn plain_from_synced_keeps_breaks() {
        let l = Lyrics::from_text("[00:01.00]a\n[00:02.00]\n[00:03.00]b");
        assert_eq!(l.plain, "a\n\nb");
        assert_eq!(l.synced.unwrap().len(), 3);
    }
}
