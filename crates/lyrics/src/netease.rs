//! NetEase Cloud Music (music.163.com): synced lyrics for a lot of songs the
//! other sites don't have, underground and Asian music especially, often
//! timed word by word (its "yrc" lyrics, for karaoke-style display). No key,
//! no sign-in. Its API isn't an official one, so it's the last site asked
//! and a failure only means "not from here".
//!
//! Found by name, so a result is used only when it's the same song by the
//! core's exact rule (title, artist and length). A result that's close but
//! not exact is offered as a possible match for the user to confirm; it is
//! never used on its own.

use std::time::Duration;

use murmur_core::names::{self, MatchKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::lrc::{is_credit, timed_words, Line, Lyrics};
use crate::lrclib::{self, Song};
use crate::search_name::Name;

pub const DEFAULT_BASE: &str = "https://music.163.com";
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";
const TIMEOUT: Duration = Duration::from_secs(15);
/// How many exact results have their lyrics asked for (one can be empty).
const TRY_EXACT: usize = 3;
/// How many possible matches are offered.
const MAX_POSSIBLE: usize = 3;

/// One search result.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// Seconds.
    pub duration: Option<f64>,
}

/// A result that's close but not surely the same song: shown to the user,
/// used only when they say it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Possible {
    /// Always `netease` for now.
    pub source: String,
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration: Option<f64>,
}

impl Record {
    fn key(&self) -> MatchKey {
        MatchKey::new(&self.title, Some(&self.artist), self.duration)
    }

    fn possible(&self) -> Possible {
        Possible {
            source: "netease".into(),
            id: self.id,
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: self.album.clone(),
            duration: self.duration,
        }
    }
}

/// The search answer's songs.
pub fn parse_search(v: &Value) -> Vec<Record> {
    let Some(songs) = v.pointer("/result/songs").and_then(Value::as_array) else {
        return Vec::new();
    };
    songs
        .iter()
        .filter_map(|s| {
            let id = s.get("id").and_then(Value::as_i64)?;
            let title = s.get("name").and_then(Value::as_str)?.trim().to_string();
            let artists: Vec<&str> = s
                .get("artists")
                .or_else(|| s.get("ar"))
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.get("name").and_then(Value::as_str))
                        .map(str::trim)
                        .filter(|x| !x.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let album = s
                .get("album")
                .or_else(|| s.get("al"))
                .and_then(|a| a.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .filter(|a| !a.trim().is_empty());
            let duration = s
                .get("duration")
                .or_else(|| s.get("dt"))
                .and_then(Value::as_f64)
                .map(|ms| ms / 1000.0)
                .filter(|d| *d > 0.0);
            (!title.is_empty() && !artists.is_empty()).then(|| Record {
                id,
                title,
                artist: artists.join(", "),
                album,
                duration,
            })
        })
        .collect()
}

/// Results that are the same song, closest length first. When the song's
/// length isn't known, only when every such result agrees on the length.
pub fn exact<'a>(records: &'a [Record], song: &Song) -> Vec<&'a Record> {
    let key = song.key();
    if key.artists.is_empty() {
        return Vec::new();
    }
    let mut fits: Vec<&Record> = records
        .iter()
        .filter(|r| r.duration.is_some() && lrclib::same_song(&key, &r.key()))
        .collect();
    match key.duration {
        Some(d) => fits.sort_by(|a, b| {
            let off = |r: &Record| (r.duration.unwrap_or(0.0) - d).abs();
            off(a).total_cmp(&off(b))
        }),
        None => {
            let first = fits.first().and_then(|r| r.duration);
            if fits.iter().any(|r| {
                first
                    .is_none_or(|f| (r.duration.unwrap_or(0.0) - f).abs() > names::LENGTH_TOLERANCE)
            }) {
                return Vec::new();
            }
        }
    }
    fits
}

