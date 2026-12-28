//! Where candidates come from, and reading their answers.
//!
//! - The song's own page, read again by yt-dlp (its link never changes).
//! - MusicBrainz recordings and releases (one request a second at most,
//!   Murmur's own user agent), with covers from the Cover Art Archive.
//!
//! Every link asked for is built here from a checked ID or from a link
//! `source_url::clean` accepted: nothing from a request is passed on as is.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use murmur_core::module::BoxFuture;
use murmur_core::names::{self, tidy};
use murmur_core::process::hide_window;
use murmur_core::source_url::{self, Site};
use murmur_core::tools::Tool;
use murmur_core::tracks::tidy_date;
use murmur_core::Tools;
use serde_json::Value;

use crate::candidate::Candidate;

pub const MB_BASE: &str = "https://musicbrainz.org/ws/2/";
const USER_AGENT: &str = concat!(
    "Murmur/",
    env!("CARGO_PKG_VERSION"),
    " (personal music player)"
);
const TIMEOUT: Duration = Duration::from_secs(15);
const YT_DLP_TIMEOUT: Duration = Duration::from_secs(60);
const MB_GAP: Duration = Duration::from_millis(1100);
/// Largest catalog answer read.
const MAX_JSON: usize = 4 * 1024 * 1024;

/// What the module asks the outside world. Tests answer from saved files.
pub trait Sources: Send + Sync {
    /// yt-dlp's details for one song page (no audio).
    fn page(&self, url: String) -> BoxFuture<'_, anyhow::Result<Value>>;
    /// yt-dlp's flat listing of a release page (titles and lengths), or of a
    /// search (`ytsearch5:…`, `scsearch5:…`).
    fn listing(&self, url: String) -> BoxFuture<'_, anyhow::Result<Value>>;
    /// One MusicBrainz request (`path` under ws/2). `None` for 404.
    fn musicbrainz(
        &self,
        path: String,
        query: Vec<(String, String)>,
    ) -> BoxFuture<'_, anyhow::Result<Option<Value>>>;
    /// Whether a picture link answers with a picture.
    fn exists(&self, url: String) -> BoxFuture<'_, bool>;
    /// One YouTube Music catalog search (the request body from
    /// `ytmusic::body`).
    fn ytmusic(&self, body: Value) -> BoxFuture<'_, anyhow::Result<Value>>;
    /// A picture's bytes (https only, at most `samecover::MAX_PICTURE`).
    /// `None` when it isn't there or isn't a picture.
    fn picture(&self, url: String) -> BoxFuture<'_, Option<Vec<u8>>>;
    /// A public JSON answer (iTunes, Deezer). `url` is one of this module's
    /// own fixed bases; `None` for 404.
    fn web_json(
        &self,
        url: String,
        query: Vec<(String, String)>,
    ) -> BoxFuture<'_, anyhow::Result<Option<Value>>>;
    /// What a song's site says about a link (its public oEmbed answer: a
    /// title and a name, very light). `url` was cleaned by `source_url`.
    fn seen(&self, url: String) -> BoxFuture<'_, anyhow::Result<Seen>>;
    /// yt-dlp opening the song's page and finding something to play. The
    /// error is the site's own words.
    fn playable(&self, url: String) -> BoxFuture<'_, anyhow::Result<()>>;
}

/// The site's short answer about a link.
#[derive(Debug, Clone, PartialEq)]
pub enum Seen {
    Up {
        title: Option<String>,
        author: Option<String>,
    },
    /// It has nothing there, or won't say (private, embedding turned off).
    /// Not proof on its own.
    No,
}

pub const YOUTUBE_OEMBED: &str = "https://www.youtube.com/oembed";
pub const SOUNDCLOUD_OEMBED: &str = "https://soundcloud.com/oembed";

/// Where to ask about a link; `None` for one that can't be asked about.
fn oembed(url: &str) -> Option<(&'static str, String)> {
    let c = source_url::clean(url).ok()?;
    match c.site {
        Site::Youtube | Site::YoutubeMusic => Some((
            YOUTUBE_OEMBED,
            format!("https://www.youtube.com/watch?v={}", c.source_id?),
        )),
        Site::Soundcloud => Some((SOUNDCLOUD_OEMBED, c.url)),
    }
}

pub struct Live {
    http: reqwest::Client,
    tools: Arc<Tools>,
}

impl Live {
    pub fn new(tools: Arc<Tools>) -> Live {
        Live {
            http: reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .timeout(TIMEOUT)
                .build()
                .expect("HTTP client builds"),
            tools,
        }
    }

