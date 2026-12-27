//! MusicBrainz: who an artist is, their links, other names and genres.
//!
//! Only what MusicBrainz states is used. One request a second at most, for
//! the whole module (MusicBrainz's rule).

use std::time::Duration;

use murmur_core::names::{tidy, title_key};
use murmur_core::pages::{artist_id, Site};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_BASE: &str = "https://musicbrainz.org/ws/2/";
const USER_AGENT: &str = concat!(
    "Murmur/",
    env!("CARGO_PKG_VERSION"),
    " (personal music player)"
);
const TIMEOUT: Duration = Duration::from_secs(15);
const GAP: Duration = Duration::from_millis(1100);

/// A MusicBrainz ID: 36 characters of hex digits and dashes. Anything else
/// is never put into a link.
pub fn is_mbid(id: &str) -> bool {
    id.len() == 36
        && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
        && id.matches('-').count() == 4
}

/// MusicBrainz said it's busy (503).
#[derive(Debug)]
struct Busy;

impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MusicBrainz is busy; try again in a bit")
    }
}

impl std::error::Error for Busy {}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
    /// Pause before asking again when the service is busy.
    gap: Duration,
}

impl Client {
    pub fn new(base: &str) -> Client {
        Client {
            http: reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .timeout(TIMEOUT)
                .build()
                .expect("HTTP client builds"),
            base: base.to_string(),
            gap: if base == DEFAULT_BASE {
                GAP
            } else {
                Duration::ZERO
            },
        }
    }

    /// One GET, after waiting for our turn. `None` for 404. MusicBrainz
    /// answers 503 when it's busy: that's tried twice more, a little later.
    async fn get(&self, path: &str, query: &[(&str, &str)]) -> anyhow::Result<Option<Value>> {
        let mut tries = 0;
        loop {
            match self.request(path, query).await {
                Err(e) if e.is::<Busy>() && tries < 2 => {
                    tries += 1;
                    tokio::time::sleep(self.gap * 2 * tries).await;
                }
                r => return r,
            }
        }
    }

    async fn request(&self, path: &str, query: &[(&str, &str)]) -> anyhow::Result<Option<Value>> {
        // A stand-in in tests needs no turns.
        if self.base == DEFAULT_BASE {
            murmur_core::pacing::MUSICBRAINZ.wait().await;
        }
        let mut q: Vec<(&str, &str)> = query.to_vec();
        q.push(("fmt", "json"));
        let res = self
            .http
            .get(format!("{}{path}", self.base))
            .query(&q)
            .send()
            .await?;
        let status = res.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
            return Err(Busy.into());
        }
        if !status.is_success() {
            anyhow::bail!("MusicBrainz answered {status}");
        }
        Ok(Some(res.json().await?))
    }

    /// The artists MusicBrainz ties to a link (a SoundCloud profile, a YouTube channel).
    pub async fn artists_for_url(&self, url: &str) -> anyhow::Result<Vec<String>> {
        let v = self
            .get("url", &[("resource", url), ("inc", "artist-rels")])
            .await?;
        Ok(v.map(|v| url_artists(&v)).unwrap_or_default())
    }

    /// Artists whose name or an alias is this name.
    pub async fn search(&self, name: &str) -> anyhow::Result<Vec<Candidate>> {
        let p = phrase(name);
        let query = format!("artist:{p} OR alias:{p}");
        let v = self
            .get("artist", &[("query", query.as_str()), ("limit", "10")])
            .await?;
        Ok(v.map(|v| candidates(&v)).unwrap_or_default())
    }

    /// Artists for a name the user is typing: MusicBrainz's own
    /// ranking over names and aliases, best first.
    pub async fn find(&self, text: &str) -> anyhow::Result<Vec<Found>> {
        let words = words(text);
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let p = phrase(text.trim());
        // The whole name as typed ranks first; the words find the rest.
        let query = format!("artist:{p} OR alias:{p} OR ({words})");
        let v = self
            .get("artist", &[("query", query.as_str()), ("limit", "8")])
            .await?;
        Ok(v.map(|v| found(&v)).unwrap_or_default())
    }

    /// Whether any of these titles is one of the artist's recordings.
    pub async fn has_recording(&self, mbid: &str, titles: &[String]) -> anyhow::Result<bool> {
        if !is_mbid(mbid) || titles.is_empty() {
            return Ok(false);
        }
        let ors: Vec<String> = titles
            .iter()
            .take(25)
            .map(|t| format!("recording:{}", phrase(t)))
            .collect();
        let query = format!("arid:{mbid} AND ({})", ors.join(" OR "));
        let v = self
            .get("recording", &[("query", query.as_str()), ("limit", "100")])
            .await?;
        let found: Vec<String> = v
            .as_ref()
            .and_then(|v| v.get("recordings"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|r| credits_artist(r, mbid))
            .filter_map(|r| r.get("title").and_then(Value::as_str))
            .map(title_key)
            .collect();
        Ok(titles
            .iter()
            .any(|t| !title_key(t).is_empty() && found.contains(&title_key(t))))
    }

    pub async fn artist(&self, mbid: &str) -> anyhow::Result<Option<MbArtist>> {
        if !is_mbid(mbid) {
            anyhow::bail!("not a MusicBrainz ID");
        }
        let v = self
            .get(
                &format!("artist/{mbid}"),
                &[("inc", "aliases+artist-rels+url-rels+genres")],
            )
            .await?;
        Ok(v.and_then(|v| parse_artist(&v)))
    }
}

