//! Asks a site whether a listed artist page still exists, and whose name is
//! on it.
//!
//! MusicBrainz lists every address an artist has had on a site and rarely
//! marks the ones that went away, so a deleted profile looks like a second,
//! broken link, and an old name's profile like the same link twice. Only
//! sites with a plain, public answer are asked; the others' links are shown
//! as listed. An address is always built here from the page's number.

use std::time::Duration;

use murmur_core::names::tidy;
use reqwest::StatusCode;
use serde_json::Value;

const USER_AGENT: &str = concat!(
    "Murmur/",
    env!("CARGO_PKG_VERSION"),
    " (personal music player)"
);
/// The artist page waits for this, so a slow site is left for next time.
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    Tidal,
    Deezer,
    Apple,
}

/// An artist's page on one of these sites, however its address is written
/// (with or without the name in it, a country, `www.` or `/browse/`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SitePage {
    pub site: Site,
    pub id: u64,
    /// The store Apple's address names, "us" without one.
    country: String,
}

impl SitePage {
    pub fn read(raw: &str) -> Option<SitePage> {
        let u = url::Url::parse(raw.trim()).ok()?;
        let host = u.host_str()?.to_ascii_lowercase();
        let site = match host.strip_prefix("www.").unwrap_or(&host) {
            "tidal.com" | "listen.tidal.com" => Site::Tidal,
            "deezer.com" => Site::Deezer,
            "music.apple.com" | "itunes.apple.com" => Site::Apple,
            _ => return None,
        };
        let segs: Vec<&str> = u.path_segments()?.filter(|s| !s.is_empty()).collect();
        let at = segs.iter().position(|s| *s == "artist")?;
        let id = match &segs[at + 1..] {
            [id] | [_, id] => id.strip_prefix("id").unwrap_or(id),
            _ => return None,
        };
        let country = segs[0].to_ascii_lowercase();
        let named = site == Site::Apple
            && at == 1
            && country.len() == 2
            && country.chars().all(|c| c.is_ascii_lowercase());
        Some(SitePage {
            site,
            id: id.parse().ok().filter(|n| *n > 0)?,
            country: if named { country } else { "us".into() },
        })
    }

    /// The same for every way of writing the page's address.
    pub fn key(&self) -> String {
        let site = match self.site {
            Site::Tidal => "tidal",
            Site::Deezer => "deezer",
            Site::Apple => "apple",
        };
        format!("{site}:{}", self.id)
    }
}

/// What a site said about a page.
#[derive(Debug, Clone, PartialEq)]
pub enum Seen {
    Gone,
    /// It's there, under this name when the site gives one.
    There(Option<String>),
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    tidal: String,
    deezer: String,
    apple: String,
    soundcloud: String,
}

impl Default for Client {
    fn default() -> Client {
        Client::new(
            "https://tidal.com/",
            "https://api.deezer.com/",
            "https://itunes.apple.com/",
            "https://soundcloud.com/",
        )
    }
}

impl Client {
    fn new(tidal: &str, deezer: &str, apple: &str, soundcloud: &str) -> Client {
        Client {
            http: reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .timeout(TIMEOUT)
                .build()
                .expect("HTTP client builds"),
            tidal: tidal.into(),
            deezer: deezer.into(),
            apple: apple.into(),
            soundcloud: soundcloud.into(),
        }
    }

    /// One stand-in for all the sites, for tests.
    pub fn at(base: &str) -> Client {
        Client::new(
            &format!("{base}tidal/"),
            &format!("{base}deezer/"),
            &format!("{base}apple/"),
            &format!("{base}soundcloud/"),
        )
    }