    fn yt_dlp_path(&self) -> anyhow::Result<PathBuf> {
        self.tools
            .find(Tool::YtDlp, None)
            .map(|l| l.path)
            .map_err(|e| anyhow::anyhow!(e))
    }

    async fn yt_dlp(&self, args: Vec<OsString>) -> anyhow::Result<Value> {
        let path = self.yt_dlp_path()?;
        let mut cmd = tokio::process::Command::new(&path);
        cmd.args(args)
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUTF8", "1")
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true);
        hide_window(&mut cmd);
        let out = tokio::time::timeout(YT_DLP_TIMEOUT, cmd.output())
            .await
            .map_err(|_| anyhow::anyhow!("the site took too long to answer"))?
            .map_err(|e| anyhow::anyhow!("yt-dlp could not be started: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let line = err
                .lines()
                .rev()
                .find(|l| l.contains("ERROR"))
                .map(|l| l.trim().trim_start_matches("ERROR:").trim().to_string())
                .unwrap_or_else(|| format!("yt-dlp exited with {}", out.status));
            self.tools.yt_dlp_failed(&path, &line);
            anyhow::bail!("{line}");
        }
        serde_json::from_slice(&out.stdout)
            .map_err(|e| anyhow::anyhow!("yt-dlp printed something that isn't JSON: {e}"))
    }
}

fn base_args() -> Vec<OsString> {
    [
        "--ignore-config",
        "--no-colors",
        "--no-warnings",
        "--encoding",
        "utf-8",
    ]
    .into_iter()
    .map(OsString::from)
    .collect()
}

impl Sources for Live {
    fn page(&self, url: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move {
            let mut a = base_args();
            for x in [
                "--skip-download",
                "--no-playlist",
                "--ignore-no-formats-error",
                "--extractor-args",
                "soundcloud:formats=none",
                "--dump-single-json",
                "--",
            ] {
                a.push(x.into());
            }
            a.push(url.into());
            self.yt_dlp(a).await
        })
    }

    fn listing(&self, url: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        Box::pin(async move {
            let mut a = base_args();
            for x in [
                "--flat-playlist",
                "--playlist-end",
                "200",
                "--dump-single-json",
                "--",
            ] {
                a.push(x.into());
            }
            a.push(url.into());
            self.yt_dlp(a).await
        })
    }

    fn musicbrainz(
        &self,
        path: String,
        query: Vec<(String, String)>,
    ) -> BoxFuture<'_, anyhow::Result<Option<Value>>> {
        Box::pin(async move {
            let mut tries = 0;
            loop {
                murmur_core::pacing::MUSICBRAINZ.wait().await;
                let mut q = query.clone();
                q.push(("fmt".into(), "json".into()));
                let res = self
                    .http
                    .get(format!("{MB_BASE}{path}"))
                    .query(&q)
                    .send()
                    .await?;
                let status = res.status();
                if status == reqwest::StatusCode::NOT_FOUND {
                    return Ok(None);
                }
                if status == reqwest::StatusCode::SERVICE_UNAVAILABLE && tries < 2 {
                    tries += 1;
                    tokio::time::sleep(MB_GAP * 2 * tries).await;
                    continue;
                }
                if !status.is_success() {
                    anyhow::bail!("MusicBrainz answered {status}");
                }
                return Ok(Some(res.json().await?));
            }
        })
    }

    fn web_json(
        &self,
        url: String,
        query: Vec<(String, String)>,
    ) -> BoxFuture<'_, anyhow::Result<Option<Value>>> {
        Box::pin(async move {
            let res = self.http.get(&url).query(&query).send().await?;
            let status = res.status();
            if status == reqwest::StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !status.is_success() {
                anyhow::bail!("it answered {status}");
            }
            let bytes = res.bytes().await?;
            if bytes.len() > MAX_JSON {
                anyhow::bail!("the answer was larger than expected");
            }
            Ok(Some(serde_json::from_slice(&bytes)?))
        })
    }

    fn seen(&self, url: String) -> BoxFuture<'_, anyhow::Result<Seen>> {
        Box::pin(async move {
            let Some((ask, link)) = oembed(&url) else {
                anyhow::bail!("not a link that can be asked about");
            };
            let res = self
                .http
                .get(ask)
                .query(&[("format", "json"), ("url", link.as_str())])
                .send()
                .await?;
            let status = res.status().as_u16();
            match status {
                200 => {
                    let v: Value = res.json().await?;
                    Ok(Seen::Up {
                        title: s(&v, "title"),
                        author: s(&v, "author_name"),
                    })
                }
                400 | 401 | 403 | 404 | 410 => Ok(Seen::No),
                _ => anyhow::bail!("it answered {status}"),
            }
        })
    }

    fn playable(&self, url: String) -> BoxFuture<'_, anyhow::Result<()>> {
        Box::pin(async move {
            let mut a = base_args();
            // No format picked: a missing one says nothing about the song.
            for x in ["--no-playlist", "--dump-single-json", "--"] {
                a.push(x.into());
            }
            a.push(url.into());
            self.yt_dlp(a).await.map(|_| ())
        })
    }

    fn ytmusic(&self, body: Value) -> BoxFuture<'_, anyhow::Result<Value>> {
        use crate::ytmusic::{CLIENT_VERSION, SEARCH, USER_AGENT};
        Box::pin(async move {
            let res = self
                .http
                .post(SEARCH)
                .header("User-Agent", USER_AGENT)
                .header("Origin", "https://music.youtube.com")
                .header("X-YouTube-Client-Name", "67")
                .header("X-YouTube-Client-Version", CLIENT_VERSION)
                .json(&body)
                .send()
                .await?;
            let status = res.status();
            if !status.is_success() {
                anyhow::bail!("it answered {status}");
            }
            let bytes = res.bytes().await?;
            if bytes.len() > MAX_JSON {
                anyhow::bail!("the answer was larger than expected");
            }
            Ok(serde_json::from_slice(&bytes)?)
        })
    }

    fn picture(&self, url: String) -> BoxFuture<'_, Option<Vec<u8>>> {
        Box::pin(async move {
            if !url.starts_with("https://") {
                return None;
            }
            let res = self.http.get(&url).send().await.ok()?;
            let is_picture = res
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_none_or(|t| t.starts_with("image/"));
            if !res.status().is_success()
                || !is_picture
                || res
                    .content_length()
                    .is_some_and(|n| n as usize > crate::samecover::MAX_PICTURE)
            {
                return None;
            }
            let bytes = res.bytes().await.ok()?;
            (bytes.len() <= crate::samecover::MAX_PICTURE).then(|| bytes.to_vec())
        })
    }

    fn exists(&self, url: String) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            match self.http.head(&url).send().await {
                Ok(r) => {
                    r.status().is_success()
                        && r.headers()
                            .get(reqwest::header::CONTENT_TYPE)
                            .and_then(|v| v.to_str().ok())
                            .is_none_or(|t| t.starts_with("image/"))
                }
                Err(_) => false,
            }
        })
    }
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k)
        .and_then(Value::as_str)
        .map(tidy)
        .filter(|x| !x.is_empty())
}

