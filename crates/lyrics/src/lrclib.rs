//! LRCLIB (lrclib.net): an open database of synced and plain lyrics. No key,
//! no sign-in. Only a result that is the same song by Murmur's exact rule is
//! used.

use std::time::{Duration, Instant};

use murmur_core::names::{self, MatchKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::lrc::Lyrics;
use crate::search_name::Name;

pub const DEFAULT_BASE: &str = "https://lrclib.net";
pub const USER_AGENT: &str = concat!(
    "Murmur/",
    env!("CARGO_PKG_VERSION"),
    " (personal music player)"
);
const TIMEOUT: Duration = Duration::from_secs(15);
/// A challenge runs out after five minutes: give up before that.
const SOLVE_FOR: Duration = Duration::from_secs(240);

/// Lyrics to publish, as LRCLIB takes them.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Upload {
    pub track_name: String,
    pub artist_name: String,
    pub album_name: String,
    /// Whole seconds.
    pub duration: f64,
    pub plain_lyrics: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synced_lyrics: Option<String>,
}

/// LRCLIB asks for a little work before each upload, instead of an account:
/// a number that, hashed after `prefix`, comes out no higher than `target`.
fn solve(prefix: &str, target: &[u8], limit: Duration) -> Option<u64> {
    let from = Instant::now();
    let mut base = Sha256::new();
    base.update(prefix.as_bytes());
    for nonce in 0u64.. {
        let mut hash = base.clone();
        hash.update(nonce.to_string().as_bytes());
        if hash.finalize().as_slice() <= target {
            return Some(nonce);
        }
        if nonce % 100_000 == 0 && from.elapsed() > limit {
            break;
        }
    }
    None
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// One LRCLIB entry, as its search answers.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub track_name: String,
    #[serde(default)]
    pub artist_name: String,
    #[serde(default)]
    pub album_name: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub instrumental: bool,
    #[serde(default)]
    pub plain_lyrics: Option<String>,
    #[serde(default)]
    pub synced_lyrics: Option<String>,
}

impl Record {
    pub(crate) fn lyrics(&self) -> Option<Lyrics> {
        if self.instrumental {
            return Some(Lyrics {
                instrumental: true,
                ..Default::default()
            });
        }
        if let Some(s) = self.synced_lyrics.as_deref() {
            let l = Lyrics::from_text(s);
            if l.synced.is_some() {
                return Some(l);
            }
        }
        self.plain_lyrics
            .as_deref()
            .map(Lyrics::from_plain)
            .filter(|l| !l.is_empty())
    }
}

/// The song being looked up.
#[derive(Debug, Clone)]
pub struct Song {
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
}

impl Song {
    pub fn key(&self) -> MatchKey {
        MatchKey::new(&self.title, self.artist.as_deref(), self.duration)
    }
}

/// The same song, also when a site files a Japanese one under the artist's
/// Japanese name and we have the romanized one (意識のないクランケ,
/// "Ishikinonaikranke"): then a long enough Japanese title, the same to the
/// letter, and a length within 2 seconds say it.
pub fn same_song(key: &MatchKey, other: &MatchKey) -> bool {
    if key.same_song(other) {
        return true;
    }
    let japanese = |c: char| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}');
    let latin = |a: &[String]| !a.is_empty() && a.iter().all(|a| a.is_ascii());
    let other_script = |a: &[String]| !a.is_empty() && !a.iter().any(|a| a.is_ascii());
    let (a, b) = (&key.artists, &other.artists);
    key.title == other.title
        && key.title.chars().count() >= 5
        && key.title.chars().any(japanese)
        && ((latin(a) && other_script(b)) || (other_script(a) && latin(b)))
        && key
            .duration
            .zip(other.duration)
            .is_some_and(|(x, y)| (x - y).abs() <= 2.0)
}

