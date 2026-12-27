//! What's wrong with the songs' details, read from the database alone: no
//! site is asked and nothing is guessed. Each problem is plain: something is
//! missing, vague, or the song's own source changed.

use std::collections::HashMap;

use murmur_core::names::{artist_keys, compact, fold, split_dash, strip_video_words, ARTIST_JOIN};
use murmur_core::{track_sources, tracks};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::candidate::Current;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The source doesn't have the song any more, and there's no file.
    Gone,
    /// The source calls the song something else than it did.
    Changed,
    /// "Someone - Song" under another name: whoever uploaded it.
    Reupload,
    /// No artist.
    Artist,
    /// No album.
    Album,
    /// No release date, or only a year or a month.
    Date,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub kind: Kind,
    /// What it's about now (the vague date, the site's new title): when this
    /// is different later, a problem the user dismissed counts again.
    pub detail: String,
}

/// A song with at least one problem.
#[derive(Debug, Clone)]
pub struct Troubled {
    pub track: tracks::Track,
    pub current: Current,
    pub open: Vec<Problem>,
    pub dismissed: Vec<Problem>,
    /// The artist and title a reupload's own title names.
    pub named: Option<(String, String)>,
}

/// Words after a dash that name a version of the song, not a song by
/// someone else ("Intro - Remix", "Song - Slowed + Reverb").
const VERSION_WORDS: &[&str] = &[
    "remix",
    "mix",
    "edit",
    "live",
    "slowed",
    "sped",
    "nightcore",
    "reverb",
    "instrumental",
    "acapella",
    "acoustic",
    "demo",
    "version",
    "remaster",
    "remastered",
    "bonus",
    "interlude",
    "intro",
    "outro",
    "part",
    "pt",
    "vol",
    "single",
    "ep",
    "cover",
    "bootleg",
    "flip",
    "snippet",
    "og",
    "extended",
    "radio",
];

/// Words that only credit someone. After a dash they say nothing about the
/// title unless they come first ("Song - prod. X").
const CREDIT_WORDS: &[&str] = &["feat", "ft", "prod"];

/// The artists the library knows for sure: on songs with an album, or from
/// the user's own files. Tells "Artist - Song" from "Song - Artist".
#[derive(Debug, Default)]
pub struct Artists(HashMap<String, String>);

impl Artists {
    pub fn new(lines: impl IntoIterator<Item = String>) -> Artists {
        let mut out = HashMap::new();
        for line in lines {
            for a in line.split(ARTIST_JOIN).map(str::trim) {
                let k = compact(a);
                if !k.is_empty() {
                    out.entry(k).or_insert_with(|| a.to_string());
                }
            }
        }
        Artists(out)
    }

    fn read(conn: &Connection) -> rusqlite::Result<Artists> {
        let mut st = conn.prepare(
            "SELECT artist FROM tracks
              WHERE artist IS NOT NULL AND (source = 'local' OR trim(coalesce(album, '')) <> '')
              GROUP BY artist ORDER BY COUNT(*) DESC, artist",
        )?;
        let lines = st.query_map([], |r| r.get::<_, String>(0))?;
        Ok(Artists::new(lines.collect::<rusqlite::Result<Vec<_>>>()?))
    }

    /// The artists a text names, as the library spells them, when it's a
    /// known artist or a list with one: a slash or comma never joins two
    /// names into one artist's; "&" and "x" do ("Simon & Garfunkel"), so
    /// there every part has to be known.
    fn named(&self, text: &str) -> Option<String> {
        if let Some(a) = self.0.get(&compact(text)) {
            return Some(a.clone());
        }
        let parts = |seps: &[&str]| -> Vec<(String, bool)> {
            let mut s = text.to_string();
            for x in seps {
                s = s.replace(x, "\u{1}");
            }
            s.split('\u{1}')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(|p| match self.0.get(&compact(p)) {
                    Some(a) => (a.clone(), true),
                    None => (p.to_string(), false),
                })
                .collect()
        };
        let join = |v: Vec<(String, bool)>| {
            let all: Vec<String> = v.into_iter().map(|(a, _)| a).collect();
            Some(all.join(ARTIST_JOIN))
        };
        let list = parts(&["/", ", "]);
        if list.len() > 1 && list.iter().any(|(_, known)| *known) {
            return join(list);
        }
        let list = parts(&["/", ", ", " & ", " x ", " X ", " × "]);
        if list.len() > 1 && list.iter().all(|(_, known)| *known) {
            return join(list);
        }
        None
    }
}