/// A MusicBrainz ID: 36 characters of hex digits and dashes.
pub fn is_mbid(id: &str) -> bool {
    id.len() == 36
        && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
        && id.matches('-').count() == 4
}

/// A Lucene phrase: quotes and backslashes escaped, nothing else special.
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

/// A title for searching: no video words, no "(feat. …)"/"(prod. …)" parts.
pub fn search_title(title: &str) -> String {
    let mut t = names::strip_video_words(title);
    for (inner, whole) in names::bracket_groups(&t.clone()) {
        let lower = inner.to_ascii_lowercase();
        if ["feat", "ft", "prod", "with", "w/"]
            .iter()
            .any(|w| lower.starts_with(w))
        {
            t = t.replacen(whole, " ", 1);
        }
    }
    let lower = t.to_ascii_lowercase();
    if let Some(i) = lower.find(" prod. ").or_else(|| lower.find(" feat. ")) {
        t.truncate(i);
    }
    tidy(&t)
}

/// MusicBrainz's release type, as Murmur's kinds; with the extra words.
pub fn mb_kind(group: Option<&Value>) -> (Option<String>, Option<String>) {
    let Some(g) = group else { return (None, None) };
    let kind = match s(g, "primary-type").as_deref() {
        Some("Album") => Some("album".to_string()),
        Some("EP") => Some("ep".to_string()),
        Some("Single") => Some("single".to_string()),
        _ => None,
    };
    let extra: Vec<String> = g
        .get("secondary-types")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(str::to_string))
        .collect();
    (kind, (!extra.is_empty()).then(|| extra.join(", ")))
}

