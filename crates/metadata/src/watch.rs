//! Looking at each song's own link now and then: is the song still there,
//! and does its site still call it the same?
//!
//! Slow and light on purpose: one song at a time with a pause between, and
//! the site's small public answer (oEmbed) for nearly all of them. A song
//! is only marked as gone when that answer *and* opening its page both say
//! so, in words that mean gone: a country block, a bot check, a rate limit
//! or no connection never count. The mark goes away by itself when the song
//! is back. Nothing about a song is changed here.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use murmur_core::source_url::{self, Site};
use murmur_core::track_sources::{self, Known};

use crate::candidate::{self, Field};
use crate::problems;
use crate::sources::{self, Seen};
use crate::suggest::{self, Choice};
use crate::Metadata;

/// After starting, so it's out of the way of everything else.
const FIRST: Duration = Duration::from_secs(90);
const GAP: Duration = Duration::from_secs(20);
/// Nothing is due. Short, so a song that just failed to play is looked at
/// soon; finding that out reads the database only.
const IDLE: Duration = Duration::from_secs(60);
/// The sites haven't answered a few times in a row.
const TROUBLE: Duration = Duration::from_secs(10 * 60);
const MAX_SILENT: u32 = 3;
/// How long a song whose look failed waits, so the others get their turn.
const AGAIN: Duration = Duration::from_secs(6 * 60 * 60);

pub(crate) async fn run(m: Metadata) {
    tokio::time::sleep(FIRST).await;
    let mut failed: HashMap<i64, Instant> = HashMap::new();
    let mut silent = 0;
    loop {
        failed.retain(|_, at| at.elapsed() < AGAIN);
        let skip: Vec<i64> = failed.keys().copied().collect();
        let due = track_sources::next_due(&m.db.conn(), &skip);
        let wait = match due {
            Ok(Some((id, url))) => match look(&m, id, &url).await {
                Ok(()) => {
                    silent = 0;
                    GAP
                }
                Err(e) => {
                    tracing::debug!(
                        track_id = id,
                        "a song's source couldn't be looked at: {e:#}"
                    );
                    failed.insert(id, Instant::now());
                    silent += 1;
                    if silent >= MAX_SILENT {
                        // Likely no connection: then it's no one song's fault.
                        silent = 0;
                        failed.clear();
                        TROUBLE
                    } else {
                        GAP
                    }
                }
            },
            Ok(None) => IDLE,
            Err(e) => {
                tracing::warn!("songs' sources not read: {e}");
                IDLE
            }
        };
        tokio::time::sleep(wait).await;
    }
}

/// Why a page can't be opened, when that means the song is gone: `removed`
/// or `private`. `None` for everything that says nothing about the song.
pub fn gone(error: &str) -> Option<&'static str> {
    // Without yt-dlp's "[site] id: ", whose letters and digits say nothing.
    let e = match error.trim().starts_with('[') {
        true => error.split_once(": ").map_or(error, |(_, e)| e),
        false => error,
    }
    .to_lowercase();
    let unsure = [
        "country",
        "region",
        "location",
        "not a bot",
        "captcha",
        "rate-limit",
        "rate limit",
        "try again later",
        "timed out",
        "too long",
        "confirm your age",
        "age-restricted",
        "premium",
        "members",
        "premieres",
        "requested format",
        "drm",
        "error 429",
        "error 403",
        "error 5",
        "could not be started",
        "unable to download api page: <urlopen",
    ];
    if unsure.iter().any(|w| e.contains(w)) {
        return None;
    }
    if e.contains("private") {
        return Some("private");
    }
    [
        "unavailable",
        "not available",
        "no longer available",
        "has been removed",
        "removed by",
        "been deleted",
        "terminated",
        "does not exist",
        "error 404",
        "error 410",
    ]
    .iter()
    .any(|w| e.contains(w))
    .then_some("removed")
}

/// Looks at one song's link and keeps what was seen. `Err` when the site
/// couldn't be asked (nothing is kept then, and it's tried again).
pub async fn look(m: &Metadata, track_id: i64, url: &str) -> anyhow::Result<()> {
    let known = track_sources::get(&m.db.conn(), track_id)?;
    let mut next = known.clone().unwrap_or(Known {
        source_url: url.to_string(),
        ..Default::default()
    });
    match m.sources.seen(url.to_string()).await? {
        Seen::Up { title, author } => {
            next.gone_since = None;
            next.gone_note = None;
            let same = known.as_ref().is_none_or(|k| k.title.is_none())
                || (next.title == title && next.author == author);
            if same {
                next.title = title;
                next.author = author;
                next.new_title = None;
                next.new_author = None;
            } else if (&next.new_title, &next.new_author) != (&title, &author) {
                changed(m, track_id, url, &mut next, title, author).await?;
                return Ok(());
            }
        }
        Seen::No => match m.sources.playable(url.to_string()).await {
            // It opens: the site only won't have it shown elsewhere.
            Ok(()) => {
                next.gone_since = None;
                next.gone_note = None;
            }
            Err(e) => match gone(&format!("{e:#}")) {
                Some(why) => {
                    if next.gone_since.is_none() {
                        next.gone_since = Some(now(m)?);
                        tracing::info!(track_id, why, "a song's source is gone");
                    }
                    next.gone_note = Some(why.into());
                }
                // Not clear. What was known before stays.
                None => tracing::info!(track_id, "not clear if a song's source is gone: {e:#}"),
            },
        },
    }
    keep(m, track_id, url, &next)
}

