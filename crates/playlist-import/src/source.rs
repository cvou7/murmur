//! Reading a playlist from its site.

use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use murmur_core::module::BoxFuture;
use serde::Serialize;

use crate::link::{Link, Site};
use crate::{apple, spotify, ytdlp};

/// A song's own stream on YouTube or SoundCloud.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stream {
    pub url: String,
    pub source: String,
    pub source_id: Option<String>,
}

/// A song as the playlist lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SourceTrack {
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    /// Seconds.
    pub duration: Option<f64>,
    /// https only.
    pub cover: Option<String>,
    /// The song's own stream, for YouTube and SoundCloud playlists.
    pub stream: Option<Stream>,
    /// Private or deleted: the site no longer says what it was.
    pub unavailable: bool,
    /// SoundCloud protects it (DRM), so its own stream can't be played.
    pub protected: bool,
    /// Another reading of an upload's title ("Artist - Song" by someone
    /// else's channel), tried for library matches only, never shown.
    #[serde(skip)]
    pub alt: Option<(String, Vec<String>)>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Playlist {
    pub title: String,
    pub owner: Option<String>,
    pub cover: Option<String>,
    /// How many songs the site says the playlist has, when it says, and when
    /// that's more than could be read.
    pub total: Option<usize>,
    pub tracks: Vec<SourceTrack>,
}

/// What yt-dlp printed.
pub struct Output {
    pub stdout: String,
    pub stderr: String,
}

/// Where pages and yt-dlp runs come from. The real one goes to the sites;
/// tests use saved samples.
pub trait Fetch: Send + Sync {
    /// A public web page, as text. The link is always one built by
    /// [`crate::link`].
    fn page(&self, url: String) -> BoxFuture<'_, anyhow::Result<String>>;
    /// Runs yt-dlp with these arguments.
    fn yt_dlp(&self, args: Vec<OsString>) -> BoxFuture<'_, anyhow::Result<Output>>;
}

/// Progress while reading: (done, total).
pub type Progress = Arc<dyn Fn(usize, usize) + Send + Sync>;

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("{0}")]
    Site(String),
    #[error("Cancelled.")]
    Cancelled,
}

fn site_error(link: &Link, e: impl std::fmt::Display) -> ReadError {
    let e = e.to_string();
    let lower = e.to_lowercase();
    let private = match link.site {
        Site::Youtube => "Make sure the playlist is public or unlisted (private playlists can't be read).",
        Site::Soundcloud => "Make sure the playlist is public, or use its private share link.",
        Site::Spotify => "Make sure the playlist is public on your Spotify profile (Spotify: … › Make public).",
        Site::AppleMusic => "Make sure the playlist is shared publicly (Apple Music: … › Share Playlist, or turn on \"Show on My Profile\").",
    };
    if lower.contains("404")
        || lower.contains("does not exist")
        || lower.contains("not found")
        || lower.contains("private")
        || lower.contains("unavailable")
    {
        return ReadError::Site(format!(
            "{} couldn't find this playlist. {private}",
            link.site.label()
        ));
    }
    if murmur_core::other_copy::is_age_restricted(&lower) {
        return ReadError::Site(format!(
            "YouTube only shows this to signed-in adults, so Murmur can't read it. ({e})"
        ));
    }
    if lower.contains("sign in to confirm") || lower.contains("bot") {
        return ReadError::Site(format!(
            "YouTube asked to confirm you're not a bot (this often happens on a VPN). Try again later or from another connection. ({e})"
        ));
    }
    ReadError::Site(format!(
        "{} didn't answer as expected: {e}",
        link.site.label()
    ))
}