/// Each credited artist's own (current) name, as credits do.
pub fn mb_artists(credit: Option<&Value>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in credit.and_then(Value::as_array).into_iter().flatten() {
        let name = c
            .get("artist")
            .and_then(|a| s(a, "name"))
            .or_else(|| s(c, "name"));
        if let Some(n) = name {
            if !out.iter().any(|x| names::compact(x) == names::compact(&n)) {
                out.push(n);
            }
        }
    }
    out
}

pub fn cover_art(release_id: &str) -> String {
    format!("https://coverartarchive.org/release/{release_id}/front-500")
}

/// Releases a candidate list keeps per recording, official ones first.
const RELEASES_PER_RECORDING: usize = 4;

/// Candidates from a MusicBrainz recording search: one per recording and
/// release (a recording on no release is one candidate with no album).
pub fn parse_recordings(v: &Value) -> Vec<Candidate> {
    let mut out = Vec::new();
    for r in v
        .get("recordings")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(rid) = s(r, "id").filter(|i| is_mbid(i)) else {
            continue;
        };
        let Some(title) = s(r, "title") else { continue };
        let artists = mb_artists(r.get("artist-credit"));
        let duration = r
            .get("length")
            .and_then(Value::as_f64)
            .map(|ms| ms / 1000.0);
        let base = Candidate {
            source: "musicbrainz".into(),
            source_label: "MusicBrainz".into(),
            title: title.clone(),
            artists,
            duration,
            link: Some(format!("https://musicbrainz.org/recording/{rid}")),
            recording_id: Some(rid.clone()),
            released: s(r, "first-release-date").and_then(|d| tidy_date(&d)),
            ..Default::default()
        };
        let mut releases: Vec<&Value> = r
            .get("releases")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .collect();
        // Official first, then the earliest.
        releases.sort_by_key(|rel| {
            (
                s(rel, "status").as_deref() != Some("Official"),
                s(rel, "date").unwrap_or_else(|| "9999".into()),
            )
        });
        let mut any = false;
        for rel in releases.into_iter().take(RELEASES_PER_RECORDING) {
            let Some(rel_id) = s(rel, "id").filter(|i| is_mbid(i)) else {
                continue;
            };
            let (kind, kind_note) = mb_kind(rel.get("release-group"));
            let track = rel
                .get("media")
                .and_then(Value::as_array)
                .and_then(|m| m.first())
                .and_then(|m| m.get("track"))
                .and_then(Value::as_array)
                .and_then(|t| t.first());
            any = true;
            out.push(Candidate {
                id: format!("mb:{rid}:{rel_id}"),
                title: track
                    .and_then(|t| s(t, "title"))
                    .unwrap_or_else(|| title.clone()),
                album: s(rel, "title"),
                kind,
                kind_note,
                released: s(rel, "date")
                    .and_then(|d| tidy_date(&d))
                    .or(base.released.clone()),
                cover_url: Some(cover_art(&rel_id)),
                release_cover: true,
                link: Some(format!("https://musicbrainz.org/release/{rel_id}")),
                release_id: Some(rel_id),
                release_site: Some("musicbrainz".into()),
                track_number: track.and_then(|t| s(t, "number")),
                country: s(rel, "country"),
                status: s(rel, "status"),
                ..base.clone()
            });
        }
        if !any {
            out.push(Candidate {
                id: format!("mb:{rid}:"),
                ..base
            });
        }
    }
    out
}

/// A release's tracks, for the album step.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ReleaseTrack {
    pub number: Option<String>,
    pub title: String,
    pub artists: Vec<String>,
    pub duration: Option<f64>,
    pub recording_id: Option<String>,
}

/// A MusicBrainz release looked up with `inc=recordings+artist-credits`.
pub fn parse_release_tracks(v: &Value) -> Vec<ReleaseTrack> {
    let release_artists = mb_artists(v.get("artist-credit"));
    let mut out = Vec::new();
    for m in v
        .get("media")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for t in m
            .get("tracks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let rec = t.get("recording");
            let Some(title) = s(t, "title").or_else(|| rec.and_then(|r| s(r, "title"))) else {
                continue;
            };
            let mut artists = mb_artists(t.get("artist-credit"));
            if artists.is_empty() {
                artists = rec
                    .map(|r| mb_artists(r.get("artist-credit")))
                    .unwrap_or_default();
            }
            if artists.is_empty() {
                artists = release_artists.clone();
            }
            out.push(ReleaseTrack {
                number: s(t, "number"),
                title,
                artists,
                duration: t
                    .get("length")
                    .or_else(|| rec.and_then(|r| r.get("length")))
                    .and_then(Value::as_f64)
                    .map(|ms| ms / 1000.0),
                recording_id: rec.and_then(|r| s(r, "id")),
            });
        }
    }
    out
}

