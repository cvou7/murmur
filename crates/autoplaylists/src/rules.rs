//! Rules and how they're worked out.
//!
//! A [`Spec`] is what's saved: rules, all/any, sort and limit. Working it
//! out loads the library once, plus only the extra data the rules ask for
//! (ratings, play counts, playlist membership), and filters in memory. The
//! library is a few thousand songs, so this is quick and easy to test.

use std::cmp::Ordering;
use std::collections::HashMap;

use murmur_core::artist_order::{ArtistOrderSlot, Place};
use murmur_core::tracks::{self, Track};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Most songs one auto playlist shows.
pub const MAX_LIMIT: u32 = 5000;
/// Most rules in one auto playlist, counting those inside groups.
pub const MAX_RULES: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Title,
    Artist,
    Album,
    Producer,
    Year,
    Rating,
    Plays,
    Length,
    Added,
    Source,
    Stored,
    Playlists,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Contains,
    NotContains,
    Is,
    IsNot,
    StartsWith,
    /// No value (text empty, number unknown).
    Empty,
    NotEmpty,
    Gt,
    Lt,
    Ge,
    Le,
    Between,
    InLast,
    NotInLast,
    Before,
    After,
}

/// Where the playlists rule counts: all playlists, one, or a folder with
/// everything inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "id")]
pub enum Scope {
    Any,
    Playlist(i64),
    Folder(i64),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub field: Field,
    pub op: Op,
    #[serde(default)]
    pub value: Option<Value>,
    #[serde(default)]
    pub value2: Option<Value>,
    #[serde(default)]
    pub scope: Option<Scope>,
}

/// Rules matched together inside the outer set, with their own all/any, so
/// one list can say "this and (that or the other)".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub match_all: bool,
    pub rules: Vec<Rule>,
}

/// One line of the outer set: a rule, or a group of them. A rule reads as
/// it always has, so lists saved before groups still load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Node {
    Rule(Rule),
    Group(Group),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    Title,
    Artist,
    Album,
    Released,
    Added,
    Length,
    Rating,
    Plays,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    /// True: every rule and group must match. False: any one is enough.
    pub match_all: bool,
    pub rules: Vec<Node>,
    pub sort: SortKey,
    #[serde(default)]
    pub descending: bool,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, PartialEq)]
pub enum Error {
    /// The rules don't make sense (message says which).
    Invalid(String),
    NotFound(String),
    /// A rule needs another module that is off.
    Unavailable(String),
    Db(String),
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Db(e.to_string())
    }
}

type Result<T> = std::result::Result<T, Error>;

fn invalid<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(msg.into()))
}

/// Lowercase words with accents dropped ("Réunion" → "reunion"), so a rule
/// typed without them still finds the song.
fn fold(s: &str) -> String {
    const GROUPS: [(&str, &str); 17] = [
        ("àáâãäåāăą", "a"),
        ("çćč", "c"),
        ("ďđ", "d"),
        ("èéêëēėęě", "e"),
        ("ğ", "g"),
        ("ìíîïīį", "i"),
        ("ł", "l"),
        ("ñńň", "n"),
        ("òóôõöøōő", "o"),
        ("ř", "r"),
        ("śšşș", "s"),
        ("ťţț", "t"),
        ("ùúûüūůűų", "u"),
        ("ýÿ", "y"),
        ("źżž", "z"),
        ("ß", "ss"),
        ("æœ", "ae"),
    ];
    let plain: String = s
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .flat_map(|l| match GROUPS.iter().find(|(from, _)| from.contains(l)) {
            Some((_, to)) => to.chars().collect::<Vec<_>>(),
            None => vec![l],
        })
        .collect();
    murmur_core::names::fold(&plain)
}

// ---- Checking and compiling rules ----

