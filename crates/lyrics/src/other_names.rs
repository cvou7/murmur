//! Looking a song up under its other names, once its own found nothing timed:
//! the title without the extra bits, then the name it was released under.
//! See [`crate::search_name`] for what counts as the same song.

use crate::lrc::Lyrics as Words;
use crate::search_name::{readings, Name};
use crate::store::Found;
use crate::ytm::Release;
use crate::{lrclib, netease, Lyrics, Song};

/// Releases on YouTube Music whose lyrics are asked for.
pub(crate) const TRY_RELEASES: usize = 2;

/// What the sites already answered with, so they aren't asked twice.
#[derive(Default)]
pub(crate) struct Seen {
    pub lrclib: Vec<lrclib::Record>,
    pub netease: Vec<netease::Record>,
}

#[derive(Default)]
pub(crate) struct Others {
    pub found: Vec<Found>,
    /// Requests nobody answered.
    pub failures: usize,
    /// YouTube Music's catalog was searched.
    pub searched: bool,
}

impl Others {
    /// Keeps a site's lyrics, timed ones over plain. Whether they're timed.
    fn keep(&mut self, source: &str, lyrics: Option<Words>, note: Option<String>) -> bool {
        let Some(lyrics) = lyrics.filter(|l| !l.instrumental) else {
            return false;
        };
        let timed = lyrics.synced.is_some();
        let had = self.found.iter().position(|f| f.source == source);
        if had.is_none() || timed {
            if let Some(i) = had {
                self.found.remove(i);
            }
            self.found.push(Found {
                lyrics,
                source: source.into(),
                note,
            });
        }
        timed
    }

    /// The answer, or its default when the site failed.
    fn answered<T: Default>(&mut self, site: &str, got: anyhow::Result<T>) -> T {
        got.unwrap_or_else(|e| {
            self.failures += 1;
            tracing::info!(error = %e, site, "looking a song up by another name failed");
            T::default()
        })
    }
}

/// The releases that are this song: with its exact name if there are any,
/// else one whose title the upload spells out, else the one with almost its
/// name and its length. Two different almost-names settle nothing.
pub(crate) fn matching<'a>(names: &[Name], releases: &'a [Release]) -> Vec<&'a Release> {
    let by = |fits: &dyn Fn(&Name, &Release) -> bool| -> Vec<&'a Release> {
        let mut all: Vec<&Release> = releases
            .iter()
            .filter(|r| names.iter().any(|n| fits(n, r)))
            .collect();
        all.sort_by(|a, b| {
            names[0]
                .off(a.duration)
                .total_cmp(&names[0].off(b.duration))
        });
        all
    };
    let exact = by(&|n, r| n.fits(&r.title, &r.artist, r.album.as_deref(), r.duration));
    if !exact.is_empty() {
        return exact;
    }
    let spelled = by(&|n, r| n.spells(&r.title, &r.artist, r.album.as_deref()));
    if !spelled.is_empty() {
        return spelled;
    }
    let near = by(&|n, r| n.near(&r.title, &r.artist, r.album.as_deref(), r.duration));
    let title = |r: &Release| murmur_core::names::title_key(&r.title);
    match near.iter().all(|r| title(r) == title(near[0])) {
        true => near,
        false => Vec::new(),
    }
}

impl Lyrics {
    pub(crate) async fn by_other_names(&self, song: &Song, seen: Seen) -> Others {
        let mut out = Others::default();
        let own = song.lrclib();
        let names = readings(&own);
        // Same name, another length: already in the sites' answers.
        for name in &names {
            let l = lrclib::pick_as(&seen.lrclib, name);
            if out.keep("lrclib", l, None) {
                return out;
            }
            let l = self.netease.among(&seen.netease, name).await;
            if out.keep("netease", l, None) {
                return out;
            }
        }
        for (i, name) in names.iter().enumerate() {
            if i == 0 && name.song.title == own.title {
                continue;
            }
            if self.sites_by_name(name, &mut out).await {
                return out;
            }
        }
        let releases = self.releases(&names, &mut out).await;
        let official = matching(&names, &releases);
        for r in official.iter().take(TRY_RELEASES) {
            let Some(id) = r
                .video_id
                .as_ref()
                .filter(|v| Some(*v) != song.video_id.as_ref())
            else {
                continue;
            };
            tracing::debug!(title = %r.title, artist = %r.artist, length = r.duration, "YouTube Music has this release");
            let got = self.ytm.find(id).await;
            if let Some((l, note)) = out.answered("youtube_music", got) {
                if out.keep("youtube_music", Some(l), note) {
                    return out;
                }
            }
        }
        if let Some(name) = self.release_name(&own, &names, &official).await {
            self.sites_by_name(&name, &mut out).await;
        }
        out
    }

    /// Asks LRCLIB, then NetEase, for a name. Whether one has timed lyrics.
    async fn sites_by_name(&self, name: &Name, out: &mut Others) -> bool {
        let got = self.lrclib.find_as(name).await;
        let l = out.answered("lrclib", got);
        if out.keep("lrclib", l, None) {
            return true;
        }
        let got = self.netease.find_as(name).await;
        let l = out.answered("netease", got);
        out.keep("netease", l, None)
    }

    /// YouTube Music's songs for the names. A repost's title holds its real
    /// artist, so the uploader is left out of the words then.
    pub(crate) async fn releases(&self, names: &[Name], out: &mut Others) -> Vec<Release> {
        let first = &names.get(1).unwrap_or(&names[0]).song;
        let artist = first.artist.as_deref().unwrap_or_default();
        let words = format!("{artist} {}", first.title);
        let got = self.ytm.search(words.trim()).await;
        out.searched = got.is_ok();
        let mut all = out.answered("youtube_music", got);
        if names.len() == 1 && out.searched && matching(names, &all).is_empty() {
            let got = self.ytm.search(&first.title).await;
            all.extend(out.answered("youtube_music", got));
        }
        all
    }

    /// The name the song was released under, when it isn't one tried already.
    pub(crate) async fn release_name(
        &self,
        song: &lrclib::Song,
        names: &[Name],
        official: &[&Release],
    ) -> Option<Name> {
        let found = match (official.first(), &self.deezer) {
            (Some(r), _) => Some((*r).clone()),
            (None, Some(deezer)) => {
                let s = &names.get(1).unwrap_or(&names[0]).song;
                let artist = s.artist.as_deref().unwrap_or_default();
                let words = format!("{artist} {}", s.title);
                let all = deezer.search(words.trim()).await.unwrap_or_else(|e| {
                    tracing::info!(error = %e, "searching Deezer failed");
                    Vec::new()
                });
                matching(names, &all).first().map(|r| (*r).clone())
            }
            _ => None,
        }?;
        let name = Name::of_release(&found.title, &found.artist, song);
        (!names.iter().any(|n| name.same_as(n))).then_some(name)
    }
}