/// Results close enough to show the user, but not exact: the same title by
/// the same artist at another length (or with no length to compare), or the
/// same artist and length with a title that holds the other (an extra word
/// or tag). Never used without the user saying so.
pub fn possible(records: &[Record], song: &Song) -> Vec<Possible> {
    let key = song.key();
    if key.title.is_empty() || key.artists.is_empty() {
        return Vec::new();
    }
    records
        .iter()
        .filter(|r| {
            let other = r.key();
            if key.same_song(&other) && key.duration.is_some() {
                return false; // exact: not a "possible" one
            }
            let artist = key.artists.iter().any(|a| other.artists.contains(a));
            let length = match (key.duration, other.duration) {
                (Some(a), Some(b)) => (a - b).abs() <= names::LENGTH_TOLERANCE,
                _ => false,
            };
            let (a, b) = (plain_letters(&key.title), plain_letters(&other.title));
            let holds = !b.is_empty() && (b.contains(&a) || a.contains(&b));
            artist && (a == b || (length && holds))
        })
        .take(MAX_POSSIBLE)
        .map(Record::possible)
        .collect()
}

/// Latin letters without their accents ("à la mode" and "a la mode"), for
/// offering a close result only: exact matching keeps the accents.
fn plain_letters(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ě' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' => 'u',
            'ý' | 'ÿ' => 'y',
            'š' | 'ś' => 's',
            'ž' | 'ź' | 'ż' => 'z',
            'ř' => 'r',
            other => other,
        })
        .collect()
}

/// Leading `[mm:ss]` or `[tag:…]` parts of a line.
fn without_tags(line: &str) -> &str {
    let mut l = line.trim_start();
    while l.starts_with('[') {
        match l.find(']') {
            Some(i) => l = l[i + 1..].trim_start(),
            None => break,
        }
    }
    l
}

/// Lines of NetEase's word-timed lyrics: `[start,duration](start,duration,0)word…`
/// in milliseconds. Other lines (credits as JSON) are skipped.
pub fn parse_yrc(text: &str) -> Option<Vec<Line>> {
    let mut lines = Vec::new();
    for raw in text.lines() {
        let raw = raw.trim();
        let Some(rest) = raw.strip_prefix('[') else {
            continue;
        };
        let Some((head, body)) = rest.split_once(']') else {
            continue;
        };
        let mut nums = head.split(',').map(|n| n.trim().parse::<f64>());
        let (Some(Ok(start)), Some(Ok(dur))) = (nums.next(), nums.next()) else {
            continue;
        };
        let mut starts: Vec<(f64, String)> = Vec::new();
        let mut ends = Vec::new();
        let mut rest = body;
        while let Some(i) = rest.find('(') {
            let Some(j) = rest[i..].find(')') else { break };
            let mut n = rest[i + 1..i + j]
                .split(',')
                .map(|n| n.trim().parse::<f64>());
            let (Some(Ok(ws)), Some(Ok(wd))) = (n.next(), n.next()) else {
                break;
            };
            let after = &rest[i + j + 1..];
            let k = after.find('(').unwrap_or(after.len());
            starts.push((ws / 1000.0, after[..k].to_string()));
            ends.push((ws + wd) / 1000.0);
            rest = &after[k..];
        }
        let text: String = starts.iter().map(|w| w.1.as_str()).collect();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let end = ends.last().copied().unwrap_or((start + dur) / 1000.0);
        let mut words = timed_words(starts, end);
        // The site's own word ends, where it gives them.
        if let Some(ws) = words.as_mut() {
            if ws.len() == ends.len() {
                for (w, e) in ws.iter_mut().zip(&ends) {
                    w.end = e.max(w.time);
                }
            }
        }
        lines.push(Line {
            time: start / 1000.0,
            text,
            words,
            untimed: false,
        });
    }
    lines.sort_by(|a, b| a.time.total_cmp(&b.time));
    (lines.len() >= 2).then_some(lines)
}

/// Synced lines without the credits at either end, or `None` with no words
/// left (or only NetEase's "lyrics yet to be released" filler).
fn clean(mut lines: Vec<Line>) -> Option<Vec<Line>> {
    // Credits sit at the top; once a sung line comes, stop looking.
    let first = lines
        .iter()
        .position(|x| !x.text.is_empty() && !is_credit(&x.text))
        .unwrap_or(lines.len());
    lines.drain(..first);
    // Translators and checkers sign at the bottom.
    while lines
        .last()
        .is_some_and(|x| x.text.is_empty() || is_credit(&x.text))
    {
        lines.pop();
    }
    let filler = lines.iter().any(|l| {
        l.text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
            .contains("yet to be released")
    });
    if filler || lines.iter().filter(|x| !x.text.is_empty()).count() < 2 {
        return None;
    }
    Some(lines)
}