#[derive(Debug, Clone, Copy, PartialEq)]
enum TextField {
    Title,
    Artist,
    Album,
    /// Each of the song's producers on their own.
    Producer,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum NumField {
    Year,
    Rating,
    Plays,
    Length,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cmp {
    Eq,
    Ne,
    Gt,
    Lt,
    Ge,
    Le,
    Between,
    Unknown,
    Known,
}

#[derive(Debug, Clone, PartialEq)]
enum Cond {
    Text {
        field: TextField,
        op: Op,
        needle: String,
    },
    Num {
        field: NumField,
        cmp: Cmp,
        a: f64,
        b: f64,
    },
    InLast {
        days: i64,
        negate: bool,
    },
    AddedOn {
        before: bool,
        date: String,
    },
    Source {
        is: bool,
        name: String,
    },
    Stored {
        downloaded: bool,
    },
    Playlists {
        cmp: Cmp,
        n: f64,
        scope: Scope,
    },
}

fn number(v: &Option<Value>, what: &str) -> Result<f64> {
    match v.as_ref().and_then(Value::as_f64) {
        Some(n) if n.is_finite() => Ok(n),
        _ => invalid(format!("{what} needs a number")),
    }
}

fn text(v: &Option<Value>, what: &str) -> Result<String> {
    match v.as_ref().and_then(Value::as_str) {
        Some(s) if !s.trim().is_empty() => Ok(s.trim().to_string()),
        _ => invalid(format!("{what} needs a value")),
    }
}

fn date(v: &Option<Value>) -> Result<String> {
    let s = text(v, "a date")?;
    let ok = s.len() == 10
        && s.char_indices().all(|(i, c)| match i {
            4 | 7 => c == '-',
            _ => c.is_ascii_digit(),
        });
    if ok {
        Ok(s)
    } else {
        invalid("a date looks like 2026-12-31")
    }
}

fn compile(rule: &Rule) -> Result<Cond> {
    let r = rule;
    match r.field {
        Field::Title | Field::Artist | Field::Album | Field::Producer => {
            let field = match r.field {
                Field::Title => TextField::Title,
                Field::Artist => TextField::Artist,
                Field::Producer => TextField::Producer,
                _ => TextField::Album,
            };
            match r.op {
                Op::Contains | Op::NotContains | Op::Is | Op::IsNot | Op::StartsWith => {
                    let needle = fold(&text(&r.value, "this rule")?);
                    if needle.is_empty() {
                        return invalid("this rule needs letters or digits");
                    }
                    Ok(Cond::Text {
                        field,
                        op: r.op,
                        needle,
                    })
                }
                Op::Empty | Op::NotEmpty => Ok(Cond::Text {
                    field,
                    op: r.op,
                    needle: String::new(),
                }),
                _ => invalid("text can be compared with contains, is, starts with or empty"),
            }
        }
        Field::Year | Field::Rating | Field::Plays | Field::Length => {
            let field = match r.field {
                Field::Year => NumField::Year,
                Field::Rating => NumField::Rating,
                Field::Plays => NumField::Plays,
                _ => NumField::Length,
            };
            let (max, name) = match field {
                NumField::Rating => (10.0, "a rating from 0 to 10"),
                NumField::Year => (9999.0, "a year"),
                _ => (f64::MAX, "a positive number"),
            };
            let cmp =
                match r.op {
                    Op::Is => Cmp::Eq,
                    Op::IsNot => Cmp::Ne,
                    Op::Gt => Cmp::Gt,
                    Op::Lt => Cmp::Lt,
                    Op::Ge => Cmp::Ge,
                    Op::Le => Cmp::Le,
                    Op::Between => Cmp::Between,
                    Op::Empty => Cmp::Unknown,
                    Op::NotEmpty => Cmp::Known,
                    _ => return invalid(
                        "numbers can be compared with is, more than, less than, between or unknown",
                    ),
                };
            let (mut a, mut b) = (0.0, 0.0);
            if !matches!(cmp, Cmp::Unknown | Cmp::Known) {
                a = number(&r.value, "this rule")?;
                if !(0.0..=max).contains(&a) {
                    return invalid(format!("this rule needs {name}"));
                }
            }
            if cmp == Cmp::Between {
                b = number(&r.value2, "the second number")?;
                if !(0.0..=max).contains(&b) {
                    return invalid(format!("this rule needs {name}"));
                }
                if b < a {
                    std::mem::swap(&mut a, &mut b);
                }
            }
            if field == NumField::Plays && matches!(cmp, Cmp::Unknown | Cmp::Known) {
                return invalid("every song has a play count (0 or more)");
            }
            Ok(Cond::Num { field, cmp, a, b })
        }
        Field::Added => match r.op {
            Op::InLast | Op::NotInLast => {
                let n = number(&r.value, "this rule")?;
                if !(0.0..=36500.0).contains(&n) || n.fract() != 0.0 {
                    return invalid("days must be a whole number");
                }
                Ok(Cond::InLast {
                    days: n as i64,
                    negate: r.op == Op::NotInLast,
                })
            }
            Op::Before | Op::After => Ok(Cond::AddedOn {
                before: r.op == Op::Before,
                date: date(&r.value)?,
            }),
            _ => invalid("date added can be in the last, not in the last, before or after"),
        },
        Field::Source => match r.op {
            Op::Is | Op::IsNot => Ok(Cond::Source {
                is: r.op == Op::Is,
                name: text(&r.value, "source")?.to_lowercase(),
            }),
            _ => invalid("source can be is or is not"),
        },
        Field::Stored => {
            if r.op != Op::Is {
                return invalid("stored can only be \"is\"");
            }
            match text(&r.value, "stored")?.as_str() {
                "downloaded" => Ok(Cond::Stored { downloaded: true }),
                "streaming" => Ok(Cond::Stored { downloaded: false }),
                _ => invalid("stored is \"downloaded\" or \"streaming\""),
            }
        }
        Field::Playlists => {
            let cmp =
                match r.op {
                    Op::Is => Cmp::Eq,
                    Op::Gt => Cmp::Gt,
                    Op::Lt => Cmp::Lt,
                    Op::Ge => Cmp::Ge,
                    Op::Le => Cmp::Le,
                    _ => return invalid(
                        "playlist counts can be exactly, more than, less than, at least or at most",
                    ),
                };
            let n = number(&r.value, "the number of playlists")?;
            if !(0.0..=100000.0).contains(&n) || n.fract() != 0.0 {
                return invalid("the number of playlists must be a whole number");
            }
            Ok(Cond::Playlists {
                cmp,
                n,
                scope: r.scope.unwrap_or(Scope::Any),
            })
        }
    }
}

/// The outer set compiled: each line a rule or a group.
enum Line {
    One(Cond),
    Group { match_all: bool, conds: Vec<Cond> },
}

fn compile_all(spec: &Spec) -> Result<Vec<Line>> {
    spec.rules
        .iter()
        .map(|n| match n {
            Node::Rule(r) => compile(r).map(Line::One),
            Node::Group(g) if g.rules.is_empty() => invalid("a group needs at least one rule"),
            Node::Group(g) => Ok(Line::Group {
                match_all: g.match_all,
                conds: g.rules.iter().map(compile).collect::<Result<_>>()?,
            }),
        })
        .collect()
}

/// Checks a spec: nothing in it can't be worked out.
pub fn check(spec: &Spec) -> Result<()> {
    let count: usize = spec
        .rules
        .iter()
        .map(|n| match n {
            Node::Rule(_) => 1,
            Node::Group(g) => g.rules.len(),
        })
        .sum();
    if count > MAX_RULES || spec.rules.len() > MAX_RULES {
        return invalid(format!("at most {MAX_RULES} rules"));
    }
    if matches!(spec.limit, Some(0)) || spec.limit.is_some_and(|l| l > MAX_LIMIT) {
        return invalid(format!("the limit is between 1 and {MAX_LIMIT}"));
    }
    compile_all(spec)?;
    Ok(())
}

// ---- The data rules look at ----

struct Membership {
    /// For each song, the playlists it's in.
    of_track: HashMap<i64, Vec<i64>>,
    /// Playlist → its folder.
    folder_of: HashMap<i64, Option<i64>>,
    /// Folder → its parent.
    parent_of: HashMap<i64, Option<i64>>,
}

impl Membership {
    fn load(conn: &Connection) -> Result<Membership> {
        let mut of_track: HashMap<i64, Vec<i64>> = HashMap::new();
        let mut st = conn.prepare("SELECT track_id, playlist_id FROM playlist_entries")?;
        for row in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            let (t, p) = row?;
            of_track.entry(t).or_default().push(p);
        }
        let mut folder_of = HashMap::new();
        let mut st = conn.prepare("SELECT id, folder_id FROM playlists")?;
        for row in st.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?))
        })? {
            let (p, f) = row?;
            folder_of.insert(p, f);
        }
        let mut parent_of = HashMap::new();
        // Folders came with nested folders; without the column
        // every folder is at the top.
        let has_parent: bool = conn
            .prepare("SELECT parent_id FROM playlist_folders LIMIT 0")
            .is_ok();
        let sql = if has_parent {
            "SELECT id, parent_id FROM playlist_folders"
        } else {
            "SELECT id, NULL FROM playlist_folders"
        };
        let mut st = conn.prepare(sql)?;
        for row in st.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?))
        })? {
            let (f, p) = row?;
            parent_of.insert(f, p);
        }
        Ok(Membership {
            of_track,
            folder_of,
            parent_of,
        })
    }

    /// Whether the playlist is in the folder, at any depth.
    fn in_folder(&self, playlist: i64, folder: i64) -> bool {
        let mut at = self.folder_of.get(&playlist).copied().flatten();
        // Folders can't loop, but a damaged file shouldn't hang us.
        for _ in 0..1000 {
            match at {
                Some(f) if f == folder => return true,
                Some(f) => at = self.parent_of.get(&f).copied().flatten(),
                None => return false,
            }
        }
        false
    }

    fn count(&self, track: i64, scope: Scope) -> u32 {
        let Some(lists) = self.of_track.get(&track) else {
            return 0;
        };
        lists
            .iter()
            .filter(|&&p| match scope {
                Scope::Any => true,
                Scope::Playlist(id) => p == id,
                Scope::Folder(id) => self.in_folder(p, id),
            })
            .count() as u32
    }
}