/// The song as its own page says, from yt-dlp's details.
pub fn parse_page(v: &Value, label: &str, link: &str) -> Option<Candidate> {
    let title = s(v, "track").or_else(|| s(v, "title"))?;
    let mut artists: Vec<String> = v
        .get("artists")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str().map(tidy))
        .filter(|a| !a.is_empty())
        .collect();
    if artists.is_empty() {
        if let Some(a) = s(v, "artist").or_else(|| s(v, "creator")) {
            artists = a
                .split([',', ';'])
                .map(tidy)
                .filter(|x| !x.is_empty())
                .collect();
        }
    }
    if artists.is_empty() {
        if let Some(u) = s(v, "channel").or_else(|| s(v, "uploader")) {
            artists.push(u.trim_end_matches(" - Topic").to_string());
        }
    }
    let release = s(v, "release_date")
        .and_then(|d| tidy_date(&d))
        .or_else(|| {
            v.get("release_year")
                .and_then(|y| {
                    y.as_i64()
                        .map(|y| y.to_string())
                        .or_else(|| y.as_str().map(str::to_string))
                })
                .and_then(|y| tidy_date(&y))
        });
    let (released, released_note) = match release {
        Some(d) => (Some(d), None),
        None => (
            s(v, "upload_date").and_then(|d| tidy_date(&d)),
            Some("upload date".to_string()),
        ),
    };
    Some(Candidate {
        id: "own".into(),
        source: "own".into(),
        source_label: label.into(),
        title,
        artists: names::dedupe(artists),
        album: s(v, "album"),
        released_note: released.as_ref().and(released_note),
        released,
        duration: v.get("duration").and_then(Value::as_f64),
        cover_url: s(v, "thumbnail").filter(|u| u.starts_with("https://")),
        link: Some(link.to_string()),
        ..Default::default()
    })
}

/// The song's own page with its names cleaned the way a download's are, to
/// compare with the song as the app shows it.
pub fn parse_page_clean(v: &Value, label: &str, link: &str) -> Option<Candidate> {
    let mut c = parse_page(v, label, link)?;
    let track = s(v, "track");
    let named = v
        .get("artists")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty())
        || s(v, "artist").is_some();
    let clean = names::clean(&names::SourceNames {
        title: s(v, "title").unwrap_or_else(|| c.title.clone()),
        track,
        artists: if named { c.artists.clone() } else { Vec::new() },
        uploader: s(v, "channel").or_else(|| s(v, "uploader")),
    })
    .names;
    c.title = clean.title;
    c.artists = clean.artists;
    Some(c)
}

/// A release page's tracks from yt-dlp's flat listing.
pub fn parse_listing(v: &Value) -> Vec<ReleaseTrack> {
    v.get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, e)| {
            let title = s(e, "track").or_else(|| s(e, "title"))?;
            let mut artists: Vec<String> = e
                .get("artists")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|a| a.as_str().map(tidy))
                .collect();
            if artists.is_empty() {
                artists.extend(
                    s(e, "artist")
                        .or_else(|| s(e, "uploader"))
                        .or_else(|| s(e, "channel")),
                );
            }
            Some(ReleaseTrack {
                number: Some((i + 1).to_string()),
                title,
                artists,
                duration: e.get("duration").and_then(Value::as_f64),
                recording_id: None,
            })
        })
        .collect()
}