/// The lyric answer's lines: word-timed when it has them, else synced when
/// it has times. Credit lines at the start are dropped. `None` when there
/// are no words.
pub fn parse_lyric(v: &Value) -> Option<Lyrics> {
    if let Some(lines) = v
        .pointer("/yrc/lyric")
        .and_then(Value::as_str)
        .and_then(parse_yrc)
        .and_then(clean)
    {
        return Some(Lyrics::from_lines(lines));
    }
    let text = v.pointer("/lrc/lyric").and_then(Value::as_str)?;
    let l = Lyrics::from_text(text);
    let l = match l.synced {
        Some(lines) => Lyrics::from_lines(clean(lines)?),
        None => {
            let kept: Vec<&str> = l
                .plain
                .lines()
                .skip_while(|x| {
                    let x = without_tags(x);
                    x.is_empty() || is_credit(x)
                })
                .collect();
            let end = kept
                .iter()
                .rposition(|x| {
                    let x = without_tags(x);
                    !x.is_empty() && !is_credit(x)
                })
                .map_or(0, |i| i + 1);
            let l = Lyrics::from_plain(&kept[..end].join("\n"));
            if l.is_empty() {
                return None;
            }
            l
        }
    };
    Some(l)
}

/// What a search for a song ended with.
#[derive(Debug, Default)]
pub struct Outcome {
    pub lyrics: Option<Lyrics>,
    pub possible: Vec<Possible>,
    /// Every song the searches answered with.
    pub records: Vec<Record>,
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
}

impl Client {
    pub fn new(base: &str) -> Client {
        Client {
            http: reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .timeout(TIMEOUT)
                .build()
                .expect("HTTP client builds"),
            base: base.trim_end_matches('/').to_string(),
        }
    }

    async fn get(&self, path: &str, params: &[(&str, &str)]) -> anyhow::Result<Value> {
        let res = self
            .http
            .get(format!("{}{path}", self.base))
            .header("Referer", "https://music.163.com/")
            .query(params)
            .send()
            .await?;
        if !res.status().is_success() {
            anyhow::bail!("NetEase answered {}", res.status());
        }
        // It sometimes answers JSON as text/plain.
        Ok(serde_json::from_str(&res.text().await?)?)
    }

    pub(crate) async fn search(&self, words: &str) -> anyhow::Result<Vec<Record>> {
        let v = self
            .get(
                "/api/search/get",
                &[
                    ("s", words),
                    ("type", "1"),
                    ("limit", "10"),
                    ("offset", "0"),
                ],
            )
            .await?;
        Ok(parse_search(&v))
    }

    /// The lyrics of one NetEase song (by its id).
    pub async fn lyric(&self, id: i64) -> anyhow::Result<Option<Lyrics>> {
        let id = id.to_string();
        let v = self
            .get(
                "/api/song/lyric",
                // lv: line-timed lyrics, yv: word-timed ("yrc") lyrics.
                &[("id", id.as_str()), ("lv", "1"), ("yv", "1")],
            )
            .await?;
        Ok(parse_lyric(&v))
    }

    /// The song's lyrics if a result is surely the same song, else the
    /// results close enough to ask the user about.
    pub async fn find(&self, song: &Song) -> anyhow::Result<Outcome> {
        let key = song.key();
        if key.title.is_empty() || key.artists.is_empty() {
            return Ok(Outcome::default());
        }
        let artist = song
            .artist
            .as_deref()
            .and_then(|a| {
                a.split([',', ';', '&'])
                    .map(str::trim)
                    .find(|s| !s.is_empty())
            })
            .unwrap_or("");
        let title = names::strip_video_words(&song.title);
        let mut records = self.search(&format!("{artist} {title}")).await?;
        // The site may know the artist by another name, which spoils the
        // search: ask for the title alone.
        if exact(&records, song).is_empty() && !title.is_ascii() {
            records.extend(self.search(&title).await?);
        }
        let lyrics = self.words_of(exact(&records, song)).await;
        let possible = if lyrics.is_some() {
            Vec::new()
        } else {
            possible(&records, song)
        };
        Ok(Outcome {
            lyrics,
            possible,
            records,
        })
    }

