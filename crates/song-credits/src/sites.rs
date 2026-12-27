//! MusicBrainz: which of its recordings is this song, and who it says made
//! it.
//!
//! A MusicBrainz recording counts only when the title, an artist and the
//! length all agree with the song, and it isn't marked as another version
//! (live, remix, demo).

use murmur_core::names::{title_key, MatchKey};
use serde_json::Value;

use crate::roles::Role;
use crate::text::Read;

/// A credit from MusicBrainz, with the person's ID there.
#[derive(Debug, Clone, PartialEq)]
pub struct Linked {
    pub read: Read,
    pub mbid: Option<String>,
}

pub fn is_mbid(id: &str) -> bool {
    id.len() == 36
        && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
        && id.matches('-').count() == 4
}

fn text<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn list<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> {
    v.get(k).and_then(Value::as_array).into_iter().flatten()
}

/// A Lucene phrase: quotes and backslashes escaped.
pub fn phrase(s: &str) -> String {
    let s: String = s
        .chars()
        .filter(|c| !c.is_control())
        .flat_map(|c| match c {
            '"' | '\\' => vec!['\\', c],
            c => vec![c],
        })
        .collect();
    format!("\"{s}\"")
}

/// Words in a recording's note that leave it the same performance.
const SAME_VERSION: &[&str] = &["explicit", "clean", "album version", "single version"];

/// The recordings in a search answer that are surely this song. Its length
/// must be known on both sides.
pub fn same_recordings(v: &Value, title: &str, artist: &str, duration: f64) -> Vec<String> {
    let song = MatchKey::new(title, Some(artist), Some(duration));
    let mut same: Vec<&Value> = list(v, "recordings")
        .filter(|r| {
            let note = text(r, "disambiguation").unwrap_or_default().to_lowercase();
            if !note.is_empty() && !SAME_VERSION.contains(&note.as_str()) {
                return false;
            }
            let Some(length) = r.get("length").and_then(Value::as_f64) else {
                return false;
            };
            let Some(t) = text(r, "title") else {
                return false;
            };
            list(r, "artist-credit").any(|c| {
                let name = c
                    .get("artist")
                    .and_then(|a| text(a, "name"))
                    .or_else(|| text(c, "name"));
                name.is_some_and(|n| {
                    MatchKey::new(t, Some(n), Some(length / 1000.0)).same_song(&song)
                })
            })
        })
        .collect();
    same.sort_by_key(|r| std::cmp::Reverse(list(r, "releases").count()));
    same.iter()
        .filter_map(|r| text(r, "id").filter(|i| is_mbid(i)).map(str::to_string))
        .collect()
}

fn credit_of(rel: &Value) -> Option<Linked> {
    let artist = rel.get("artist")?;
    let name = text(artist, "name")?.to_string();
    let attributes: Vec<&str> = list(rel, "attributes").filter_map(Value::as_str).collect();
    let role = match text(rel, "type")? {
        "producer" => Role::Producer,
        "writer" => Role::Writer,
        "composer" => Role::Composer,
        "lyricist" | "librettist" => Role::Lyricist,
        "arranger" | "instrument arranger" | "vocal arranger" | "orchestrator" => Role::Arranger,
        "remixer" => Role::Remixer,
        "instrument" | "vocal" | "performer" => Role::Performer,
        "recording" => Role::Recording,
        "mix" => Role::Mixing,
        "mastering" => Role::Mastering,
        "engineer" | "audio" | "sound" | "balance" | "programming" => Role::Engineer,
        _ => return None,
    };
    let mut detail: Vec<String> = attributes.iter().map(|a| a.to_string()).collect();
    if role == Role::Performer && detail.is_empty() && text(rel, "type") == Some("vocal") {
        detail.push("vocals".into());
    }
    Some(Linked {
        read: Read {
            role,
            name,
            detail: (!detail.is_empty()).then(|| detail.join(", ")),
        },
        mbid: text(artist, "id")
            .filter(|i| is_mbid(i))
            .map(str::to_string),
    })
}

/// The credits of a recording looked up with its artist and work
/// relationships.
pub fn recording(v: &Value) -> Vec<Linked> {
    let mut out = Vec::new();
    for rel in list(v, "relations") {
        out.extend(credit_of(rel));
        if let Some(work) = rel.get("work") {
            // Only the song's own work: its writers, not those of a work it's based on.
            if text(rel, "type") == Some("performance") {
                out.extend(list(work, "relations").filter_map(credit_of));
            }
        }
    }
    out
}