/// The best entry for the song among `records`: only entries that are the
/// same song count. Synced beats plain, then the closest length. When the
/// song's length isn't known, an entry is only used when every matching
/// entry agrees on the length (so it can't be a different recording).
pub fn pick(records: &[Record], song: &Song) -> Option<Lyrics> {
    let key = song.key();
    let mut fits: Vec<&Record> = records
        .iter()
        .filter(|r| {
            let other = MatchKey::new(&r.track_name, Some(&r.artist_name), r.duration);
            // Both sides need an artist: LRCLIB always has one.
            !key.artists.is_empty() && same_song(&key, &other)
        })
        .filter(|r| r.lyrics().is_some())
        .collect();
    // An entry with words beats one marked instrumental.
    if fits.iter().any(|r| !r.instrumental) {
        fits.retain(|r| !r.instrumental);
    }
    if fits.is_empty() {
        return None;
    }
    if key.duration.is_none() {
        let first = fits[0].duration?;
        if fits.iter().any(|r| {
            r.duration
                .is_none_or(|d| (d - first).abs() > names::LENGTH_TOLERANCE)
        }) {
            return None;
        }
    }
    let off = |r: &Record| match (key.duration, r.duration) {
        (Some(a), Some(b)) => (a - b).abs(),
        _ => 0.0,
    };
    fits.sort_by(|a, b| {
        let sa = a
            .lyrics()
            .is_some_and(|l| l.synced.is_some() || l.instrumental);
        let sb = b
            .lyrics()
            .is_some_and(|l| l.synced.is_some() || l.instrumental);
        sb.cmp(&sa).then(off(a).total_cmp(&off(b)))
    });
    fits[0].lyrics()
}

/// The words to search LRCLIB with: the title without video words or
/// "feat." parts, and the first artist.
fn query(song: &Song) -> (String, Option<String>) {
    let mut title = names::strip_video_words(&song.title);
    if let Some((left, right)) = names::split_dash(&title) {
        if song
            .artist
            .as_deref()
            .is_some_and(|a| names::artist_keys(a).contains(&names::compact(&left)))
        {
            title = right;
        }
    }
    let title = match title.to_lowercase().find(" feat") {
        Some(i) => title[..i].trim().to_string(),
        None => title,
    };
    let title = match title.find(" (") {
        Some(i) if i > 0 => title[..i].trim().to_string(),
        _ => title,
    };
    let artist = song.artist.as_deref().and_then(|a| {
        a.split([',', ';', '&'])
            .map(str::trim)
            .find(|s| !s.is_empty())
            .map(str::to_string)
    });
    (title, artist)
}