    /// The first of these songs' lyrics that are synced, else the first plain ones.
    async fn words_of(&self, songs: Vec<&Record>) -> Option<Lyrics> {
        let mut plain = None;
        for r in songs.into_iter().take(TRY_EXACT) {
            match self.lyric(r.id).await {
                Ok(Some(l)) if l.synced.is_some() => {
                    tracing::debug!(title = %r.title, artist = %r.artist, length = r.duration, "NetEase has it");
                    return Some(l);
                }
                Ok(Some(l)) => {
                    plain.get_or_insert(l);
                }
                Ok(None) => {}
                Err(e) => tracing::debug!(error = %e, "NetEase lyric failed"),
            }
        }
        plain
    }

    /// Lyrics of the songs under this name, whatever their length: closest
    /// length first.
    pub async fn among(&self, records: &[Record], name: &Name) -> Option<Lyrics> {
        let mut fits: Vec<&Record> = records
            .iter()
            .filter(|r| name.fits(&r.title, &r.artist, r.album.as_deref(), r.duration))
            .collect();
        fits.sort_by(|a, b| name.off(a.duration).total_cmp(&name.off(b.duration)));
        self.words_of(fits).await
    }

    /// Searches for a song as it may be filed.
    pub async fn find_as(&self, name: &Name) -> anyhow::Result<Option<Lyrics>> {
        let artist = name.song.artist.as_deref().unwrap_or_default();
        let first = artist.split([',', ';', '&']).next().unwrap_or("").trim();
        let words = format!("{first} {}", name.song.title);
        let records = self.search(words.trim()).await?;
        Ok(self.among(&records, name).await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rec(id: i64, title: &str, artist: &str, d: f64) -> Record {
        Record {
            id,
            title: title.into(),
            artist: artist.into(),
            album: None,
            duration: Some(d),
        }
    }

    fn song(title: &str, artist: &str, d: Option<f64>) -> Song {
        Song {
            title: title.into(),
            artist: Some(artist.into()),
            duration: d,
        }
    }

    #[test]
    fn reads_search_results() {
        let v = json!({"result": {"songs": [
            {"id": 1, "name": "à la mode", "artists": [{"name": "Lucy Bedroque"}], "album": {"name": "x"}, "duration": 123456},
            {"id": 2, "name": "", "artists": [{"name": "A"}], "duration": 1000},
            {"id": 3, "name": "b", "ar": [{"name": "A"}, {"name": "B"}], "al": {"name": ""}, "dt": 2000}
        ]}, "code": 200});
        let r = parse_search(&v);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].title, "à la mode");
        assert_eq!(r[0].duration, Some(123.456));
        assert_eq!(r[1].artist, "A, B");
        assert_eq!(r[1].album, None);
        assert!(parse_search(&json!({"code": 200, "result": {}})).is_empty());
    }

