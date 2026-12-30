//! Sharing the user's own lyrics to LRCLIB, so others get them without
//! timing them again. Never automatic: each upload is the user's click, after
//! seeing what goes up. Only their work is offered (words they added, or
//! timings they made), never what a site already has.

use murmur_core::tracks;
use serde::{Deserialize, Serialize};

use crate::lrc::{Line, Lyrics as Words};
use crate::own::{self, Own};
use crate::store::Found;
use crate::{lrclib, versions, LookupError, Lyrics, Song, SongRef};

const MAX_NAME: usize = 200;
/// LRCLIB takes songs up to an hour.
const MAX_SECONDS: f64 = 3600.0;

/// The names lyrics are published under.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Names {
    pub title: String,
    pub artist: String,
    pub album: String,
}

/// What sharing would do.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Preview {
    /// Why they can't be shared, in words for the user; `None` when they can.
    pub blocked: Option<&'static str>,
    #[serde(flatten)]
    pub names: Names,
    pub duration: Option<f64>,
    /// With their timings, or only the words.
    pub synced: bool,
    /// The times were found automatically.
    pub auto: bool,
    /// LRCLIB has lyrics for this song already: these take their place.
    pub replaces: bool,
}

/// `[mm:ss.xx] words`, as LRC files and LRCLIB write it.
fn lrc_of(lines: &[Line]) -> String {
    lines
        .iter()
        .map(|l| {
            let cs = (l.time * 100.0).round() as u64;
            let (m, s, c) = (cs / 6000, cs / 100 % 60, cs % 100);
            format!("[{m:02}:{s:02}.{c:02}] {}", l.text)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Synced lyrics that follow the song all the way: none left untimed.
fn timed(words: &Words) -> Option<&[Line]> {
    words
        .synced
        .as_deref()
        .filter(|l| l.iter().all(|l| !l.untimed))
}

/// The same words at the same moments as a version found for the song.
fn already_found(mine: &[Line], theirs: &[&Found]) -> bool {
    let key = |lines: &[Line]| -> Vec<(u64, String)> {
        lines
            .iter()
            .filter(|l| !l.text.trim().is_empty())
            .map(|l| ((l.time * 10.0).round() as u64, l.text.to_lowercase()))
            .collect()
    };
    let mine = key(mine);
    theirs
        .iter()
        .filter_map(|f| f.lyrics.synced.as_deref())
        .any(|t| key(t) == mine)
}

/// Why these can't be shared, judging by the lyrics alone.
fn blocked(own: &Own, words: &Words, found: &[&Found]) -> Option<&'static str> {
    let edited = own
        .edited
        .unwrap_or_else(|| own::shares_lines(&own.lines, found));
    let some_timed = own
        .lines
        .iter()
        .any(|l| !l.text.is_empty() && l.time.is_some());
    match timed(words) {
        Some(lines) if already_found(lines, found) => {
            Some("A lyrics site already has these timings, so there's nothing new to share.")
        }
        Some(_) => None,
        None if some_timed => Some("Some lines have no time yet. Time every line, then share."),
        None if edited => {
            Some("These words came from another site. Time them, and you can share your timings.")
        }
        None => None,
    }
}

impl Lyrics {
    /// The user's lyrics for the song as they'd be uploaded.
    fn to_share(&self, r: &SongRef) -> Result<(Song, Preview, Words), LookupError> {
        let song = self.resolve(r)?;
        let own = self
            .own(&song)
            .ok_or_else(|| LookupError::NotFound("you have no lyrics of your own here".into()))?;
        let e = self.cached(&song.key);
        let found = versions(e.as_ref());
        let words = own.found(false).lyrics;
        let album = match song.track_id {
            Some(id) => tracks::get(&self.db.conn(), id)?.and_then(|t| t.album),
            None => None,
        };
        let title = song.title.trim().to_string();
        let preview = Preview {
            blocked: blocked(&own, &words, &found),
            names: Names {
                // A song on no album is filed as a single of its own name.
                album: album
                    .filter(|a| !a.trim().is_empty())
                    .unwrap_or_else(|| title.clone()),
                artist: song.artist.clone().unwrap_or_default(),
                title,
            },
            duration: song.duration.map(f64::round),
            synced: timed(&words).is_some(),
            auto: own.auto,
            replaces: false,
        };
        let preview = match preview.duration {
            Some(d) if (1.0..=MAX_SECONDS).contains(&d) => preview,
            _ => Preview {
                blocked: Some("LRCLIB needs the song's length, and it isn't known."),
                ..preview
            },
        };
        Ok((song, preview, words))
    }

    /// Looks at what LRCLIB has now: plain words never replace synced ones.
    /// Its not answering blocks nothing here; an upload would fail anyway.
    async fn against_lrclib(&self, song: &Song, mut p: Preview, names: &Names) -> Preview {
        if p.blocked.is_some() {
            return p;
        }
        let asked = lrclib::Song {
            title: names.title.clone(),
            artist: Some(names.artist.clone()),
            duration: song.duration,
        };
        if let Ok((Some(theirs), _)) = self.lrclib.find(&asked).await {
            p.replaces = true;
            if theirs.synced.is_some() && !p.synced {
                p.blocked = Some(
                    "LRCLIB already has synced lyrics for this song. Time yours to share them.",
                );
            }
        }
        p
    }

    pub async fn share_preview(&self, r: &SongRef) -> Result<Preview, LookupError> {
        let (song, preview, _) = self.to_share(r)?;
        let names = preview.names.clone();
        Ok(self.against_lrclib(&song, preview, &names).await)
    }

    /// Publishes the user's lyrics under `names`.
    pub async fn share(&self, r: &SongRef, names: Names) -> Result<(), LookupError> {
        let tidy = |s: &str, what: &str| {
            let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
            if s.is_empty() || s.chars().count() > MAX_NAME {
                Err(LookupError::Invalid(format!("check the {what}")))
            } else {
                Ok(s)
            }
        };
        let names = Names {
            title: tidy(&names.title, "title")?,
            artist: tidy(&names.artist, "artist")?,
            album: tidy(&names.album, "album")?,
        };
        let (song, preview, words) = self.to_share(r)?;
        let preview = self.against_lrclib(&song, preview, &names).await;
        if let Some(why) = preview.blocked {
            return Err(LookupError::Invalid(why.into()));
        }
        let upload = lrclib::Upload {
            track_name: names.title,
            artist_name: names.artist,
            album_name: names.album,
            duration: preview.duration.expect("checked above"),
            plain_lyrics: words.plain.clone(),
            synced_lyrics: timed(&words).map(lrc_of),
        };
        self.lrclib.publish(&upload).await.map_err(|e| {
            tracing::info!(error = %e, "sharing lyrics to LRCLIB failed");
            LookupError::Db("LRCLIB didn't take them; try again in a bit".into())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_written_as_lrc() {
        let lines = [
            Line::new(5.0, "one"),
            Line::new(65.349, ""),
            Line::new(3600.0, "end"),
        ];
        assert_eq!(
            lrc_of(&lines),
            "[00:05.00] one\n[01:05.35] \n[60:00.00] end"
        );
    }
}