fn has_table(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |r| r.get(0),
    )
    .unwrap_or(false)
}

/// Rating in tenths per song.
fn load_ratings(conn: &Connection) -> Result<HashMap<i64, i64>> {
    if !has_table(conn, "ratings") {
        return Err(Error::Unavailable("ratings are off".into()));
    }
    let mut st = conn.prepare("SELECT track_id, rating FROM ratings WHERE rating IS NOT NULL")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Plays per song, counted the way the Songs list counts them (the play
/// log, a stream played before it was added counting by link, and another
/// player's totals, the larger of the two kinds of import). Kept here as
/// SQL so this module needs nothing from the playback module.
fn load_plays(conn: &Connection) -> Result<HashMap<i64, u64>> {
    if !has_table(conn, "playback_plays") {
        return Err(Error::Unavailable("playback is off".into()));
    }
    let imported_counts = has_table(conn, "playback_imported_counts");
    let imported_plays = has_table(conn, "playback_imported_plays");
    let mut sql = String::from(
        "SELECT id, SUM(n) FROM (
            SELECT track_id AS id, COUNT(*) AS n FROM playback_plays
             WHERE kind = 'play' AND track_id IS NOT NULL GROUP BY track_id
            UNION ALL
            SELECT t.id AS id, COUNT(*) AS n FROM playback_plays p
              JOIN tracks t ON t.source_url = p.url
             WHERE p.kind = 'play' AND p.track_id IS NULL GROUP BY t.id",
    );
    if imported_counts || imported_plays {
        sql.push_str(" UNION ALL SELECT id, MAX(n) FROM (SELECT 0 AS id, 0 AS n WHERE 0");
        if imported_counts {
            sql.push_str(
                " UNION ALL SELECT track_id, plays FROM playback_imported_counts WHERE plays > 0",
            );
        }
        if imported_plays {
            sql.push_str(
                " UNION ALL SELECT track_id, COUNT(*) FROM playback_imported_plays
                   WHERE track_id IS NOT NULL GROUP BY track_id",
            );
        }
        sql.push_str(") GROUP BY id");
    }
    sql.push_str(") GROUP BY id");
    let mut st = conn.prepare(&sql)?;
    let rows = st.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? as u64))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Each song's producers, folded for comparing.
fn load_producers(conn: &Connection) -> Result<HashMap<i64, Vec<String>>> {
    if !has_table(conn, "song_producers") {
        return Err(Error::Unavailable("song credits are off".into()));
    }
    let mut out: HashMap<i64, Vec<String>> = HashMap::new();
    let mut st = conn.prepare("SELECT track_id, name FROM song_producers")?;
    for row in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (id, name) = row?;
        out.entry(id).or_default().push(fold(&name));
    }
    Ok(out)
}