fn now(m: &Metadata) -> rusqlite::Result<String> {
    m.db.conn()
        .query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| {
            r.get(0)
        })
}

/// Saves unless the song left the library or its link changed meanwhile.
fn keep(m: &Metadata, track_id: i64, url: &str, k: &Known) -> anyhow::Result<()> {
    let conn = m.db.conn();
    let still = murmur_core::tracks::get(&conn, track_id)?
        .is_some_and(|t| t.source_url.as_deref() == Some(url));
    if still {
        track_sources::save(&conn, track_id, k)?;
    }
    Ok(())
}

/// The site calls the song something else now. If that differs from the
/// song here, it's kept as a fix to offer.
async fn changed(
    m: &Metadata,
    track_id: i64,
    url: &str,
    next: &mut Known,
    title: Option<String>,
    author: Option<String>,
) -> anyhow::Result<()> {
    let label = match source_url::clean(url).map(|c| c.site) {
        Ok(Site::Soundcloud) => "SoundCloud",
        Ok(Site::YoutubeMusic) => "YouTube Music",
        _ => "YouTube",
    };
    let page = m.sources.page(url.to_string()).await?;
    let own = sources::parse_page_clean(&page, label, url);
    let current = crate::apply::current(&m.db, track_id)?;
    let choice = own.map(|c| Choice {
        id: "own".into(),
        rows: candidate::rows(&current, &c)
            .into_iter()
            .filter(|r| r.tick && matches!(r.field, Field::Title | Field::Artist))
            .collect(),
        sources: vec![label.to_string()],
        candidate: c,
        confirmed: true,
    });
    let Some(choice) = choice.filter(|c| !c.rows.is_empty()) else {
        // The song already says the same: only the new words are kept.
        next.title = title;
        next.author = author;
        next.new_title = None;
        next.new_author = None;
        return keep(m, track_id, url, next);
    };
    next.new_title = Some(title.unwrap_or_default());
    next.new_author = author;
    keep(m, track_id, url, next)?;
    let conn = m.db.conn();
    if let Some(t) = problems::of(&conn, track_id)? {
        let before = suggest::saved(&conn, &t)?;
        let asked = before.as_ref().is_some_and(|s| s.asked);
        let mut found = before.map(|s| s.found).unwrap_or_default();
        found.site = Some(choice);
        suggest::save(&conn, &t, &found, asked)?;
    }
    Ok(())
}

/// The user took what the site says now: that's what it's called from here.
pub(crate) fn accept(m: &Metadata, track_id: i64) -> rusqlite::Result<()> {
    let conn = m.db.conn();
    if let Some(mut k) = track_sources::get(&conn, track_id)?.filter(|k| k.new_title.is_some()) {
        k.title = k.new_title.take();
        k.author = k.new_author.take();
        track_sources::save(&conn, track_id, &k)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::gone;

    #[test]
    fn only_words_that_mean_gone_count() {
        for e in [
            "[youtube] abc: Video unavailable. This video has been removed by the uploader",
            "[youtube] abc: Video unavailable",
            "[youtube] abc: This video is no longer available because the YouTube account associated with this video has been terminated.",
            "[soundcloud] a/b: Unable to download JSON metadata: HTTP Error 404: Not Found",
        ] {
            assert_eq!(gone(e), Some("removed"), "{e}");
        }
        assert_eq!(
            gone(
                "[youtube] abc: Private video. Sign in if you've been granted access to this video"
            ),
            Some("private")
        );
        for e in [
            "[youtube] abc: Video unavailable. The uploader has not made this video available in your country",
            "[youtube] abc: Sign in to confirm you’re not a bot",
            "[youtube] abc: This content isn't available, try again later. The current session has been rate-limited by YouTube",
            "[youtube] abc: Requested format is not available. Use --list-formats",
            "the site took too long to answer",
            "Unable to download webpage: <urlopen error [Errno 11001] getaddrinfo failed>",
            "yt-dlp exited with exit code: 1",
        ] {
            assert_eq!(gone(e), None, "{e}");
        }
    }
}
