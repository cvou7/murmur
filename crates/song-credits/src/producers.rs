//! Producers: which library songs each one made, so they can have a page,
//! be searched for and be used in an auto playlist.
//!
//! `song_producers` holds one row per song and producer, put together again
//! ([`rebuild`]) whenever something is learned about a song: from what's
//! already here (its title, its file's tags, the page details a download
//! kept; see [`read_at_hand`]), from a lookup's answer, or from the user.
//!
//! A name is one producer, unless MusicBrainz shows that several people go by
//! it. Then each of them stands alone, and a song that gives only the name
//! says so instead of being handed to one of them.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::time::UNIX_EPOCH;

use murmur_core::names::{compact, tidy};
use murmur_core::tracks::{self, Track};
use murmur_core::{source_url, Database};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

use crate::roles::Role;
use crate::text::{self, Read};
use crate::{from_file, song_of, store, Answer};

/// A producer on one song.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub track_id: i64,
    pub key: String,
    pub name: String,
    pub mbid: Option<String>,
}

/// One producer and their library songs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Producer {
    pub name: String,
    pub mbid: Option<String>,
    pub tracks: Vec<i64>,
    /// Several people go by this name.
    pub shared: bool,
    /// A library artist with this name can be taken for the same person:
    /// nothing says they're two.
    pub same_artist: bool,
    #[serde(skip)]
    pub key: String,
}

/// Someone who only funds or oversees isn't who made the beat.
fn made_it(detail: Option<&str>) -> bool {
    !detail.is_some_and(|d| d.contains("executive"))
}

/// "A & B" as two names, unless it's known to be one act.
pub fn split(name: &str, one_act: impl Fn(&str) -> bool) -> Vec<String> {
    if !name.contains(" & ") || one_act(&compact(name)) {
        return vec![name.to_string()];
    }
    name.split(" & ")
        .map(tidy)
        .filter(|n| !compact(n).is_empty())
        .collect()
}

/// Whether MusicBrainz, a file's tags or the user named this as one producer.
pub fn known_act(conn: &Connection, key: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM song_producers WHERE key = ?1 AND mbid IS NOT NULL)
             OR EXISTS (SELECT 1 FROM song_producers_by_hand WHERE key = ?1)",
        [key],
        |r| r.get(0),
    )
    .unwrap_or(false)
}

fn producers_in(answer: &Answer) -> Vec<(String, Option<String>)> {
    answer
        .roles
        .iter()
        .filter(|g| g.role == Role::Producer.label())
        .flat_map(|g| &g.people)
        .filter(|p| made_it(p.detail.as_deref()))
        .map(|p| (p.name.clone(), p.mbid.clone()))
        .collect()
}

/// The lookup's answer for a library song: the one it has, as long as its
/// link is the same (an edited title doesn't change who made it, and the next
/// look replaces it), else the one from when it was only a stream.
fn looked_up(conn: &Connection, t: &Track) -> rusqlite::Result<Option<Answer>> {
    let song = song_of(t, None);
    let link = |asked: &str| {
        asked.rsplit('\n').next().unwrap_or_default() == song.url.as_deref().unwrap_or_default()
    };
    let mut found = store::latest(conn, &song.key)?.filter(|(_, asked)| link(asked));
    if found.is_none() {
        if let Some(url) = &song.url {
            found = store::latest(conn, &format!("u:{url}"))?;
        }
    }
    Ok(found.and_then(|(json, _)| serde_json::from_str(&json).ok()))
}