    #[test]
    fn only_the_same_song_is_used() {
        let records = vec![
            rec(1, "warning 1313", "Lucy Bedroque", 150.0),
            rec(2, "warning 1313", "Someone Else", 140.0),
            rec(3, "warning", "Lucy Bedroque", 140.0),
            rec(4, "warning 1313", "Lucy Bedroque", 141.0),
        ];
        let s = song("warning 1313", "Lucy Bedroque", Some(140.0));
        let ids: Vec<i64> = exact(&records, &s).iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![4]);
        // Case doesn't matter; accents do (it's then only offered).
        let r = vec![rec(5, "À La Mode", "lucy bedroque", 100.0)];
        assert_eq!(
            exact(&r, &song("à la mode", "Lucy Bedroque", Some(101.0))).len(),
            1
        );
        assert!(exact(&r, &song("a la mode", "Lucy Bedroque", Some(101.0))).is_empty());
        assert_eq!(
            possible(&r, &song("a la mode", "Lucy Bedroque", Some(101.0))).len(),
            1
        );
    }

    #[test]
    fn unknown_length_needs_agreeing_results() {
        let s = song("syxx illusions", "Lucy Bedroque", None);
        let agree = vec![
            rec(1, "syxx illusions", "Lucy Bedroque", 120.0),
            rec(2, "syxx illusions", "Lucy Bedroque", 121.0),
        ];
        assert_eq!(exact(&agree, &s).len(), 2);
        let differ = vec![
            rec(1, "syxx illusions", "Lucy Bedroque", 120.0),
            rec(2, "syxx illusions", "Lucy Bedroque", 200.0),
        ];
        assert!(exact(&differ, &s).is_empty());
    }

    #[test]
    fn close_results_are_only_offered() {
        let s = song("warning 1313", "Lucy Bedroque", Some(140.0));
        let records = vec![
            rec(1, "warning 1313", "Lucy Bedroque", 160.0), // other length
            rec(2, "warning 1313 (slowed)", "Lucy Bedroque", 141.0), // holds the title
            rec(3, "warning 1313", "Someone Else", 140.0),  // other artist
            rec(4, "warning", "Lucy Bedroque", 170.0),      // other song
            rec(5, "warning 1313", "Lucy Bedroque", 140.5), // exact
        ];
        let ids: Vec<i64> = possible(&records, &s).iter().map(|p| p.id).collect();
        assert_eq!(ids, vec![1, 2]);
        assert!(possible(&records, &song("x", "", Some(1.0))).is_empty());
    }

    #[test]
    fn signatures_at_the_bottom_go_too() {
        let v = json!({"lrc": {"lyric": "[00:01.00]first line\n[00:05.00]second\n[00:09.00]翻译：LloydGarcester\n"}});
        assert_eq!(parse_lyric(&v).unwrap().plain, "first line\nsecond");
    }

    #[test]
    fn synced_lyrics_lose_their_credits() {
        let v = json!({"lrc": {"lyric": "[00:00.000] 作词 : Lucy Bedroque\n[00:00.500] 作曲 : m8i\n[00:01.000] Producer : someone\n[00:12.10]first line\n[00:15.20]second line: still words\n[00:18.00]third\n"}});
        let l = parse_lyric(&v).unwrap();
        let s = l.synced.unwrap();
        assert_eq!(s[0].text, "first line");
        assert_eq!(s[1].text, "second line: still words");
        assert_eq!(s.len(), 3);
        assert!(!l.plain.contains("作词"));
    }

    #[test]
    fn word_timed_lyrics_win() {
        let v = json!({
            "lrc": {"lyric": "[00:05.00]under the ground\n[00:09.00]still here\n"},
            "yrc": {"lyric": "{\"t\":0,\"c\":[{\"tx\":\"作词: \"},{\"tx\":\"Small Artist\"}]}\n[5000,3000](5000,400,0)under (5400,300,0)the (5700,1300,0)ground\n[9000,2000](9000,500,0)still (9500,900,0)here\n"}
        });
        let l = parse_lyric(&v).unwrap();
        let s = l.synced.unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].time, 5.0);
        assert_eq!(s[0].text, "under the ground");
        let w = s[0].words.as_ref().unwrap();
        assert_eq!(w.len(), 3);
        assert_eq!(
            (w[0].time, w[0].end, w[0].text.as_str()),
            (5.0, 5.4, "under ")
        );
        assert_eq!((w[2].time, w[2].end), (5.7, 7.0));
        assert_eq!(l.plain, "under the ground\nstill here");
        // NetEase's filler for lyrics not out yet is not lyrics.
        let filler = json!({"lrc": {"lyric": "[00:01.00]Lyrics yet to be released\n[00:02.00]please wait\n"}});
        assert!(parse_lyric(&filler).is_none());
    }

    #[test]
    fn empty_or_plain_answers() {
        assert!(parse_lyric(&json!({"nolyric": true})).is_none());
        assert!(parse_lyric(&json!({"lrc": {"lyric": ""}})).is_none());
        assert!(parse_lyric(&json!({"lrc": {"lyric": "[00:00.00] 作词 : a\n"}})).is_none());
        let p =
            parse_lyric(&json!({"lrc": {"lyric": "Written by: a\nline one\nline two"}})).unwrap();
        assert!(p.synced.is_none());
        assert_eq!(p.plain, "line one\nline two");
    }
}