    /// Who put up a SoundCloud song: the name and profile address SoundCloud
    /// gives for its link. `None` when it has no such song to show (deleted,
    /// private); an error when it couldn't be asked.
    pub async fn uploader(&self, song: &str) -> anyhow::Result<Option<(String, String)>> {
        let res = self
            .http
            .get(format!("{}oembed", self.soundcloud))
            .query(&[("format", "json"), ("url", song)])
            .send()
            .await?;
        let status = res.status();
        if matches!(status, StatusCode::NOT_FOUND | StatusCode::FORBIDDEN) {
            return Ok(None);
        }
        if !status.is_success() {
            anyhow::bail!("answered {status}");
        }
        let v: Value = res.json().await?;
        let url = v["author_url"].as_str().map(str::to_string);
        Ok(name(&v["author_name"]).zip(url))
    }

    /// An error is anything that isn't a clear answer (a refusal, a timeout):
    /// it says nothing about the page.
    pub async fn look(&self, p: &SitePage) -> anyhow::Result<Seen> {
        let id = p.id;
        let url = match p.site {
            Site::Tidal => format!("{}artist/{id}", self.tidal),
            Site::Deezer => format!("{}artist/{id}", self.deezer),
            Site::Apple => format!("{}{}/lookup?id={id}", self.apple, p.country),
        };
        let res = self.http.get(url).send().await?;
        let status = res.status();
        if p.site == Site::Tidal && matches!(status, StatusCode::NOT_FOUND | StatusCode::GONE) {
            return Ok(Seen::Gone);
        }
        if !status.is_success() {
            anyhow::bail!("answered {status}");
        }
        match p.site {
            Site::Tidal => Ok(Seen::There(page_name(&res.text().await?))),
            Site::Deezer => {
                let v: Value = res.json().await?;
                // Deezer answers 200 with "no data" (800) for a page it doesn't have.
                if v["error"]["code"] == 800 {
                    return Ok(Seen::Gone);
                }
                match name(&v["name"]) {
                    Some(n) => Ok(Seen::There(Some(n))),
                    None => anyhow::bail!("answered without a name"),
                }
            }
            // Nothing found only means that country's store doesn't have it.
            Site::Apple => {
                let v: Value = res.json().await?;
                Ok(Seen::There(name(&v["results"][0]["artistName"])))
            }
        }
    }
}

fn name(v: &Value) -> Option<String> {
    v.as_str().map(tidy).filter(|n| !n.is_empty())
}

/// The name a Tidal page gives itself (`<meta property="og:title" content="…"`).
fn page_name(html: &str) -> Option<String> {
    let rest = html.split_once("property=\"og:title\" content=\"")?.1;
    let raw = rest.split_once('"')?.0;
    let n = tidy(
        &raw.replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&#x27;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    );
    (!n.is_empty()).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_page_however_its_address_is_written() {
        let key = |u: &str| SitePage::read(u).map(|p| p.key());
        for u in [
            "https://tidal.com/artist/46272115",
            "https://tidal.com/artist/lucy-bedroque/46272115",
            "https://www.tidal.com/browse/artist/46272115/",
            "https://listen.tidal.com/artist/46272115?u",
        ] {
            assert_eq!(key(u).as_deref(), Some("tidal:46272115"), "{u}");
        }
        assert_eq!(
            key("https://itunes.apple.com/us/artist/id1734729660").as_deref(),
            Some("apple:1734729660")
        );
        assert_eq!(
            SitePage::read("https://music.apple.com/jp/artist/x/5")
                .unwrap()
                .country,
            "jp"
        );
        assert_eq!(
            key("https://www.deezer.com/en/artist/27").as_deref(),
            Some("deezer:27")
        );
        for u in [
            "https://tidal.com/album/1",
            "https://tidal.com/artist",
            "https://tidal.com/artist/x/y",
            "https://nottidal.com/artist/1",
            "https://open.spotify.com/artist/1",
        ] {
            assert_eq!(key(u), None, "{u}");
        }
    }

    #[test]
    fn reads_the_name_on_a_tidal_page() {
        assert_eq!(
            page_name(r#"<meta property="og:title" content="A &amp; B"/>"#).as_deref(),
            Some("A & B")
        );
        assert_eq!(page_name("<title>x</title>"), None);
    }
}