/// The page of a release on its own site, from a checked ID.
pub fn release_page(site: &str, id: &str) -> Option<String> {
    match site {
        "youtube" => {
            let ok = !id.is_empty()
                && id.len() < 80
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            ok.then(|| format!("https://music.youtube.com/browse/{id}"))
        }
        "soundcloud" => {
            let parts: Vec<&str> = id.split('/').collect();
            let ok = parts.len() == 3
                && parts[1] == "sets"
                && parts.iter().all(|p| {
                    !p.is_empty()
                        && p.chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                });
            ok.then(|| format!("https://soundcloud.com/{id}"))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_asked_about_at_its_own_site() {
        assert_eq!(
            oembed("https://music.youtube.com/watch?v=abcdefghijk&si=x"),
            Some((
                YOUTUBE_OEMBED,
                "https://www.youtube.com/watch?v=abcdefghijk".into()
            ))
        );
        assert_eq!(
            oembed("https://soundcloud.com/bleood/pain?utm_source=x"),
            Some((
                SOUNDCLOUD_OEMBED,
                "https://soundcloud.com/bleood/pain".into()
            ))
        );
        assert_eq!(oembed("https://example.com/x"), None);
    }

    fn fixture(name: &str) -> Value {
        let p = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    #[test]
    fn recordings_become_one_candidate_per_release() {
        let c = parse_recordings(&fixture("mb_recordings.json"));
        assert_eq!(c.len(), 3);
        let single = &c[0];
        assert_eq!(single.title, "i am impossible");
        assert_eq!(single.artists, vec!["Lucy Bedroque"]);
        assert_eq!(single.album.as_deref(), Some("i am impossible"));
        assert_eq!(single.kind.as_deref(), Some("single"));
        assert_eq!(single.released.as_deref(), Some("2024-03-01"));
        assert_eq!(single.status.as_deref(), Some("Official"));
        assert_eq!(single.track_number.as_deref(), Some("1"));
        assert!(single
            .cover_url
            .as_deref()
            .unwrap()
            .starts_with("https://coverartarchive.org/release/"));
        assert!((single.duration.unwrap() - 142.0).abs() < 0.01);
        // The compilation comes after the official single.
        assert_eq!(c[1].kind.as_deref(), Some("album"));
        assert_eq!(c[1].kind_note.as_deref(), Some("Compilation"));
        // A recording on no release: no album.
        assert_eq!(c[2].album, None);
        assert_eq!(c[2].id, "mb:22222222-2222-2222-2222-222222222222:");
    }

    #[test]
    fn release_tracks_are_read_in_order() {
        let t = parse_release_tracks(&fixture("mb_release.json"));
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].number.as_deref(), Some("1"));
        assert_eq!(t[1].title, "warning 1313");
        assert_eq!(
            t[1].artists,
            vec!["Lucy Bedroque", "9lives"],
            "the track's own credit"
        );
        assert_eq!(t[2].artists, vec!["Lucy Bedroque"], "else the release's");
        assert!((t[2].duration.unwrap() - 120.5).abs() < 0.01);
    }

    #[test]
    fn a_song_page_from_yt_dlp() {
        let c = parse_page(
            &fixture("ytdlp_song.json"),
            "YouTube Music",
            "https://www.youtube.com/watch?v=abcdefghijk",
        )
        .unwrap();
        assert_eq!(c.title, "à la mode");
        assert_eq!(c.artists, vec!["Lucy Bedroque", "Otuka"]);
        assert_eq!(c.album.as_deref(), Some("à la mode"));
        assert_eq!(c.released.as_deref(), Some("2024-05-16"));
        assert_eq!(c.released_note, None);
        assert!(!c.release_cover);

        let sc = serde_json::json!({
            "title": "bleood (m4ri) - enamored with dread (prod. damian1k)",
            "uploader": "alpines 3",
            "upload_date": "20240517",
            "duration": 150.2
        });
        let c = parse_page(&sc, "SoundCloud", "https://soundcloud.com/a/b").unwrap();
        assert_eq!(c.artists, vec!["alpines 3"]);
        assert_eq!(c.released.as_deref(), Some("2024-05-17"));
        assert_eq!(c.released_note.as_deref(), Some("upload date"));
    }

    #[test]
    fn listings_and_release_pages() {
        let v = serde_json::json!({"entries": [
            {"title": "one", "duration": 100.0, "artists": ["A"]},
            {"title": "two", "uploader": "B"}
        ]});
        let t = parse_listing(&v);
        assert_eq!(t[1].number.as_deref(), Some("2"));
        assert_eq!(t[1].artists, vec!["B"]);
        assert_eq!(
            release_page("youtube", "MPREb_uiEw8XSRUBB").as_deref(),
            Some("https://music.youtube.com/browse/MPREb_uiEw8XSRUBB")
        );
        assert_eq!(release_page("youtube", "x/../y"), None);
        assert_eq!(
            release_page("soundcloud", "lucy/sets/an-album").as_deref(),
            Some("https://soundcloud.com/lucy/sets/an-album")
        );
        assert_eq!(release_page("soundcloud", "lucy/likes"), None);
        assert_eq!(release_page("soundcloud", "a/sets/b?x=1"), None);
    }

    #[test]
    fn search_titles_drop_credits() {
        assert_eq!(
            search_title("enamored with dread (prod. damian1k)"),
            "enamored with dread"
        );
        assert_eq!(search_title("Song [Official Video] (feat. B)"), "Song");
        assert_eq!(phrase("a \"b\""), "\"a \\\"b\\\"\"");
    }
}