fn credits_artist(recording: &Value, mbid: &str) -> bool {
    recording
        .get("artist-credit")
        .and_then(Value::as_array)
        .is_some_and(|a| {
            a.iter().any(|c| {
                c.get("artist")
                    .and_then(|a| a.get("id"))
                    .and_then(Value::as_str)
                    == Some(mbid)
            })
        })
}

/// Typed words as Lucene terms, every one needed; anything special to
/// Lucene is dropped.
fn words(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric() || matches!(c, '\'' | '.' | '_'))
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .take(10)
        .map(|w| format!("+{w}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A Lucene phrase: quotes and backslashes escaped, nothing else special.
fn phrase(s: &str) -> String {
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

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k)
        .and_then(Value::as_str)
        .map(tidy)
        .filter(|x| !x.is_empty())
}

pub fn url_artists(v: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in v
        .get("relations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if r.get("ended").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        if let Some(id) = r.get("artist").and_then(|a| s(a, "id")) {
            if is_mbid(&id) && !out.contains(&id) {
                out.push(id);
            }
        }
    }
    out
}

/// An artist a name search found.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub id: String,
    /// Its name and every alias.
    pub names: Vec<String>,
}

pub fn candidates(v: &Value) -> Vec<Candidate> {
    v.get("artists")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let id = s(a, "id").filter(|i| is_mbid(i))?;
            let mut names: Vec<String> = s(a, "name").into_iter().collect();
            for al in a
                .get("aliases")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                names.extend(s(al, "name"));
            }
            Some(Candidate { id, names })
        })
        .collect()
}

/// An artist shown in the "same artist" picker.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Found {
    pub id: String,
    pub name: String,
    /// MusicBrainz's note telling same-named artists apart.
    pub disambiguation: Option<String>,
    /// "Person", "Group", …
    pub kind: Option<String>,
    pub country: Option<String>,
}

pub fn found(v: &Value) -> Vec<Found> {
    v.get("artists")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| {
            Some(Found {
                id: s(a, "id").filter(|i| is_mbid(i))?,
                name: s(a, "name")?,
                disambiguation: s(a, "disambiguation"),
                kind: s(a, "type"),
                country: s(a, "country"),
            })
        })
        .collect()
}

/// Another artist tied to this one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tie {
    pub id: String,
    pub name: String,
}