/// Works out one song's producers again from everything known about it.
pub fn rebuild(conn: &Connection, track_id: i64) -> rusqlite::Result<()> {
    let Some(t) = tracks::get(conn, track_id)? else {
        return Ok(());
    };
    let mut found: Vec<(String, Option<String>)> = Vec::new();
    if let Some(a) = looked_up(conn, &t)? {
        found.extend(producers_in(&a));
    }
    let here: Option<String> = conn
        .query_row(
            "SELECT found FROM song_credits_at_hand WHERE track_id = ?1",
            [track_id],
            |r| r.get(0),
        )
        .optional()?;
    let here: Vec<String> = here
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default();
    found.extend(here.into_iter().map(|n| (n, None)));

    let mut rows: Vec<Row> = Vec::new();
    let mut add = |name: String, mbid: Option<String>| {
        let key = compact(&name);
        if key.is_empty() {
            return;
        }
        match rows.iter_mut().find(|r| r.key == key) {
            Some(r) => r.mbid = r.mbid.take().or(mbid),
            None => rows.push(Row {
                track_id,
                key,
                name,
                mbid,
            }),
        }
    };
    // Who the user says it is goes first: it settles a shared name.
    for h in store::by_hand(conn, track_id)? {
        add(h.name, h.mbid);
    }
    let acts: HashSet<String> = found
        .iter()
        .filter(|(_, m)| m.is_some())
        .map(|(n, _)| compact(n))
        .collect();
    for (name, mbid) in found {
        if mbid.is_some() {
            add(name, mbid);
            continue;
        }
        for n in split(&name, |k| acts.contains(k) || known_act(conn, k)) {
            add(n, None);
        }
    }

    conn.execute("DELETE FROM song_producers WHERE track_id = ?1", [track_id])?;
    let mut st = conn.prepare_cached(
        "INSERT INTO song_producers (track_id, key, name, mbid) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for r in rows {
        st.execute(params![r.track_id, r.key, r.name, r.mbid])?;
    }
    Ok(())
}

/// The page details kept with a download, when they're of the song's own link.
pub fn kept_page(conn: &Connection, t: &Track) -> rusqlite::Result<Option<Value>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT raw_metadata FROM tracks WHERE id = ?1",
            [t.id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let Some(v) = raw.and_then(|r| serde_json::from_str::<Value>(&r).ok()) else {
        return Ok(None);
    };
    let clean = |u: Option<&str>| u.and_then(|u| source_url::clean(u).ok());
    let page = clean(v.get("webpage_url").and_then(Value::as_str));
    let own = clean(t.source_url.as_deref());
    let same = match (page, own) {
        (Some(a), Some(b)) => {
            a.url == b.url
                || (a.source_id.is_some()
                    && a.source_id == b.source_id
                    && a.site.source() == b.site.source())
        }
        _ => false,
    };
    Ok((same && v.get("description").is_some_and(Value::is_string)).then_some(v))
}

fn modified_ns(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as i64)
}

/// Whether a library song's own details haven't been read yet.
pub fn some_unread(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM tracks t WHERE t.hidden = 0
           AND NOT EXISTS (SELECT 1 FROM song_credits_at_hand h WHERE h.track_id = t.id))",
        [],
        |r| r.get(0),
    )
}

/// Reads the producers every library song already names, asking nobody: in
/// its title, its file's tags and the page details its download kept. Only
/// songs that are new or changed since are read again. Files are only read.
pub fn read_at_hand(db: &Database) -> rusqlite::Result<()> {
    type Known = (i64, String, Option<String>, String, Option<String>, i64);
    let songs: Vec<Known> = {
        let conn = db.conn();
        let mut st = conn.prepare(
            "SELECT t.id, t.title, t.file_path,
                    t.title || char(10) || coalesce(t.artist, '') || char(10) || coalesce(t.album, '')
                      || char(10) || coalesce(t.source_url, '') || char(10) || coalesce(t.file_path, '')
                      || char(10) || coalesce(length(t.raw_metadata), 0),
                    h.seen, coalesce(h.modified_ns, 0)
             FROM tracks t LEFT JOIN song_credits_at_hand h ON h.track_id = t.id
             WHERE t.hidden = 0",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (id, title, path, now, seen, read_at) in songs {
        let modified = path.as_deref().map_or(0, |p| modified_ns(Path::new(p)));
        // A file that can't be reached (an unplugged drive) keeps what was
        // read from it before.
        if seen.as_deref() == Some(now.as_str()) && (modified == read_at || modified == 0) {
            continue;
        }
        let mut found: Vec<Read> = text::from_title(&title);
        if modified != 0 {
            found.extend(
                path.as_deref()
                    .map(Path::new)
                    .map(from_file)
                    .unwrap_or_default(),
            );
        }
        let conn = db.conn();
        // Gone since the list was read.
        let Some(t) = tracks::get(&conn, id)? else {
            continue;
        };
        if let Some(page) = kept_page(&conn, &t)? {
            let s = |k: &str| page.get(k).and_then(Value::as_str).unwrap_or_default();
            found.extend(text::from_title(s("title")));
            found.extend(text::from_description(s("description")));
        }
        let mut names: Vec<String> = Vec::new();
        for r in found {
            let made = r.role == Role::Producer && made_it(r.detail.as_deref());
            if made && !names.iter().any(|n| compact(n) == compact(&r.name)) {
                names.push(tidy(&r.name));
            }
        }
        conn.execute(
            "INSERT INTO song_credits_at_hand (track_id, seen, modified_ns, found)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (track_id) DO UPDATE SET seen = ?2, modified_ns = ?3, found = ?4",
            params![
                id,
                now,
                modified,
                serde_json::to_string(&names).unwrap_or_else(|_| "[]".into())
            ],
        )?;
        rebuild(&conn, id)?;
    }
    Ok(())
}

pub fn rows(conn: &Connection) -> rusqlite::Result<Vec<Row>> {
    let mut st = conn.prepare(
        "SELECT p.track_id, p.key, p.name, p.mbid FROM song_producers p
         JOIN tracks t ON t.id = p.track_id AND t.hidden = 0 ORDER BY p.track_id, p.rowid",
    )?;
    let rows = st.query_map([], |r| {
        Ok(Row {
            track_id: r.get(0)?,
            key: r.get(1)?,
            name: r.get(2)?,
            mbid: r.get(3)?,
        })
    })?;
    rows.collect()
}

/// The MusicBrainz IDs each name stands for.
fn ids_by_key(rows: &[Row]) -> HashMap<&str, BTreeSet<&str>> {
    let mut out: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for r in rows {
        let ids = out.entry(r.key.as_str()).or_default();
        ids.extend(r.mbid.as_deref());
    }
    out
}

/// The spelling used most, then the first alphabetically, so it's stable.
fn usual<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let mut n: HashMap<&str, usize> = HashMap::new();
    for name in names {
        *n.entry(name).or_default() += 1;
    }
    let mut n: Vec<_> = n.into_iter().collect();
    n.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    n.first().map(|x| x.0.to_string()).unwrap_or_default()
}