/// Reads the playlist the link names.
pub async fn read(
    fetch: &dyn Fetch,
    link: &Link,
    progress: Progress,
    cancel: Arc<AtomicBool>,
) -> Result<Playlist, ReadError> {
    match link.site {
        Site::Youtube => {
            let out = fetch
                .yt_dlp(ytdlp::listing_args(&link.fetch))
                .await
                .map_err(|e| site_error(link, e))?;
            let v: serde_json::Value =
                serde_json::from_str(&out.stdout).map_err(|e| site_error(link, e))?;
            let p = ytdlp::parse_youtube(&v);
            if p.tracks.is_empty() {
                return Err(ReadError::Site(
                    "YouTube didn't list any songs in this playlist. Try again; if it stays empty, check that it's public or unlisted.".into(),
                ));
            }
            progress(p.tracks.len(), p.tracks.len());
            Ok(p)
        }
        Site::Soundcloud => read_soundcloud(fetch, link, progress, cancel).await,
        Site::Spotify => {
            let html = fetch
                .page(link.fetch.clone())
                .await
                .map_err(|e| site_error(link, e))?;
            let p = spotify::parse(&html).ok_or_else(|| {
                ReadError::Site(format!(
                    "Spotify's page didn't list the songs. {}",
                    "Make sure the playlist is public on your Spotify profile (Spotify: … › Make public)."
                ))
            })?;
            progress(p.tracks.len(), p.tracks.len());
            Ok(p)
        }
        Site::AppleMusic => {
            let html = fetch
                .page(link.fetch.clone())
                .await
                .map_err(|e| site_error(link, e))?;
            let p = apple::parse(&html).ok_or_else(|| {
                ReadError::Site(
                    "Apple Music's page didn't list the songs. Make sure the playlist is shared publicly.".into(),
                )
            })?;
            progress(p.tracks.len(), p.tracks.len());
            Ok(p)
        }
    }
}

async fn read_soundcloud(
    fetch: &dyn Fetch,
    link: &Link,
    progress: Progress,
    cancel: Arc<AtomicBool>,
) -> Result<Playlist, ReadError> {
    let out = fetch
        .yt_dlp(ytdlp::listing_args(&link.fetch))
        .await
        .map_err(|e| site_error(link, e))?;
    let v: serde_json::Value =
        serde_json::from_str(&out.stdout).map_err(|e| site_error(link, e))?;
    let listing = ytdlp::parse_sc_listing(&v);
    // SoundCloud sometimes answers a listing with nothing in it: that's a
    // failed read, never an empty playlist.
    if listing.songs.is_empty() {
        return Err(ReadError::Site(
            "SoundCloud didn't list any songs this time. Try again in a moment; if it stays empty, check that the playlist is public or use its private share link.".into(),
        ));
    }
    let total = listing.songs.len();
    progress(0, total);
    let mut found: std::collections::HashMap<String, SourceTrack> =
        std::collections::HashMap::new();
    for (n, batch) in listing.songs.chunks(ytdlp::SC_BATCH).enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(ReadError::Cancelled);
        }
        let urls: Vec<String> = batch.iter().map(|(_, u)| u.clone()).collect();
        // A batch that fails as a whole (SoundCloud busy) leaves its songs
        // unnamed rather than losing the playlist.
        match fetch.yt_dlp(ytdlp::sc_details_args(&urls)).await {
            Ok(out) => {
                let protected = ytdlp::protected_ids(&out.stderr);
                for line in out
                    .stdout
                    .lines()
                    .filter(|l| l.trim_start().starts_with('{'))
                {
                    let Ok(e) = serde_json::from_str::<serde_json::Value>(line) else {
                        continue;
                    };
                    let id = match e.get("id") {
                        Some(serde_json::Value::String(s)) => s.clone(),
                        Some(serde_json::Value::Number(n)) => n.to_string(),
                        _ => continue,
                    };
                    if let Some((id, t)) = ytdlp::parse_sc_song(&e, protected.contains(&id)) {
                        found.insert(id, t);
                    }
                }
            }
            Err(e) => tracing::warn!("couldn't look up {} SoundCloud songs: {e:#}", batch.len()),
        }
        progress(((n + 1) * ytdlp::SC_BATCH).min(total), total);
    }
    let tracks = listing
        .songs
        .iter()
        .map(|(id, _)| {
            found.remove(id).unwrap_or(SourceTrack {
                title: String::new(),
                artists: Vec::new(),
                album: None,
                duration: None,
                cover: None,
                stream: None,
                unavailable: true,
                protected: false,
                alt: None,
            })
        })
        .collect();
    Ok(Playlist {
        title: listing.title,
        owner: listing.owner,
        cover: listing.cover,
        total: None,
        tracks,
    })
}