/// A link on the artist's page, named by its site.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MbArtist {
    pub id: String,
    pub name: String,
    /// MusicBrainz's note telling same-named artists apart.
    pub disambiguation: Option<String>,
    /// Most voted first.
    pub genres: Vec<String>,
    /// "Artist name" or untyped aliases still in use (not legal names or search hints).
    pub aliases: Vec<String>,
    /// "Artist name" aliases that ended: names it used to go by.
    pub old_aliases: Vec<String>,
    /// The artist this one was renamed into, if any.
    pub renamed_into: Vec<Tie>,
    /// Artists renamed into this one: its old names.
    pub renamed_from: Vec<Tie>,
    /// Other acts of the same person ("is person").
    pub aka: Vec<Tie>,
    /// YouTube channel IDs: (ID, whether the link is to YouTube Music).
    pub youtube: Vec<(String, bool)>,
    /// SoundCloud profile names.
    pub soundcloud: Vec<String>,
    pub links: Vec<Link>,
    /// Links MusicBrainz says are no longer the artist's.
    pub ended: Vec<String>,
}

/// How many genres are shown at most.
const MAX_GENRES: usize = 5;

pub fn parse_artist(v: &Value) -> Option<MbArtist> {
    let id = s(v, "id").filter(|i| is_mbid(i))?;
    let mut a = MbArtist {
        id,
        name: s(v, "name")?,
        disambiguation: s(v, "disambiguation"),
        ..Default::default()
    };
    let mut genres: Vec<(i64, String)> = v
        .get("genres")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|g| {
            let n = g.get("count").and_then(Value::as_i64).unwrap_or(0);
            (n > 0)
                .then(|| s(g, "name"))
                .flatten()
                .map(|name| (n, name))
        })
        .collect();
    genres.sort_by(|x, y| y.0.cmp(&x.0).then(x.1.cmp(&y.1)));
    a.genres = genres.into_iter().take(MAX_GENRES).map(|g| g.1).collect();

    for al in v
        .get("aliases")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        // Names the artist went by: "Artist name" aliases, and aliases with
        // no type (MusicBrainz often leaves it empty). Never legal names,
        // search hints or other kinds.
        match al.get("type").and_then(Value::as_str) {
            None | Some("Artist name") => {}
            Some(_) => continue,
        }
        let Some(n) = s(al, "name") else { continue };
        if n == a.name {
            continue;
        }
        let ended = al.get("ended").and_then(Value::as_bool) == Some(true)
            || al
                .get("end")
                .and_then(Value::as_str)
                .is_some_and(|e| !e.is_empty());
        let list = if ended {
            &mut a.old_aliases
        } else {
            &mut a.aliases
        };
        if !list.contains(&n) {
            list.push(n);
        }
    }

    for r in v
        .get("relations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let kind = r.get("type").and_then(Value::as_str).unwrap_or("");
        let backward = r.get("direction").and_then(Value::as_str) == Some("backward");
        match r.get("target-type").and_then(Value::as_str) {
            Some("artist") => {
                let Some(t) = r.get("artist").and_then(|t| {
                    Some(Tie {
                        id: s(t, "id").filter(|i| is_mbid(i))?,
                        name: s(t, "name")?,
                    })
                }) else {
                    continue;
                };
                let list = match kind {
                    "artist rename" if backward => &mut a.renamed_from,
                    "artist rename" => &mut a.renamed_into,
                    "is person" => &mut a.aka,
                    _ => continue,
                };
                if !list.contains(&t) {
                    list.push(t);
                }
            }
            Some("url") => {
                let Some(u) = r.get("url").and_then(|u| s(u, "resource")) else {
                    continue;
                };
                if r.get("ended").and_then(Value::as_bool) == Some(true) {
                    a.ended.push(u);
                    continue;
                }
                add_url(&mut a, kind, &u);
            }
            _ => {}
        }
    }
    Some(a)
}

/// What a link is: one of the artist's pages on the sites Murmur plays from,
/// or a link to show.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkKind {
    MusicBrainz(String),
    Youtube { channel: String, music: bool },
    Soundcloud(String),
    Other(Link),
}

