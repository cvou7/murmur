//! Finding another copy of a removed song yourself, for when Find another
//! copy has no sure match: search YouTube Music, YouTube and SoundCloud with
//! your own words, or paste the link of the copy you found.
//!
//! These are only listed. Nothing is matched or taken here: the user listens
//! and picks one (see `resolve`).

use murmur_core::names;
use murmur_core::source_url::{self, Site};
use serde_json::Value;

use crate::candidate::Candidate;
use crate::{sources, ytmusic, Metadata};

/// Rows kept from each site.
const PER_SITE: usize = 5;
pub const MAX_QUERY: usize = 200;

#[derive(Debug, Default)]
pub struct Results {
    pub found: Vec<Candidate>,
    /// Sites that didn't answer.
    pub missed: Vec<&'static str>,
}

#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error("Type what to search for, or paste a YouTube or SoundCloud link.")]
    Empty,
    #[error("That's too long to search for.")]
    Long,
    #[error("Only links to a single song on YouTube or SoundCloud can be used.")]
    Link,
    #[error("That link couldn't be opened. Check that the song is still there.")]
    Closed,
    #[error("None of the sites answered. Check your connection and try again.")]
    Offline,
}

/// What `typed` finds: the one song a link names, or a search of the sites.
pub async fn search(m: &Metadata, typed: &str) -> Result<Results, SearchError> {
    let words: String = typed
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        return Err(SearchError::Empty);
    }
    let lower = words.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return link(m, &words).await;
    }
    if words.chars().count() > MAX_QUERY {
        return Err(SearchError::Long);
    }
    let (music, youtube, soundcloud) = tokio::join!(
        m.sources.ytmusic(ytmusic::body(&words, None)),
        m.sources.listing(format!("ytsearch{PER_SITE}:{words}")),
        m.sources.listing(format!("scsearch{PER_SITE}:{words}")),
    );
    let mut out = Results::default();
    let mut take = |label, got: anyhow::Result<Value>, read: fn(&Value) -> Vec<Candidate>| match got
    {
        Ok(v) => out.found.extend(read(&v).into_iter().take(PER_SITE)),
        Err(e) => {
            tracing::info!("{label} didn't answer a search for a copy: {e:#}");
            out.missed.push(label);
        }
    };
    take("YouTube Music", music, ytmusic::parse);
    take("YouTube", youtube, youtube_rows);
    take("SoundCloud", soundcloud, soundcloud_rows);
    if out.missed.len() == 3 {
        return Err(SearchError::Offline);
    }
    Ok(out)
}

async fn link(m: &Metadata, typed: &str) -> Result<Results, SearchError> {
    let clean = source_url::clean(typed).map_err(|_| SearchError::Link)?;
    let label = match clean.site {
        Site::Soundcloud => "SoundCloud",
        Site::YoutubeMusic => "YouTube Music",
        Site::Youtube => "YouTube",
    };
    let page = m.sources.page(clean.url.clone()).await.map_err(|e| {
        tracing::info!("a pasted copy couldn't be opened: {e:#}");
        SearchError::Closed
    })?;
    let mut c = sources::parse_page_clean(&page, label, &clean.url).ok_or(SearchError::Closed)?;
    c.id = "link".into();
    Ok(Results {
        found: vec![c],
        missed: Vec::new(),
    })
}

fn text<'a>(e: &'a Value, key: &str) -> Option<&'a str> {
    e.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// One row of yt-dlp's flat search results, from the link it names.
fn row(e: &Value, label: &str, link: &str, cover: Option<&str>) -> Option<Candidate> {
    let clean = source_url::clean(link).ok()?;
    let by = text(e, "channel").or_else(|| text(e, "uploader"));
    Some(Candidate {
        id: format!("{label}:{}", clean.url),
        source: clean.site.source().into(),
        source_label: label.into(),
        title: names::tidy(text(e, "title")?),
        artists: by
            .map(|a| vec![names::tidy(a.trim_end_matches(" - Topic"))])
            .unwrap_or_default(),
        duration: e.get("duration").and_then(Value::as_f64),
        cover_url: cover
            .filter(|u| u.starts_with("https://"))
            .map(str::to_string),
        link: Some(clean.url),
        ..Default::default()
    })
}

fn entries(v: &Value) -> impl Iterator<Item = &Value> {
    v.get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn last_thumbnail(e: &Value) -> Option<&str> {
    e.get("thumbnails")
        .and_then(Value::as_array)
        .and_then(|t| t.last())
        .and_then(|t| text(t, "url"))
}

fn youtube_rows(v: &Value) -> Vec<Candidate> {
    entries(v)
        .filter_map(|e| row(e, "YouTube", text(e, "url")?, last_thumbnail(e)))
        .collect()
}

fn soundcloud_rows(v: &Value) -> Vec<Candidate> {
    // The entry's `url` points at SoundCloud's API; the page is this one.
    entries(v)
        .filter_map(|e| {
            let cover = text(e, "thumbnail").or_else(|| last_thumbnail(e));
            row(e, "SoundCloud", text(e, "webpage_url")?, cover)
        })
        .collect()
}

/// Likeliest first: the same name, then the nearest length. The order each
/// site gave decides between equals.
pub fn rank(found: &mut [Candidate], title: &str, duration: Option<f64>) {
    let wanted = names::compact(&sources::search_title(title));
    found.sort_by_cached_key(|c| {
        let named = !wanted.is_empty() && names::compact(&c.title).contains(&wanted);
        let off = match (duration, c.duration) {
            (Some(a), Some(b)) => (a - b).abs().round() as u64,
            _ => u64::MAX,
        };
        // A few seconds' difference is the same length.
        (!named, off.saturating_sub(3))
    });
}
