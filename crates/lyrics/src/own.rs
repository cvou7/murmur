//! The user's own lyrics: typed, pasted or timed by them, for
//! any song, streaming ones too. Kept apart from the cache, so looking a
//! song up again never touches them, and they win over every site and the
//! song's file unless the user switches to another version.
//!
//! They stay when the song leaves the library: they're the user's work, and
//! a song with a link finds them again by it.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::lrc::{Line, Lyrics};
use crate::store::{Found, Searchable};
use crate::Song;

/// How the source menu names them.
pub const SOURCE: &str = "yours";
/// Their note when they began as a site's or the file's lyrics.
pub const EDITED: &str = "edited";
/// Added in migration 5.
pub const ADD_EDITED: &str = "ALTER TABLE own_lyrics ADD COLUMN edited INTEGER;";
/// Their note when the times were found automatically.
pub const AUTO: &str = "auto";
/// Added in migration 7.
pub const ADD_AUTO: &str = "ALTER TABLE own_lyrics ADD COLUMN auto INTEGER;";
const MAX_LINES: usize = 2000;
const MAX_CHARS: usize = 500;
/// No song is longer than a day.
const MAX_TIME: f64 = 24.0 * 3600.0;

pub const CREATE: &str = "
    CREATE TABLE own_lyrics (
        id         INTEGER PRIMARY KEY,
        track_id   INTEGER UNIQUE REFERENCES tracks (id) ON DELETE SET NULL,
        url        TEXT,
        title      TEXT NOT NULL,
        artist     TEXT,
        duration   REAL,
        -- JSON: [{text, time}], time null while a line isn't timed yet.
        lines      TEXT NOT NULL,
        -- 0 while the user has another version showing.
        shown      INTEGER NOT NULL DEFAULT 1,
        updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    CREATE INDEX own_lyrics_url ON own_lyrics (url);
";

/// A line as the user has it so far. An empty one is a pause when it has a
/// time, and a gap between verses when it doesn't.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OwnLine {
    pub text: String,
    pub time: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Own {
    #[serde(skip)]
    pub id: i64,
    pub lines: Vec<OwnLine>,
    pub shown: bool,
    /// Started from lyrics that were found, not written by the user. `None`
    /// when saved before this was kept.
    #[serde(skip)]
    pub edited: Option<bool>,
    /// The times were found automatically.
    pub auto: bool,
    pub updated_at: String,
}

/// Whether some of these lines are in a version that was found for the song.
pub(crate) fn shares_lines(lines: &[OwnLine], versions: &[&Found]) -> bool {
    let key = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let theirs: HashSet<String> = versions
        .iter()
        .flat_map(|f| f.lyrics.plain.lines().map(key))
        .filter(|l| !l.is_empty())
        .collect();
    lines.iter().any(|l| theirs.contains(&key(&l.text)))
}

impl Own {
    /// Synced once every line with words has its time; plain until then.
    pub fn found(&self, edited: bool) -> Found {
        Found {
            lyrics: lyrics_of(&self.lines, self.auto),
            source: SOURCE.into(),
            note: if self.auto {
                Some(AUTO.into())
            } else {
                edited.then(|| EDITED.into())
            },
        }
    }

    /// Whether saving `lines` over these leaves them timed automatically:
    /// the same words, with lines still to time or no time changed.
    pub fn stays_automatic(&self, lines: &[OwnLine]) -> bool {
        let words = |l: &[OwnLine]| -> Vec<String> {
            l.iter()
                .filter(|l| !l.text.is_empty())
                .map(|l| l.text.clone())
                .collect()
        };
        self.auto
            && words(&self.lines) == words(lines)
            && (lines.iter().any(|l| !l.text.is_empty() && l.time.is_none()) || self.lines == lines)
    }
}

/// The user's own lines follow the song once all of them are timed. Lines
/// timed automatically follow it with gaps: a line without a time is shown in
/// its place and never lit.
fn lyrics_of(lines: &[OwnLine], auto: bool) -> Lyrics {
    if auto && lines.iter().any(|l| l.time.is_some()) {
        let mut last = 0.0;
        let synced = lines
            .iter()
            .filter_map(|l| match l.time {
                Some(t) => {
                    last = t;
                    Some(Line::new(t, l.text.clone()))
                }
                None if l.text.is_empty() => None,
                None => Some(Line {
                    untimed: true,
                    ..Line::new(last, l.text.clone())
                }),
            })
            .collect();
        return Lyrics::from_lines(synced);
    }
    let timed = lines.iter().all(|l| l.text.is_empty() || l.time.is_some());
    if timed {
        Lyrics::from_lines(
            lines
                .iter()
                .filter_map(|l| Some(Line::new(l.time?, l.text.clone())))
                .collect(),
        )
    } else {
        let text: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        Lyrics::from_plain(&text.join("\n"))
    }
}

/// Tidies and checks what the user saved.
pub fn checked(lines: Vec<OwnLine>) -> Result<Vec<OwnLine>, String> {
    if lines.len() > MAX_LINES {
        return Err(format!("that's more than {MAX_LINES} lines"));
    }
    let mut out = Vec::with_capacity(lines.len());
    let mut last = 0.0;
    for l in lines {
        let text = l.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.chars().count() > MAX_CHARS {
            return Err(format!("a line is longer than {MAX_CHARS} letters"));
        }
        if let Some(t) = l.time {
            if !t.is_finite() || !(0.0..MAX_TIME).contains(&t) {
                return Err("a line's time isn't a time in a song".into());
            }
            if t < last {
                return Err("the lines' times aren't in order".into());
            }
            last = t;
        }
        out.push(OwnLine { text, time: l.time });
    }
    if out.iter().all(|l| l.text.is_empty()) {
        return Err("there are no words to save".into());
    }
    Ok(out)
}

fn from_row(r: &Row<'_>) -> rusqlite::Result<Own> {
    let lines: String = r.get(1)?;
    Ok(Own {
        id: r.get(0)?,
        lines: serde_json::from_str(&lines).unwrap_or_default(),
        shown: r.get(2)?,
        updated_at: r.get(3)?,
        edited: r.get(4)?,
        auto: r.get::<_, Option<bool>>(5)?.unwrap_or(false),
    })
}

/// The user's lyrics for a song: by its library entry, or by its link when
/// they were made while it streamed (or before it left the library).
pub(crate) fn get(conn: &Connection, song: &Song) -> rusqlite::Result<Option<Own>> {
    conn.query_row(
        "SELECT id, lines, shown, updated_at, edited, auto FROM own_lyrics
          WHERE track_id = ?1 OR (track_id IS NULL AND url = ?2)
          ORDER BY track_id IS NULL, id DESC LIMIT 1",
        params![song.track_id, song.url],
        from_row,
    )
    .optional()
}

pub(crate) fn put(
    conn: &Connection,
    song: &Song,
    lines: &[OwnLine],
    edited: bool,
    auto: bool,
) -> rusqlite::Result<()> {
    let json = serde_json::to_string(lines).expect("lines serialize");
    let had = get(conn, song)?.map(|o| o.id);
    conn.execute(
        "INSERT INTO own_lyrics (id, track_id, url, title, artist, duration, lines, edited, auto)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (id) DO UPDATE SET
            track_id = ?2, url = ?3, title = ?4, artist = ?5, duration = ?6, lines = ?7, edited = ?8, auto = ?9,
            shown = 1, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
        params![
            had,
            song.track_id,
            song.url,
            song.title,
            song.artist,
            song.duration,
            json,
            edited,
            auto
        ],
    )?;
    Ok(())
}

pub fn remove(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM own_lyrics WHERE id = ?1", [id])?;
    Ok(())
}

pub fn set_shown(conn: &Connection, id: i64, shown: bool) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE own_lyrics SET shown = ?2 WHERE id = ?1",
        params![id, shown],
    )?;
    Ok(())
}