/// Everything about the library a rule or a sort can look at.
struct Data {
    ratings: HashMap<i64, i64>,
    plays: HashMap<i64, u64>,
    released: HashMap<i64, String>,
    producers: HashMap<i64, Vec<String>>,
    members: Option<Membership>,
}

fn year_of(released: Option<&String>) -> Option<f64> {
    let s = released?;
    let y: String = s.chars().take(4).collect();
    if y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()) {
        y.parse().ok()
    } else {
        None
    }
}

fn cmp_num(cmp: Cmp, v: Option<f64>, a: f64, b: f64) -> bool {
    const EPS: f64 = 1e-6;
    match (cmp, v) {
        (Cmp::Unknown, v) => v.is_none(),
        (Cmp::Known, v) => v.is_some(),
        (_, None) => false,
        (Cmp::Eq, Some(v)) => (v - a).abs() < EPS,
        (Cmp::Ne, Some(v)) => (v - a).abs() >= EPS,
        (Cmp::Gt, Some(v)) => v > a + EPS,
        (Cmp::Lt, Some(v)) => v < a - EPS,
        (Cmp::Ge, Some(v)) => v >= a - EPS,
        (Cmp::Le, Some(v)) => v <= a + EPS,
        (Cmp::Between, Some(v)) => v >= a - EPS && v <= b + EPS,
    }
}