/// The artist and title an upload's own title names, when that artist isn't
/// the one the song is under. Only for songs from the sites: in a file's
/// tag, a dash is part of the title. A song its site has on an album is the
/// artist's own, and a dash there is part of the title too, often with its
/// translation ("蜃気楼 - Mirage").
pub fn reupload(
    source: &str,
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
    known: &Artists,
) -> Option<(String, String)> {
    if !matches!(source, "youtube" | "soundcloud") || album.is_some_and(|a| !a.trim().is_empty()) {
        return None;
    }
    let (left, right) = split_dash(&strip_video_words(title))?;
    // "【Singer】Song - …", "[Eng sub] …": not laid out as artist and song.
    if left.starts_with(['[', '(']) || left.contains(['【', '「', '『', '《']) {
        return None;
    }
    // Without what's in brackets ("bleood (Official Video)").
    let outside = |s: &str| {
        s.split(['(', '[', '【'])
            .next()
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let (l, r) = (outside(&left), outside(&right));
    let mine = artist.map(artist_keys).unwrap_or_default();
    let is_mine = |s: &str| artist_keys(s).iter().any(|k| mine.contains(k));
    if artist_keys(&left).is_empty() || mine.is_empty() || is_mine(&left) || is_mine(&r) {
        return None;
    }
    if let Some(a) = known.named(&left) {
        return (!fold(&r).is_empty()).then_some((a, right));
    }
    // The other way around: "Song - Artist".
    if let Some(a) = known.named(&r) {
        return Some((a, left));
    }
    let words = |s: &str| -> Vec<String> { fold(s).split(' ').map(str::to_string).collect() };
    let version = |w: &String| VERSION_WORDS.contains(&w.as_str());
    let credit = |w: &String| CREDIT_WORDS.contains(&w.as_str());
    let right_words = words(&r);
    // A version named outside brackets is about this song; "(Remix)" in
    // brackets after a whole title isn't.
    let track_number = left.chars().all(|c| c.is_ascii_digit() || c == '.');
    if right_words.iter().any(version)
        || right_words.first().is_some_and(credit)
        || words(&left).iter().any(|w| version(w) || credit(w))
        || fold(&l).is_empty()
        || fold(&r).is_empty()
        || track_number
    {
        return None;
    }
    Some((left, right))
}

/// An uploader's note of the year at the end of a title ("Song (2023)")
/// isn't part of the song's name, for looking it up.
pub fn without_year(title: &str) -> &str {
    let t = title.trim_end();
    let year = |s: &str| {
        s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit()) && matches!(&s[..2], "19" | "20")
    };
    let cut = t
        .strip_suffix(')')
        .and_then(|x| x.rsplit_once('('))
        .or_else(|| t.strip_suffix(']').and_then(|x| x.rsplit_once('[')))
        .filter(|(rest, y)| year(y.trim()) && !rest.trim().is_empty());
    cut.map_or(t, |(rest, _)| rest.trim_end())
}

fn problems_of(
    t: &tracks::Track,
    released: Option<&str>,
    known: Option<&track_sources::Known>,
    on_no_release: bool,
    named: bool,
) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut add = |kind, detail: String| out.push(Problem { kind, detail });
    if t.source_gone {
        add(Kind::Gone, String::new());
    }
    if let Some(k) = known.filter(|k| k.gone_since.is_none() && k.new_title.is_some()) {
        add(
            Kind::Changed,
            [&k.new_title, &k.new_author]
                .map(|x| x.clone().unwrap_or_default())
                .join(" · "),
        );
    }
    let empty = |s: &Option<String>| s.as_deref().is_none_or(|s| s.trim().is_empty());
    if named {
        add(Kind::Reupload, t.title.clone());
    }
    if empty(&t.artist) {
        add(Kind::Artist, String::new());
    }
    // A SoundCloud upload its site puts on no release is a loose single:
    // there's no album to miss.
    if empty(&t.album) && !(t.source == "soundcloud" && on_no_release) {
        add(Kind::Album, String::new());
    }
    if released.is_none_or(|d| d.len() < 10) {
        add(Kind::Date, released.unwrap_or_default().to_string());
    }
    out
}