/// Every producer. `artists`: the MusicBrainz ID of library artists, by name
/// key, as far as it's known.
pub fn people(rows: &[Row], artists: &HashMap<String, String>) -> Vec<Producer> {
    let ids = ids_by_key(rows);
    let mut groups: HashMap<(Option<&str>, &str), Vec<&Row>> = HashMap::new();
    for r in rows {
        let of = &ids[r.key.as_str()];
        // A name alone is whoever is known by it, when that's one person.
        let mbid = match (&r.mbid, of.len()) {
            (Some(m), _) => Some(m.as_str()),
            (None, 1) => of.first().copied(),
            (None, _) => None,
        };
        // One person may be credited under several spellings.
        let key = if mbid.is_some() { "" } else { r.key.as_str() };
        groups.entry((mbid, key)).or_default().push(r);
    }
    let mut out: Vec<Producer> = groups
        .into_iter()
        .map(|((mbid, _), of)| {
            let name = usual(of.iter().map(|r| r.name.as_str()));
            let key = compact(&name);
            let shared = ids.get(key.as_str()).is_some_and(|i| i.len() > 1);
            let same_artist = match (artists.get(&key), mbid) {
                (Some(a), Some(m)) => a == m,
                (_, None) => true,
                (None, Some(_)) => !shared,
            };
            let mut tracks: Vec<i64> = of.iter().map(|r| r.track_id).collect();
            tracks.sort_unstable();
            tracks.dedup();
            Producer {
                name,
                mbid: mbid.map(str::to_string),
                tracks,
                shared,
                same_artist,
                key,
            }
        })
        .collect();
    out.sort_by(|a, b| a.key.cmp(&b.key).then(a.mbid.cmp(&b.mbid)));
    out
}