fn matches(c: &Cond, t: &Track, d: &Data, now: i64) -> bool {
    match c {
        Cond::Text { field, op, needle } => {
            let one;
            let texts: &[String] = match field {
                TextField::Producer => d.producers.get(&t.id).map_or(&[], Vec::as_slice),
                TextField::Title => {
                    one = [fold(&t.title)];
                    &one
                }
                TextField::Artist => {
                    one = [fold(t.artist.as_deref().unwrap_or(""))];
                    &one
                }
                TextField::Album => {
                    one = [fold(t.album.as_deref().unwrap_or(""))];
                    &one
                }
            };
            let any = |f: &dyn Fn(&str) -> bool| texts.iter().any(|x| f(x));
            let needle = needle.as_str();
            match op {
                Op::Empty => !any(&|x| !x.is_empty()),
                Op::NotEmpty => any(&|x| !x.is_empty()),
                Op::Contains => any(&|x| x.contains(needle)),
                Op::NotContains => !any(&|x| x.contains(needle)),
                Op::Is => any(&|x| x == needle),
                Op::IsNot => !any(&|x| x == needle),
                Op::StartsWith => any(&|x| x.starts_with(needle)),
                _ => false,
            }
        }
        Cond::Num { field, cmp, a, b } => {
            let v = match field {
                NumField::Year => year_of(d.released.get(&t.id)),
                NumField::Rating => d.ratings.get(&t.id).map(|&x| x as f64 / 10.0),
                NumField::Plays => Some(d.plays.get(&t.id).copied().unwrap_or(0) as f64),
                // Stored in seconds; rules say minutes.
                NumField::Length => t.duration.map(|s| s / 60.0),
            };
            cmp_num(*cmp, v, *a, *b)
        }
        Cond::InLast { days, negate } => {
            let cutoff = days_before(now, *days);
            let inside = t.added_at.as_str() >= cutoff.as_str();
            inside != *negate
        }
        Cond::AddedOn { before, date } => {
            let day = t.added_at.get(..10).unwrap_or("");
            if *before {
                day < date.as_str()
            } else {
                day > date.as_str()
            }
        }
        Cond::Source { is, name } => (t.source.to_lowercase() == *name) == *is,
        Cond::Stored { downloaded } => {
            let has = t.file_path.is_some() && !t.file_missing;
            has == *downloaded
        }
        Cond::Playlists { cmp, n, scope } => {
            let count = d.members.as_ref().map_or(0, |m| m.count(t.id, *scope)) as f64;
            cmp_num(*cmp, Some(count), *n, 0.0)
        }
    }
}