type Dismissed = HashMap<Kind, String>;

fn dismissed(conn: &Connection) -> rusqlite::Result<HashMap<i64, Dismissed>> {
    let mut st = conn.prepare("SELECT track_id, kinds FROM metadata_dismissed")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = HashMap::new();
    for row in rows {
        let (id, kinds) = row?;
        out.insert(id, serde_json::from_str(&kinds).unwrap_or_default());
    }
    Ok(out)
}

fn save_dismissed(conn: &Connection, id: i64, kinds: &Dismissed) -> rusqlite::Result<()> {
    if kinds.is_empty() {
        conn.execute("DELETE FROM metadata_dismissed WHERE track_id = ?1", [id])?;
    } else {
        conn.execute(
            "INSERT OR REPLACE INTO metadata_dismissed (track_id, kinds) VALUES (?1, ?2)",
            params![id, serde_json::to_string(kinds).expect("json")],
        )?;
    }
    Ok(())
}

/// Every song with a problem, newest first. `only` reads just one song.
fn read(conn: &Connection, only: Option<i64>) -> rusqlite::Result<Vec<Troubled>> {
    let songs = match only {
        Some(id) => tracks::get(conn, id)?.into_iter().collect(),
        None => tracks::list(conn, u32::MAX)?,
    };
    let mut dates = tracks::release_dates(conn)?;
    let said_fine = dismissed(conn)?;
    let ids = |sql: &str| -> rusqlite::Result<std::collections::HashSet<i64>> {
        let mut st = conn.prepare(sql)?;
        let rows = st.query_map([], |r| r.get(0))?;
        rows.collect()
    };
    let no_release = ids("SELECT track_id FROM track_releases WHERE release_id IS NULL")?;
    let changed = ids("SELECT track_id FROM track_sources WHERE new_title IS NOT NULL")?;
    let artists = Artists::read(conn)?;
    let mut out = Vec::new();
    for t in songs {
        if t.source == tracks::UNAVAILABLE {
            continue;
        }
        let released = dates.remove(&t.id);
        let known = if changed.contains(&t.id) {
            track_sources::get(conn, t.id)?
        } else {
            None
        };
        let named = reupload(
            &t.source,
            &t.title,
            t.artist.as_deref(),
            t.album.as_deref(),
            &artists,
        );
        let found = problems_of(
            &t,
            released.as_deref(),
            known.as_ref(),
            no_release.contains(&t.id),
            named.is_some(),
        );
        if found.is_empty() {
            continue;
        }
        let fine = said_fine.get(&t.id);
        let (dismissed, open) = found
            .into_iter()
            .partition(|p| fine.is_some_and(|f| f.get(&p.kind) == Some(&p.detail)));
        out.push(Troubled {
            current: Current {
                title: t.title.clone(),
                artist: t.artist.clone(),
                album: t.album.clone().filter(|a| !a.trim().is_empty()),
                kind: t.release_kind.clone(),
                released,
                duration: t.duration,
                // Filled in where a cover is offered.
                chosen_cover: None,
            },
            track: t,
            open,
            dismissed,
            named,
        });
    }
    Ok(out)
}

pub fn find(conn: &Connection) -> rusqlite::Result<Vec<Troubled>> {
    read(conn, None)
}

pub fn of(conn: &Connection, track_id: i64) -> rusqlite::Result<Option<Troubled>> {
    Ok(read(conn, Some(track_id))?.pop())
}

/// "It's fine as it is": these problems of the song aren't shown again
/// until they're about something else.
pub fn dismiss(conn: &Connection, track_id: i64, kinds: &[Kind]) -> rusqlite::Result<bool> {
    let Some(t) = of(conn, track_id)? else {
        return Ok(false);
    };
    let mut now = dismissed(conn)?.remove(&track_id).unwrap_or_default();
    let mut any = false;
    for p in t.open.iter().filter(|p| kinds.contains(&p.kind)) {
        now.insert(p.kind, p.detail.clone());
        any = true;
    }
    if any {
        save_dismissed(conn, track_id, &now)?;
    }
    Ok(any)
}