/// The artists as LRCLIB mostly writes several: "a, b".
fn every_artist(song: &Song) -> Option<String> {
    let all: Vec<&str> = song
        .artist
        .as_deref()?
        .split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    Some(all.join(", "))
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

    async fn search(&self, params: &[(&str, &str)]) -> anyhow::Result<Vec<Record>> {
        let res = self
            .http
            .get(format!("{}/api/search", self.base))
            .query(params)
            .send()
            .await?;
        if !res.status().is_success() {
            anyhow::bail!("LRCLIB answered {}", res.status());
        }
        Ok(res.json().await?)
    }

    /// Everything LRCLIB has that might be the song, for the user to pick
    /// from: by title and artist, by title alone, and by any words.
    pub async fn every_match(&self, song: &Song) -> anyhow::Result<Vec<Record>> {
        let (title, artist) = query(song);
        if title.is_empty() {
            return Ok(Vec::new());
        }
        let mut all = Vec::new();
        if let Some(a) = &artist {
            all = self
                .search(&[("track_name", title.as_str()), ("artist_name", a.as_str())])
                .await?;
            if let Some(every) = every_artist(song).filter(|every| every != a) {
                let by = [("track_name", title.as_str()), ("artist_name", &every)];
                all.extend(self.search(&by).await?);
            }
        }
        all.extend(self.search(&[("track_name", title.as_str())]).await?);
        let words = format!("{} {title}", artist.unwrap_or_default());
        // A looser search: the others already answered if this one doesn't.
        all.extend(
            self.search(&[("q", words.trim())])
                .await
                .unwrap_or_default(),
        );
        let mut seen = std::collections::HashSet::new();
        all.retain(|r| seen.insert(r.id));
        Ok(all)
    }

    /// One entry by its id; `None` when it's gone.
    pub async fn by_id(&self, id: i64) -> anyhow::Result<Option<Record>> {
        let res = self
            .http
            .get(format!("{}/api/get/{id}", self.base))
            .send()
            .await?;
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !res.status().is_success() {
            anyhow::bail!("LRCLIB answered {}", res.status());
        }
        Ok(Some(res.json().await?))
    }

    /// Publishes lyrics, for everyone who uses LRCLIB.
    pub async fn publish(&self, upload: &Upload) -> anyhow::Result<()> {
        #[derive(Deserialize)]
        struct Challenge {
            prefix: String,
            target: String,
        }
        let res = self
            .http
            .post(format!("{}/api/request-challenge", self.base))
            .send()
            .await?;
        if !res.status().is_success() {
            anyhow::bail!("LRCLIB answered {}", res.status());
        }
        let c: Challenge = res.json().await?;
        let target = from_hex(&c.target).ok_or_else(|| anyhow::anyhow!("odd challenge"))?;
        let prefix = c.prefix.clone();
        let nonce = tokio::task::spawn_blocking(move || solve(&prefix, &target, SOLVE_FOR))
            .await?
            .ok_or_else(|| anyhow::anyhow!("LRCLIB's upload check took too long"))?;
        let res = self
            .http
            .post(format!("{}/api/publish", self.base))
            .header("X-Publish-Token", format!("{}:{nonce}", c.prefix))
            .json(upload)
            .send()
            .await?;
        if !res.status().is_success() {
            anyhow::bail!("LRCLIB answered {}", res.status());
        }
        Ok(())
    }

    /// The song's lyrics on LRCLIB, if an entry is surely the same song, and
    /// every entry seen on the way. At most three searches: by title and first
    /// artist, by title and every artist, then by title alone.
    pub async fn find(&self, song: &Song) -> anyhow::Result<(Option<Lyrics>, Vec<Record>)> {
        self.find_by(song, |all| pick(all, song)).await
    }

    /// The same searches for a song as it may be filed, whatever its length.
    pub async fn find_as(&self, name: &Name) -> anyhow::Result<Option<Lyrics>> {
        let synced = |all: &[Record]| pick_as(all, name).filter(|l| l.synced.is_some());
        let (found, all) = self.find_by(&name.song, synced).await?;
        Ok(found.or_else(|| pick_as(&all, name)))
    }

    async fn find_by(
        &self,
        song: &Song,
        pick: impl Fn(&[Record]) -> Option<Lyrics>,
    ) -> anyhow::Result<(Option<Lyrics>, Vec<Record>)> {
        let (title, artist) = query(song);
        let mut all = Vec::new();
        if title.is_empty() {
            return Ok((None, all));
        }
        let mut searches = Vec::new();
        if let Some(a) = artist {
            // LRCLIB doesn't find "xaev" in "xaev, alyx trick", and a common
            // title alone can crowd the song out: ask with every artist too.
            let every = every_artist(song).filter(|every| *every != a);
            searches.push(Some(a));
            searches.extend(every.map(Some));
        }
        searches.push(None);
        for by in searches {
            let mut params = vec![("track_name", title.as_str())];
            params.extend(by.as_deref().map(|a| ("artist_name", a)));
            let got = self.search(&params).await?;
            let found = pick(&got);
            all.extend(got);
            if found.is_some() {
                return Ok((found, all));
            }
        }
        Ok((None, all))
    }
}