/// `now` (Unix seconds) minus `days`, as an ISO time.
fn days_before(now: i64, days: i64) -> String {
    murmur_core::matching::iso(now - days * 86_400)
}

// ---- Working it out ----

/// The songs that match, in order. A list with no rules yet (and no limit,
/// which alone means "the first so many of everything") has no songs.
pub fn evaluate(conn: &Connection, spec: &Spec, now: i64) -> Result<Vec<Track>> {
    evaluate_in(conn, spec, now, &ArtistOrderSlot::default())
}

/// [`evaluate`], sorting by artist in the order `order` says.
pub fn evaluate_in(
    conn: &Connection,
    spec: &Spec,
    now: i64,
    order: &ArtistOrderSlot,
) -> Result<Vec<Track>> {
    let lines = compile_all(spec)?;
    if lines.is_empty() && spec.limit.is_none() {
        return Ok(Vec::new());
    }
    let conds: Vec<&Cond> = lines
        .iter()
        .flat_map(|l| match l {
            Line::One(c) => std::slice::from_ref(c),
            Line::Group { conds, .. } => conds.as_slice(),
        })
        .collect();
    let need_rating = conds.iter().any(|c| {
        matches!(
            c,
            Cond::Num {
                field: NumField::Rating,
                ..
            }
        )
    }) || spec.sort == SortKey::Rating;
    let need_plays = conds.iter().any(|c| {
        matches!(
            c,
            Cond::Num {
                field: NumField::Plays,
                ..
            }
        )
    }) || spec.sort == SortKey::Plays;
    let need_producers = conds.iter().any(|c| {
        matches!(
            c,
            Cond::Text {
                field: TextField::Producer,
                ..
            }
        )
    });
    let need_members = conds.iter().any(|c| matches!(c, Cond::Playlists { .. }));
    if need_members && !has_table(conn, "playlist_entries") {
        return Err(Error::Unavailable("playlists are off".into()));
    }
    let data = Data {
        ratings: if need_rating {
            load_ratings(conn)?
        } else {
            HashMap::new()
        },
        plays: if need_plays {
            load_plays(conn)?
        } else {
            HashMap::new()
        },
        released: tracks::release_dates(conn)?,
        producers: if need_producers {
            load_producers(conn)?
        } else {
            HashMap::new()
        },
        members: if need_members {
            Some(Membership::load(conn)?)
        } else {
            None
        },
    };
    let all = tracks::list_page(conn, u32::MAX, 0)?;
    let mut out: Vec<Track> = all
        .into_iter()
        .filter(|t| t.source != tracks::UNAVAILABLE)
        .filter(|t| {
            let line = |l: &Line| match l {
                Line::One(c) => matches(c, t, &data, now),
                Line::Group {
                    match_all: true,
                    conds,
                } => conds.iter().all(|c| matches(c, t, &data, now)),
                Line::Group {
                    match_all: false,
                    conds,
                } => conds.iter().any(|c| matches(c, t, &data, now)),
            };
            if lines.is_empty() {
                true
            } else if spec.match_all {
                lines.iter().all(line)
            } else {
                lines.iter().any(line)
            }
        })
        .collect();
    // Asked only when it's the sort: it reads the whole library.
    let places = match spec.sort {
        SortKey::Artist => order.places(conn)?,
        _ => HashMap::new(),
    };
    sort(&mut out, spec, &data, &places);
    if let Some(n) = spec.limit {
        out.truncate(n as usize);
    }
    Ok(out)
}