/// Shows dismissed problems of the song again.
pub fn show_again(conn: &Connection, track_id: i64, kinds: &[Kind]) -> rusqlite::Result<()> {
    let Some(mut now) = dismissed(conn)?.remove(&track_id) else {
        return Ok(());
    };
    now.retain(|k, _| !kinds.contains(k));
    save_dismissed(conn, track_id, &now)
}

/// When the source was seen to be gone, and why.
pub fn gone_since(
    conn: &Connection,
    track_id: i64,
) -> rusqlite::Result<Option<(String, Option<String>)>> {
    conn.query_row(
        "SELECT gone_since, gone_note FROM track_sources
          WHERE track_id = ?1 AND gone_since IS NOT NULL",
        [track_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reupload_names_another_artist_in_its_title() {
        let none = Artists::default();
        let r = |t: &str, a: &str| reupload("youtube", t, Some(a), None, &none);
        assert_eq!(
            r("bleood - pain (Official Audio)", "sad songs archive"),
            Some(("bleood".into(), "pain".into()))
        );
        assert_eq!(r("bleood - pain", "bleood"), None, "its own artist");
        assert_eq!(r("bleood - pain", "bleood - Topic"), None);
        assert_eq!(r("bleood x m4ri - pain", "m4ri"), None, "one in common");
        assert_eq!(r("pain - slowed + reverb", "bleood"), None, "a version");
        assert_eq!(r("Interlude - pain", "bleood"), None);
        assert_eq!(r("03 - pain", "bleood"), None, "a track number");
        assert_eq!(r("pain", "bleood"), None);
        assert_eq!(
            r("bleood - pain (m4ri remix)", "archive"),
            Some(("bleood".into(), "pain (m4ri remix)".into()))
        );
        assert_eq!(
            reupload(
                "local",
                "Symphony 5 - Allegro",
                Some("Karajan"),
                None,
                &none
            ),
            None,
            "a file's title is what it is"
        );
        assert_eq!(
            reupload(
                "youtube",
                "蜃気楼 - Mirage",
                Some("Minuano"),
                Some("Butterfly Dream"),
                &none
            ),
            None,
            "a title with its translation, on the artist's own album"
        );
        for t in [
            "【巡音ルカ】Leia - Remind【オリジナル】",
            "[60fps Luka→Rin→Miku] Tricolore Airline - 巡音ルカ 鏡音リン",
        ] {
            assert_eq!(r(t, "archive"), None, "{t}");
        }
        assert_eq!(r("pain - bleood", "bleood"), None, "its own artist, last");
    }

    #[test]
    fn artists_in_the_library_tell_which_side_is_the_artist() {
        let known = Artists::new(["bleood".into(), "Lucy Bedroque, m4ri".into()]);
        let r = |t: &str| reupload("youtube", t, Some("archive"), None, &known);
        let is = |t: &str, a: &str, s: &str| assert_eq!(r(t), Some((a.into(), s.into())), "{t}");
        is(
            "808s from the slums - bleood",
            "bleood",
            "808s from the slums",
        );
        is(
            "Bleood - i swear prod zatru",
            "bleood",
            "i swear prod zatru",
        );
        is("bleood - live forever", "bleood", "live forever");
        is(
            "syxxru/lucy bedroque - haraka (2023)",
            "syxxru, Lucy Bedroque",
            "haraka (2023)",
        );
        is("bleood & m4ri - pain", "bleood, m4ri", "pain");
        // One of them could be a name of its own.
        is("bleood & someone - pain", "bleood & someone", "pain");
        // Nobody known: as uploads usually have it.
        is("zatru - a song prod x", "zatru", "a song prod x");
        assert_eq!(r("a song - prod zatru"), None);
    }

    #[test]
    fn an_uploaders_year_is_not_part_of_the_name() {
        for (t, out) in [
            ("haraka (2023)", "haraka"),
            ("haraka [1999]", "haraka"),
            ("haraka (v1) (2022)", "haraka (v1)"),
            ("haraka (3023)", "haraka (3023)"),
            ("1999", "1999"),
            ("(2020)", "(2020)"),
        ] {
            assert_eq!(without_year(t), out);
        }
    }
}