/// Reads a link. `kind` is MusicBrainz's link type, when it has one.
pub fn read_link(kind: &str, raw: &str) -> Option<LinkKind> {
    let u = url::Url::parse(raw.trim()).ok()?;
    if !matches!(u.scheme(), "https" | "http") {
        return None;
    }
    let host = u.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    let host = host.strip_prefix("m.").unwrap_or(&host).to_string();
    let segs: Vec<&str> = u
        .path_segments()
        .map(|s| s.filter(|x| !x.is_empty()).collect())
        .unwrap_or_default();
    match (host.as_str(), segs.as_slice()) {
        ("musicbrainz.org", ["artist", id, ..]) if is_mbid(id) => {
            return Some(LinkKind::MusicBrainz(id.to_ascii_lowercase()))
        }
        ("music.youtube.com" | "youtube.com", ["channel", id]) => {
            if let Ok(id) = artist_id(Site::Youtube, id) {
                return Some(LinkKind::Youtube {
                    channel: id,
                    music: host == "music.youtube.com",
                });
            }
        }
        ("soundcloud.com", [name]) => {
            if let Ok(id) = artist_id(Site::Soundcloud, name) {
                return Some(LinkKind::Soundcloud(id));
            }
        }
        _ => {}
    }
    if u.scheme() != "https" && kind.is_empty() {
        // Links the user adds must be https.
        return None;
    }
    let label = site_label(&host).map(str::to_string).or_else(|| {
        (kind == "official homepage" || kind.is_empty()).then(|| {
            if kind.is_empty() {
                host.clone()
            } else {
                "Website".to_string()
            }
        })
    })?;
    Some(LinkKind::Other(Link {
        label,
        url: u.to_string(),
    }))
}

fn add_url(a: &mut MbArtist, kind: &str, u: &str) {
    match read_link(kind, u) {
        Some(LinkKind::Youtube { channel, music }) => {
            if let Some(e) = a.youtube.iter_mut().find(|(c, _)| *c == channel) {
                e.1 |= music;
            } else {
                a.youtube.push((channel, music));
            }
        }
        Some(LinkKind::Soundcloud(n)) => {
            if !a.soundcloud.contains(&n) {
                a.soundcloud.push(n);
            }
        }
        Some(LinkKind::Other(l)) if !a.links.iter().any(|x| x.url == l.url) => {
            a.links.push(l);
        }
        _ => {}
    }
}