/// The best entry under this name: synced beats plain, then the closest
/// length. A mark of "instrumental" isn't taken from a length that differs.
pub fn pick_as(records: &[Record], name: &Name) -> Option<Lyrics> {
    records
        .iter()
        .filter(|r| !r.instrumental)
        .filter(|r| {
            name.fits(
                &r.track_name,
                &r.artist_name,
                r.album_name.as_deref(),
                r.duration,
            )
        })
        .filter_map(|r| Some((r.lyrics()?, r)))
        .min_by(|(a, x), (b, y)| {
            let plain = |l: &Lyrics| l.synced.is_none();
            let off = |r: &Record| name.off(r.duration);
            plain(a).cmp(&plain(b)).then(off(x).total_cmp(&off(y)))
        })
        .map(|(l, r)| {
            tracing::debug!(title = %r.track_name, artist = %r.artist_name, length = r.duration, "LRCLIB has it by this name");
            l
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(title: &str, artist: &str, d: f64, synced: Option<&str>, plain: Option<&str>) -> Record {
        Record {
            id: 1,
            track_name: title.into(),
            artist_name: artist.into(),
            album_name: None,
            duration: Some(d),
            instrumental: false,
            plain_lyrics: plain.map(str::to_string),
            synced_lyrics: synced.map(str::to_string),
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
    fn a_japanese_artist_name_is_the_romanized_one() {
        let rs = vec![rec(
            "大深海の宛名",
            "意識のないクランケ",
            271.0,
            None,
            Some("words"),
        )];
        let ours = |title: &str, d| song(title, "ishikinonaikranke", d);
        assert!(pick(&rs, &ours("大深海の宛名", Some(271.2))).is_some());
        // Not on another length, no length, or a short title.
        assert!(pick(&rs, &ours("大深海の宛名", Some(280.0))).is_none());
        assert!(pick(&rs, &ours("大深海の宛名", None)).is_none());
        let short = vec![rec(
            "宛名",
            "意識のないクランケ",
            271.0,
            None,
            Some("words"),
        )];
        assert!(pick(&short, &ours("宛名", Some(271.0))).is_none());
    }

    #[test]
    fn only_the_same_song_is_used() {
        let rs = vec![
            rec(
                "Other Song",
                "Lucy Bedroque",
                150.0,
                Some("[00:01.00]x\n[00:02.00]y"),
                None,
            ),
            rec(
                "i am impossible",
                "Someone Else",
                150.0,
                Some("[00:01.00]x\n[00:02.00]y"),
                None,
            ),
            rec(
                "i am impossible",
                "Lucy Bedroque",
                190.0,
                Some("[00:01.00]x\n[00:02.00]y"),
                None,
            ),
        ];
        assert_eq!(
            pick(&rs, &song("i am impossible", "Lucy Bedroque", Some(150.0))),
            None
        );
    }

    #[test]
    fn synced_beats_plain_then_closest_length() {
        let rs = vec![
            rec("Song", "A", 200.0, None, Some("plain words")),
            rec("Song", "A", 202.5, Some("[00:01.00]far\n[00:02.00]x"), None),
            rec(
                "song (feat. B)",
                "A, B",
                200.5,
                Some("[00:01.00]near\n[00:02.00]x"),
                None,
            ),
        ];
        let l = pick(&rs, &song("Song", "A", Some(200.0))).unwrap();
        assert_eq!(l.synced.unwrap()[0].text, "near");
    }

    #[test]
    fn another_length_is_used_under_the_songs_name() {
        let name = &crate::search_name::readings(&song("Song prod x", "A", Some(130.0)))[0];
        let timed = |w: &str| format!("[00:01.00]{w}\n[00:02.00]x");
        let mut marked = rec("Song", "A", 130.0, None, None);
        marked.instrumental = true;
        let rs = vec![
            marked,
            rec("Song", "A", 130.0, None, Some("plain")),
            rec("Song", "A", 30.0, Some(&timed("far")), None),
            rec("song", "a", 112.0, Some(&timed("near")), None),
            rec("Song (Slowed)", "A", 130.0, Some(&timed("slowed")), None),
        ];
        let l = pick_as(&rs, name).unwrap();
        assert_eq!(l.synced.unwrap()[0].text, "near");
        // Plain ones only when nothing is timed.
        assert_eq!(pick_as(&rs[..2], name).unwrap().plain, "plain");
        assert_eq!(pick_as(&rs[..1], name), None);
    }

    #[test]
    fn unknown_length_needs_agreeing_entries() {
        let rs = vec![
            rec("Song", "A", 200.0, None, Some("one")),
            rec("Song", "A", 260.0, None, Some("two")),
        ];
        assert_eq!(pick(&rs, &song("Song", "A", None)), None);
        assert!(pick(&rs[..1], &song("Song", "A", None)).is_some());
    }

    #[test]
    fn instrumental_counts() {
        let mut r = rec("Beat", "A", 100.0, None, None);
        r.instrumental = true;
        assert!(
            pick(&[r], &song("Beat", "A", Some(100.0)))
                .unwrap()
                .instrumental
        );
    }

    #[test]
    fn the_upload_check_is_solved() {
        let mut target = [0xffu8; 32];
        target[0] = 0;
        let n = solve("abc", &target, Duration::from_secs(30)).unwrap();
        assert_eq!(Sha256::digest(format!("abc{n}"))[0], 0);
        assert_eq!(from_hex(&"0f".repeat(32)), Some(vec![15; 32]));
        assert_eq!(from_hex("0f"), None);
    }

    #[test]
    fn query_drops_video_words_and_features() {
        let (t, a) = query(&song("A - Song (feat. B) [Official Video]", "A, B", None));
        assert_eq!(t, "Song");
        assert_eq!(a.as_deref(), Some("A"));
    }
}