/// The engineers credited on the song's album as a whole, from a browse of
/// the recording's releases with their artist relationships. The album is
/// the releases named like the library's, or, when it doesn't say, like the
/// first one the song came out on; of those, the earliest that credits
/// engineers (a later edition may be a new master). Producers and players
/// there may belong to only some songs, so they aren't taken.
pub fn album_engineers(v: &Value, album: Option<&str>) -> Vec<Linked> {
    let mut all: Vec<&Value> = list(v, "releases").collect();
    all.sort_by_key(|r| text(r, "date").unwrap_or("9999"));
    let name = |r: &Value| title_key(text(r, "title").unwrap_or_default());
    let wanted = match album.map(title_key).filter(|a| !a.is_empty()) {
        Some(a) => a,
        None => match all.first() {
            Some(r) => name(r),
            None => return Vec::new(),
        },
    };
    all.into_iter()
        .filter(|r| name(r) == wanted)
        .map(|r| {
            list(r, "relations")
                .filter_map(credit_of)
                .filter(|c| {
                    matches!(
                        c.read.role,
                        Role::Recording | Role::Mixing | Role::Mastering | Role::Engineer
                    )
                })
                .map(|mut c| {
                    c.read.detail = Some("whole release".into());
                    c
                })
                .collect::<Vec<_>>()
        })
        .find(|found| !found.is_empty())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ID: &str = "3de7bbe5-98ab-4905-ba8d-8866d9b37459";
    const ID2: &str = "f4c20185-25c6-4546-ad8b-650d611ace13";

    fn hit(id: &str, title: &str, artist: &str, ms: u64, note: &str) -> Value {
        json!({"id": id, "title": title, "length": ms, "disambiguation": note,
               "artist-credit": [{"name": artist, "artist": {"name": artist}}]})
    }

    #[test]
    fn only_the_surely_same_recording() {
        let v = json!({"recordings": [
            hit(ID, "I Am Impossible", "Lucy Bedroque", 118_000, ""),
            hit(ID2, "I Am Impossible", "Lucy Bedroque", 180_000, ""),
            hit(ID2, "I Am Impossible", "Someone Else", 118_000, ""),
            hit(ID2, "I Am Impossible", "Lucy Bedroque", 118_000, "live"),
            hit(ID2, "Impossible", "Lucy Bedroque", 118_000, ""),
        ]});
        assert_eq!(
            same_recordings(&v, "i am impossible", "Lucy Bedroque", 118.4),
            [ID]
        );
    }

    #[test]
    fn engineers_of_the_songs_own_album() {
        let rel = |name: &str| json!({"type": "mastering", "artist": {"name": name}});
        let v = json!({"releases": [
            {"title": "Hits", "date": "2010", "relations": [rel("Al")]},
            {"title": "Album", "date": "2013-05"},
            {"title": "Album", "date": "2023", "relations": [rel("Later")]},
            {"title": "Album", "date": "2013-06", "relations": [
                rel("Bob"), {"type": "producer", "artist": {"name": "Jane"}}
            ]}
        ]});
        let names = |album| -> Vec<String> {
            album_engineers(&v, album)
                .into_iter()
                .map(|c| c.read.name)
                .collect()
        };
        assert_eq!(names(Some("album")), ["Bob"]);
        assert_eq!(names(None), ["Al"]);
    }

    #[test]
    fn credits_of_a_recording_and_its_work() {
        let v = json!({
            "relations": [
                {"type": "producer", "attributes": [], "artist": {"id": ID2, "name": "M8I"}},
                {"type": "performance", "work": {"relations": [
                    {"type": "composer", "attributes": [], "artist": {"id": ID, "name": "Jane"}},
                    {"type": "publishing", "artist": {"name": "Big Co"}}
                ]}},
                {"type": "free streaming", "url": {"resource": "https://x"}}
            ]
        });
        let credits = recording(&v);
        let got: Vec<(Role, &str)> = credits
            .iter()
            .map(|c| (c.read.role, c.read.name.as_str()))
            .collect();
        assert_eq!(got, [(Role::Producer, "M8I"), (Role::Composer, "Jane")]);
        assert_eq!(credits[0].mbid.as_deref(), Some(ID2));
    }
}