/// The sites whose links are worth showing, by name.
fn site_label(host: &str) -> Option<&'static str> {
    let ends = |d: &str| host == d || host.ends_with(&format!(".{d}"));
    Some(if ends("bandcamp.com") {
        "Bandcamp"
    } else if ends("instagram.com") {
        "Instagram"
    } else if ends("twitter.com") || ends("x.com") {
        "X"
    } else if ends("tiktok.com") {
        "TikTok"
    } else if ends("spotify.com") {
        "Spotify"
    } else if host == "music.apple.com" || host == "itunes.apple.com" {
        "Apple Music"
    } else if ends("discogs.com") {
        "Discogs"
    } else if ends("wikidata.org") {
        "Wikidata"
    } else if ends("wikipedia.org") {
        "Wikipedia"
    } else if ends("last.fm") {
        "Last.fm"
    } else if ends("genius.com") {
        "Genius"
    } else if ends("facebook.com") {
        "Facebook"
    } else if ends("deezer.com") {
        "Deezer"
    } else if ends("tidal.com") {
        "Tidal"
    } else if ends("patreon.com") {
        "Patreon"
    } else if ends("twitch.tv") {
        "Twitch"
    } else if ends("youtube.com") {
        "YouTube"
    } else if ends("soundcloud.com") {
        "SoundCloud"
    } else if ends("audiomack.com") {
        "Audiomack"
    } else if ends("threads.net") {
        "Threads"
    } else if ends("bsky.app") {
        "Bluesky"
    } else {
        return None;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const A: &str = "11111111-1111-1111-1111-111111111111";
    const B: &str = "22222222-2222-2222-2222-222222222222";
    const C: &str = "33333333-3333-3333-3333-333333333333";

    #[test]
    fn reads_an_artist() {
        let v = json!({
            "id": A, "name": "alyx trick", "disambiguation": "rapper",
            "genres": [{"name": "rage", "count": 2}, {"name": "digicore", "count": 5}, {"name": "pop", "count": 0}],
            "aliases": [
                {"name": "trustt", "type": "Artist name", "ended": true},
                {"name": "alyxtrick", "type": "Artist name", "ended": false},
                {"name": "Jane Doe", "type": "Legal name"},
                {"name": "alix", "type": "Search hint"},
                {"name": "truu", "type": null}
            ],
            "relations": [
                {"type": "artist rename", "target-type": "artist", "direction": "backward", "artist": {"id": B, "name": "trustt"}},
                {"type": "is person", "target-type": "artist", "direction": "forward", "artist": {"id": C, "name": "side act"}},
                {"type": "member of band", "target-type": "artist", "direction": "forward", "artist": {"id": C, "name": "band"}},
                {"type": "soundcloud", "target-type": "url", "url": {"resource": "https://soundcloud.com/alyxtrick"}},
                {"type": "youtube", "target-type": "url", "url": {"resource": "https://www.youtube.com/channel/UCaaaaaaaaaaaaaaaaaaaaaa"}},
                {"type": "streaming", "target-type": "url", "url": {"resource": "https://music.youtube.com/channel/UCaaaaaaaaaaaaaaaaaaaaaa"}},
                {"type": "bandcamp", "target-type": "url", "url": {"resource": "https://alyx.bandcamp.com/"}},
                {"type": "social network", "target-type": "url", "ended": true, "url": {"resource": "https://twitter.com/old"}},
                {"type": "official homepage", "target-type": "url", "url": {"resource": "https://alyx.example/"}},
                {"type": "other databases", "target-type": "url", "url": {"resource": "https://rateyourmusic.com/artist/x"}}
            ]
        });
        let a = parse_artist(&v).unwrap();
        assert_eq!(a.name, "alyx trick");
        assert_eq!(a.genres, ["digicore", "rage"]);
        assert_eq!(a.aliases, ["alyxtrick", "truu"]);
        assert_eq!(a.old_aliases, ["trustt"]);
        assert_eq!(a.renamed_from[0].name, "trustt");
        assert!(a.renamed_into.is_empty());
        assert_eq!(a.aka.len(), 1);
        assert_eq!(a.aka[0].name, "side act");
        assert_eq!(a.soundcloud, ["alyxtrick"]);
        assert_eq!(a.youtube, [("UCaaaaaaaaaaaaaaaaaaaaaa".to_string(), true)]);
        let labels: Vec<&str> = a.links.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(labels, ["Bandcamp", "Website"]);
        assert_eq!(a.ended, ["https://twitter.com/old"]);
    }

    #[test]
    fn reads_links_the_owner_adds() {
        assert_eq!(
            read_link("", &format!("https://musicbrainz.org/artist/{A}")),
            Some(LinkKind::MusicBrainz(A.into()))
        );
        assert_eq!(
            read_link("", "https://soundcloud.com/Otuka"),
            Some(LinkKind::Soundcloud("otuka".into()))
        );
        assert_eq!(
            read_link("", "https://soundcloud.com/otuka/song"),
            Some(LinkKind::Other(Link {
                label: "SoundCloud".into(),
                url: "https://soundcloud.com/otuka/song".into()
            }))
        );
        assert!(matches!(
            read_link(
                "",
                "https://music.youtube.com/channel/UCaaaaaaaaaaaaaaaaaaaaaa"
            ),
            Some(LinkKind::Youtube { music: true, .. })
        ));
        assert_eq!(
            read_link("", "https://example.org/x"),
            Some(LinkKind::Other(Link {
                label: "example.org".into(),
                url: "https://example.org/x".into()
            }))
        );
        assert_eq!(read_link("", "http://example.org/x"), None);
        assert_eq!(read_link("", "javascript:alert(1)"), None);
        assert_eq!(read_link("", "not a link"), None);
    }

    #[test]
    fn url_lookups_and_candidates() {
        let v = json!({"relations": [
            {"artist": {"id": A, "name": "x"}},
            {"artist": {"id": A, "name": "x"}},
            {"artist": {"id": B, "name": "y"}, "ended": true}
        ]});
        assert_eq!(url_artists(&v), [A]);
        let c = candidates(
            &json!({"artists": [{"id": A, "name": "Otuka", "aliases": [{"name": "OTK"}]}, {"id": "bad", "name": "x"}]}),
        );
        assert_eq!(
            c,
            [Candidate {
                id: A.into(),
                names: vec!["Otuka".into(), "OTK".into()]
            }]
        );
    }
}
