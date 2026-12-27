//! Discogs: a backup for the links and other names MusicBrainz doesn't have
//! .
//!
//! An artist is only ever asked for by their Discogs ID, which comes from a
//! link MusicBrainz or the user gives. Discogs is never searched by name.
//! Asking by ID needs no account; Discogs allows 25 such requests a minute.

use std::time::Duration;

use murmur_core::names::tidy;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_BASE: &str = "https://api.discogs.com/";
const USER_AGENT: &str = concat!(
    "Murmur/",
    env!("CARGO_PKG_VERSION"),
    " (personal music player)"
);
const TIMEOUT: Duration = Duration::from_secs(15);

/// Another act of the same person, as Discogs lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alias {
    pub id: u64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DiscogsArtist {
    pub id: u64,
    pub name: String,
    /// Addresses as Discogs has them, `https` where they were `http`.
    pub urls: Vec<String>,
    pub aliases: Vec<Alias>,
}

/// The Discogs artist a link names: `discogs.com/artist/123-Name`, also with
/// a language in front (`/de/artist/123`).
pub fn artist_id(raw: &str) -> Option<u64> {
    let u = url::Url::parse(raw.trim()).ok()?;
    let host = u.host_str()?.to_ascii_lowercase();
    if host != "discogs.com" && !host.ends_with(".discogs.com") {
        return None;
    }
    let segs: Vec<&str> = u.path_segments()?.filter(|s| !s.is_empty()).collect();
    let id = match segs.as_slice() {
        ["artist", id, ..] => id,
        [lang, "artist", id, ..] if lang.len() <= 5 => id,
        _ => return None,
    };
    let digits: String = id.chars().take_while(char::is_ascii_digit).collect();
    let rest = &id[digits.len()..];
    if !rest.is_empty() && !rest.starts_with('-') {
        return None;
    }
    digits.parse().ok().filter(|n| *n > 0)
}

pub fn page(id: u64) -> String {
    format!("https://www.discogs.com/artist/{id}")
}

/// Discogs numbers artists who share a name, "Otuka (2)": the name alone.
fn plain_name(s: &str) -> String {
    let s = tidy(s);
    if let Some((name, n)) = s.strip_suffix(')').and_then(|x| x.rsplit_once(" (")) {
        if !name.trim().is_empty() && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
            return name.trim().to_string();
        }
    }
    s
}

pub fn parse_artist(v: &Value) -> Option<DiscogsArtist> {
    let id = v.get("id")?.as_u64()?;
    let list = |k: &str| {
        v.get(k)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let mut a = DiscogsArtist {
        id,
        name: plain_name(v.get("name")?.as_str()?),
        ..Default::default()
    };
    for u in list("urls") {
        let Some(u) = u.as_str().map(str::trim) else {
            continue;
        };
        let u = match u.strip_prefix("http://") {
            Some(rest) => format!("https://{rest}"),
            None => u.to_string(),
        };
        if u.starts_with("https://") && !a.urls.contains(&u) {
            a.urls.push(u);
        }
    }
    for al in list("aliases") {
        let (Some(id), Some(name)) = (
            al.get("id").and_then(Value::as_u64),
            al.get("name").and_then(Value::as_str).map(plain_name),
        ) else {
            continue;
        };
        if id != a.id && !name.is_empty() && !a.aliases.iter().any(|x| x.id == id) {
            a.aliases.push(Alias { id, name });
        }
    }
    Some(a)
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
            base: base.to_string(),
        }
    }

    /// `None` when Discogs has no such artist.
    pub async fn artist(&self, id: u64) -> anyhow::Result<Option<DiscogsArtist>> {
        // A stand-in in tests needs no turns.
        if self.base == DEFAULT_BASE {
            murmur_core::pacing::DISCOGS.wait().await;
        }
        let res = self
            .http
            .get(format!("{}artists/{id}", self.base))
            .send()
            .await?;
        let status = res.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            anyhow::bail!("Discogs answered {status}");
        }
        Ok(parse_artist(&res.json().await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_artist_links() {
        for ok in [
            "https://www.discogs.com/artist/108713",
            "https://www.discogs.com/artist/108713-Nickelback",
            "https://discogs.com/de/artist/108713-Nickelback?x=1",
        ] {
            assert_eq!(artist_id(ok), Some(108713), "{ok}");
        }
        for bad in [
            "https://www.discogs.com/release/108713",
            "https://www.discogs.com/artist/abc",
            "https://www.discogs.com/artist/0",
            "https://www.discogs.com/artist/12abc",
            "https://notdiscogs.com/artist/1",
        ] {
            assert_eq!(artist_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_an_artist() {
        let a = parse_artist(&json!({
            "id": 7, "name": "Otuka (2)", "realname": "Jane Doe", "namevariations": ["OTK"],
            "urls": ["http://otuka.bandcamp.com", "https://otuka.bandcamp.com", " ", "ftp://x"],
            "aliases": [{"id": 8, "name": "Side Act (12)"}, {"id": 7, "name": "Otuka"}, {"name": "no id"}]
        }))
        .unwrap();
        assert_eq!(a.name, "Otuka");
        assert_eq!(a.urls, ["https://otuka.bandcamp.com"]);
        assert_eq!(
            a.aliases,
            [Alias {
                id: 8,
                name: "Side Act".into()
            }]
        );
        assert_eq!(plain_name("Sunn O)))"), "Sunn O)))");
        assert_eq!(plain_name("Blink (live)"), "Blink (live)");
        assert_eq!(parse_artist(&json!({"message": "x"})), None);
    }
}