/// The MusicBrainz IDs the artists module tied library artists to, by name
/// key. Its table is only there once that module has run.
pub fn artist_ids(conn: &Connection) -> HashMap<String, String> {
    let read = || -> rusqlite::Result<HashMap<String, String>> {
        conn.prepare(
            "SELECT substr(key, 7), mbid FROM artist_lookups
             WHERE key LIKE 'local:%' AND mbid IS NOT NULL",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
    };
    read().unwrap_or_default()
}

/// What one page's person produced.
#[derive(Debug, Default, PartialEq)]
pub struct Produced {
    pub tracks: Vec<i64>,
    /// Songs that give only a name that several people go by.
    pub unsure: Vec<i64>,
    /// The other producers with this name.
    pub others: Vec<Producer>,
}

/// The songs of the person with these names and these MusicBrainz IDs (none
/// when MusicBrainz doesn't know them).
pub fn produced(rows: &[Row], names: &[String], mbids: &[String]) -> Produced {
    let mut keys: HashSet<String> = names.iter().map(|n| compact(n)).collect();
    keys.remove("");
    let me = |r: &Row| r.mbid.as_ref().is_some_and(|m| mbids.contains(m));
    let named = keys.clone();
    keys.extend(rows.iter().filter(|r| me(r)).map(|r| r.key.clone()));
    let ids = ids_by_key(rows);
    // Whether a name can only be this person.
    let only_me = |key: &str| {
        let of = &ids[key];
        let rest = of.iter().filter(|i| !mbids.iter().any(|m| m == *i)).count();
        rest == 0 || (mbids.is_empty() && of.len() == 1)
    };
    let mut out = Produced::default();
    let mut others: HashSet<&str> = HashSet::new();
    for r in rows {
        if me(r) {
            out.tracks.push(r.track_id);
        } else if keys.contains(&r.key) {
            match &r.mbid {
                _ if only_me(&r.key) => out.tracks.push(r.track_id),
                None => out.unsure.push(r.track_id),
                Some(m) if named.contains(&r.key) => {
                    others.insert(m);
                }
                Some(_) => {}
            }
        }
    }
    if !others.is_empty() {
        out.others = people(rows, &HashMap::new())
            .into_iter()
            .filter(|p| p.mbid.as_deref().is_some_and(|m| others.contains(m)))
            .collect();
    }
    out.tracks.dedup();
    out.unsure.retain(|id| !out.tracks.contains(id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "f4c20185-25c6-4546-ad8b-650d611ace13";
    const B: &str = "3de7bbe5-98ab-4905-ba8d-8866d9b37459";

    fn row(track_id: i64, name: &str, mbid: Option<&str>) -> Row {
        Row {
            track_id,
            key: compact(name),
            name: name.into(),
            mbid: mbid.map(str::to_string),
        }
    }

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn one_name_is_one_producer() {
        let rows = [
            row(1, "m8i", None),
            row(2, "M8I", Some(A)),
            row(3, "m8i", None),
            row(4, "Jane", None),
        ];
        let p = people(&rows, &HashMap::new());
        assert_eq!(p.len(), 2);
        assert_eq!(p[1].name, "m8i");
        assert_eq!(p[1].mbid.as_deref(), Some(A));
        assert_eq!(p[1].tracks, [1, 2, 3]);
        // The same songs by name and by ID.
        for (n, ids) in [(names(&["M8I"]), vec![]), (vec![], names(&[A]))] {
            let got = produced(&rows, &n, &ids);
            assert_eq!(got.tracks, [1, 2, 3]);
            assert!(got.unsure.is_empty() && got.others.is_empty());
        }
    }

    #[test]
    fn a_shared_name_is_never_handed_to_one_of_them() {
        let rows = [
            row(1, "Jay", Some(A)),
            row(2, "Jay", Some(B)),
            row(3, "Jay", None),
        ];
        let p = people(&rows, &HashMap::from([("jay".into(), B.to_string())]));
        assert_eq!(p.len(), 3);
        assert!(p.iter().all(|x| x.shared));
        let same = |m: &str| p.iter().find(|x| x.mbid.as_deref() == Some(m)).unwrap();
        assert!(same(B).same_artist && !same(A).same_artist);

        let a = produced(&rows, &names(&["Jay"]), &names(&[A]));
        assert_eq!((a.tracks, a.unsure), (vec![1], vec![3]));
        assert_eq!(a.others.len(), 1);
        let by_name = produced(&rows, &names(&["Jay"]), &[]);
        assert_eq!((by_name.tracks, by_name.unsure), (vec![], vec![3]));
        assert_eq!(by_name.others.len(), 2);
    }

    #[test]
    fn an_artist_who_is_someone_else_gets_none_of_it() {
        let rows = [row(1, "Jay", Some(A))];
        let got = produced(&rows, &names(&["Jay"]), &names(&[B]));
        assert!(got.tracks.is_empty() && got.unsure.is_empty());
        assert_eq!(got.others[0].tracks, [1]);
    }

    #[test]
    fn joint_credits_are_two_unless_known_as_one() {
        assert_eq!(split("c & d", |_| false), ["c", "d"]);
        assert_eq!(split("c & d", |k| k == "candd"), ["c & d"]);
    }
}