/// The user's lyrics that show, for lyric search. A song that's neither in
/// the library nor has a link can't be played, so it's left out.
pub fn searchable(conn: &Connection) -> rusqlite::Result<Vec<Searchable>> {
    let mut st = conn.prepare(
        "SELECT COALESCE(o.track_id, u.id), COALESCE(t.source_url, o.url),
                COALESCE(t.title, u.title, o.title), COALESCE(t.artist, u.artist, o.artist),
                COALESCE(t.duration, u.duration, o.duration), COALESCE(t.cover_url, u.cover_url), o.lines, o.auto
         FROM own_lyrics o
         LEFT JOIN tracks t ON t.id = o.track_id
         LEFT JOIN tracks u ON o.track_id IS NULL AND u.source_url = o.url
         WHERE o.shown = 1 AND (o.track_id IS NOT NULL OR o.url IS NOT NULL)",
    )?;
    let rows = st.query_map([], |r| {
        let lines: String = r.get(6)?;
        let lines: Vec<OwnLine> = serde_json::from_str(&lines).unwrap_or_default();
        let l = lyrics_of(&lines, r.get::<_, Option<bool>>(7)?.unwrap_or(false));
        Ok(Searchable {
            track_id: r.get(0)?,
            url: r.get(1)?,
            title: r.get(2)?,
            artist: r.get(3)?,
            duration: r.get(4)?,
            cover_url: r.get(5)?,
            source: SOURCE.into(),
            plain: l.plain,
            synced: l
                .synced
                .map(|s| serde_json::to_string(&s).expect("lines serialize")),
        })
    })?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(text: &str, time: Option<f64>) -> OwnLine {
        OwnLine {
            text: text.into(),
            time,
        }
    }

    #[test]
    fn synced_only_once_every_line_with_words_is_timed() {
        let done = lyrics_of(
            &[
                l("one", Some(1.0)),
                l("", None),
                l("two", Some(2.0)),
                l("", Some(4.0)),
            ],
            false,
        );
        assert_eq!(done.plain, "one\ntwo");
        assert_eq!(done.synced.unwrap().len(), 3, "a timed pause is kept");
        let half = [l("one", Some(1.0)), l("", None), l("two", None)];
        let draft = lyrics_of(&half, false);
        assert!(draft.synced.is_none());
        assert_eq!(draft.plain, "one\n\ntwo");
        let gaps = lyrics_of(&half, true).synced.unwrap();
        assert_eq!(gaps.len(), 2);
        assert!(gaps[1].untimed && gaps[1].time == 1.0);
    }

    #[test]
    fn bad_lines_are_refused() {
        assert!(checked(vec![l("  ", None), l("", Some(1.0))]).is_err());
        assert!(checked(vec![l("b", Some(2.0)), l("a", Some(1.0))]).is_err());
        assert!(checked(vec![l("a", Some(-1.0))]).is_err());
        assert!(checked(vec![l(&"a".repeat(501), None)]).is_err());
        assert!(checked(vec![l("a", None); 2001]).is_err());
        let ok = checked(vec![
            l(" a   b ", Some(1.0)),
            l("c", None),
            l("d", Some(1.0)),
        ])
        .unwrap();
        assert_eq!(ok[0].text, "a b");
    }
}