fn sort(out: &mut [Track], spec: &Spec, d: &Data, places: &HashMap<i64, Place>) {
    let text = |s: Option<&str>| fold(s.unwrap_or(""));
    // With no module saying what's an album: the artist line, then the album.
    let place = |t: &Track| {
        places.get(&t.id).cloned().unwrap_or_else(|| Place {
            artist: t.artist.clone().unwrap_or_default(),
            album: t.album.clone().unwrap_or_else(|| t.title.clone()),
            ..Place::default()
        })
    };
    // Within an artist, albums by name and songs in track order, whichever
    // way the artists run.
    let in_artist = |a: &Track, b: &Track| match spec.sort {
        SortKey::Artist => {
            let (a, b) = (place(a), place(b));
            text(Some(&a.album))
                .cmp(&text(Some(&b.album)))
                .then(a.group.cmp(&b.group))
                .then(a.at.cmp(&b.at))
        }
        _ => Ordering::Equal,
    };
    let key_cmp = |a: &Track, b: &Track| -> Ordering {
        match spec.sort {
            SortKey::Title => text(Some(&a.title)).cmp(&text(Some(&b.title))),
            SortKey::Artist => text(Some(&place(a).artist)).cmp(&text(Some(&place(b).artist))),
            SortKey::Album => text(a.album.as_deref()).cmp(&text(b.album.as_deref())),
            SortKey::Released => d.released.get(&a.id).cmp(&d.released.get(&b.id)),
            SortKey::Added => a.added_at.cmp(&b.added_at),
            SortKey::Length => a
                .duration
                .partial_cmp(&b.duration)
                .unwrap_or(Ordering::Equal),
            SortKey::Rating => d.ratings.get(&a.id).cmp(&d.ratings.get(&b.id)),
            SortKey::Plays => d
                .plays
                .get(&a.id)
                .copied()
                .unwrap_or(0)
                .cmp(&d.plays.get(&b.id).copied().unwrap_or(0)),
        }
    };
    // Songs with nothing to sort by (no date, no rating, no length) go last
    // either way, as on the other lists.
    let missing = |t: &Track| match spec.sort {
        SortKey::Released => !d.released.contains_key(&t.id),
        SortKey::Rating => !d.ratings.contains_key(&t.id),
        SortKey::Length => t.duration.is_none(),
        _ => false,
    };
    out.sort_by(|a, b| {
        match (missing(a), missing(b)) {
            (true, false) => return Ordering::Greater,
            (false, true) => return Ordering::Less,
            _ => {}
        }
        let o = key_cmp(a, b);
        let o = if spec.descending { o.reverse() } else { o };
        o.then_with(|| in_artist(a, b)).then(a.id.cmp(&b.id))
    });
}

#[cfg(test)]
mod tests;
