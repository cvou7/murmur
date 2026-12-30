//! "Look up lyrics…": every version the sites have under the names the user
//! typed, for them to read and pick. The song's other names are searched too
//! ([`crate::search_name`]). Nothing has to match exactly here, since they
//! choose. A pick is kept like one from the source menu, and can be
//! undone while the app is open.

use std::collections::HashSet;

use murmur_core::names::{self, MatchKey};
use serde::{Deserialize, Serialize};

use crate::bulk::Had;
use crate::lrc::Lyrics as Words;
use crate::other_names::{matching, Others, TRY_RELEASES};
use crate::search_name::{self, Name};
use crate::store::Found;
use crate::{
    best_of, kind_of, own, store, Answer, LookupError, Lyrics, Song, SongRef, ALL_SITES,
    WORDS_FIRST,
};

/// The most results shown from one site.
const PER_SITE: usize = 15;
/// NetEase gives each song's words with one more request: only this many.
const NETEASE_TRIES: usize = 6;

/// One site's entry that has words.
#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub source: String,
    /// What the site calls the entry, to pick it by.
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration: Option<f64>,
    /// `word`, `line`, `plain` or `instrumental`.
    pub kind: &'static str,
    pub lyrics: Words,
}

#[derive(Debug, Serialize)]
pub struct Results {
    pub results: Vec<Hit>,
    /// Sites that didn't answer.
    pub failed: Vec<&'static str>,
}

/// What a pick replaced.
pub(crate) struct Replaced {
    key: String,
    had: Option<Had>,
    own_shown: bool,
}

#[derive(Debug, Serialize)]
pub struct Picked {
    pub answer: Answer,
    /// Hand back to [`Lyrics::undo_pick`].
    pub undo: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Pick {
    pub source: String,
    pub id: String,
}

fn hit(source: &str, id: String, title: &str, artist: &str, lyrics: Words) -> Hit {
    let found = Found {
        lyrics,
        source: source.into(),
        note: None,
    };
    let kind = match found.lyrics.instrumental {
        true => "instrumental",
        false => kind_of(&found),
    };
    Hit {
        source: found.source,
        id,
        title: title.into(),
        artist: artist.into(),
        album: None,
        duration: None,
        kind,
        lyrics: found.lyrics,
    }
}

/// Whether the entry is by one of the artists, and has the title too, under
/// whichever of the song's names it fits best.
fn fit(title: &str, artist: &str, wanted: &[MatchKey]) -> (bool, bool) {
    let k = MatchKey::new(&search_name::clean(title), Some(artist), None);
    wanted
        .iter()
        .map(|w| {
            let artist = w.artists.iter().any(|a| k.artists.contains(a));
            (artist, k.title == w.title)
        })
        .max()
        .unwrap_or_default()
}

/// Best first: by one of the song's artists, the same title, synced, then the
/// closest length.
fn sort(hits: &mut [Hit], wanted: &[MatchKey]) {
    let rank = |h: &Hit| {
        let (artist, title) = fit(&h.title, &h.artist, wanted);
        let timing = match h.kind {
            "word" => 0,
            "line" => 1,
            "plain" => 2,
            _ => 3,
        };
        let off = match (wanted[0].duration, h.duration) {
            (Some(a), Some(b)) => (a - b).abs(),
            _ => f64::MAX,
        };
        ((!artist, !title, timing), off)
    };
    hits.sort_by(|a, b| {
        let (a, b) = (rank(a), rank(b));
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
}

impl Lyrics {
    /// Searches the sites for `title` and `artist` (the song's own when not
    /// given). The song's own video is asked whatever was typed.
    pub async fn look_up_all(
        &self,
        r: &SongRef,
        title: Option<String>,
        artist: Option<String>,
    ) -> Result<Results, LookupError> {
        let song = self.resolve(r)?;
        let title = title.unwrap_or_else(|| song.title.clone());
        let title = title.trim();
        if title.is_empty() {
            return Err(LookupError::Invalid("type a title to search for".into()));
        }
        let artist = artist.or_else(|| song.artist.clone()).unwrap_or_default();
        let artist = artist.trim();
        let typed = crate::lrclib::Song {
            title: crate::romanize::without_reading(title).to_string(),
            artist: (!artist.is_empty()).then(|| artist.to_string()),
            duration: song.duration,
        };
        let names = search_name::readings(&typed);
        let mut asked_for = vec![typed.clone()];
        for n in &names {
            if asked_for.iter().all(|s| s.title != n.song.title) {
                asked_for.push(n.song.clone());
            }
        }
        let mut wanted: Vec<MatchKey> = vec![typed.key()];
        wanted.extend(names.iter().map(|n| n.song.key()));
        let (mut video, mut lrclib, mut netease, (releases, release)) = tokio::join!(
            self.video_hits(&song),
            self.lrclib_hits(&asked_for),
            self.netease_hits(&asked_for),
            self.release_hits(&song, &typed, &names),
        );
        // Nothing under its own names: the one it was released under.
        let known = |hits: &anyhow::Result<Vec<Hit>>| {
            hits.iter()
                .flatten()
                .any(|h| fit(&h.title, &h.artist, &wanted) == (true, true))
        };
        if let Some(name) = release.filter(|_| !known(&lrclib) && !known(&netease)) {
            let name = [name.song];
            let (l, n) = tokio::join!(self.lrclib_hits(&name), self.netease_hits(&name));
            for (hits, more) in [(&mut lrclib, l), (&mut netease, n)] {
                if let (Ok(hits), Ok(more)) = (hits, more) {
                    hits.extend(more);
                }
            }
            wanted.push(name[0].key());
        }
        if let Ok(hits) = &mut video {
            hits.extend(releases);
        }
        let mut results = Vec::new();
        let mut failed = Vec::new();
        let mut asked = 2;
        if song.video_id.is_some() {
            asked += 1;
        }
        for (name, got) in [
            ("youtube_music", video),
            ("lrclib", lrclib),
            ("netease", netease),
        ] {
            match got {
                Ok(mut hits) => {
                    sort(&mut hits, &wanted);
                    // The same words filed twice are one choice.
                    let mut seen = HashSet::new();
                    hits.retain(|h| {
                        seen.insert((h.kind, h.lyrics.plain.clone(), h.title.to_lowercase()))
                    });
                    hits.truncate(PER_SITE);
                    results.extend(hits);
                }
                Err(e) => {
                    tracing::info!(error = %e, site = name, "looking lyrics up failed");
                    failed.push(name);
                }
            }
        }
        if results.is_empty() && failed.len() == asked {
            return Err(LookupError::Db(
                "couldn't reach the lyrics sites; try again in a bit".into(),
            ));
        }
        sort(&mut results, &wanted);
        Ok(Results { results, failed })
    }

    async fn video_hits(&self, song: &Song) -> anyhow::Result<Vec<Hit>> {
        let Some(v) = &song.video_id else {
            return Ok(Vec::new());
        };
        let Some((lyrics, _)) = self.ytm.find(v).await? else {
            return Ok(Vec::new());
        };
        let artist = song.artist.as_deref().unwrap_or_default();
        let mut h = hit("youtube_music", v.clone(), &song.title, artist, lyrics);
        h.duration = song.duration;
        Ok(vec![h])
    }

    /// Lyrics of the song's release on YouTube Music, and the name it has
    /// there or on Deezer. Extra: it not answering is no failure.
    async fn release_hits(
        &self,
        song: &Song,
        typed: &crate::lrclib::Song,
        names: &[Name],
    ) -> (Vec<Hit>, Option<Name>) {
        let releases = self.releases(names, &mut Others::default()).await;
        let official = matching(names, &releases);
        let mut hits = Vec::new();
        for r in official.iter().take(TRY_RELEASES) {
            let Some(id) = r
                .video_id
                .as_ref()
                .filter(|v| Some(*v) != song.video_id.as_ref())
            else {
                continue;
            };
            if let Ok(Some((lyrics, _))) = self.ytm.find(id).await {
                let mut h = hit("youtube_music", id.clone(), &r.title, &r.artist, lyrics);
                h.album = r.album.clone();
                h.duration = r.duration;
                hits.push(h);
            }
        }
        (hits, self.release_name(typed, names, &official).await)
    }

    async fn lrclib_hits(&self, names: &[crate::lrclib::Song]) -> anyhow::Result<Vec<Hit>> {
        let mut records = Vec::new();
        for (i, name) in names.iter().enumerate() {
            match self.lrclib.every_match(name).await {
                Ok(more) => records.extend(more),
                // The song's own name answered already.
                Err(e) if i > 0 => tracing::info!(error = %e, "LRCLIB failed for another name"),
                Err(e) => return Err(e),
            }
        }
        let mut seen = HashSet::new();
        records.retain(|r| seen.insert(r.id));
        Ok(records
            .into_iter()
            .filter_map(|r| {
                let lyrics = r.lyrics()?;
                let mut h = hit(
                    "lrclib",
                    r.id.to_string(),
                    &r.track_name,
                    &r.artist_name,
                    lyrics,
                );
                h.album = r.album_name.filter(|a| !a.trim().is_empty());
                h.duration = r.duration;
                Some(h)
            })
            .collect())
    }

    async fn netease_hits(&self, names: &[crate::lrclib::Song]) -> anyhow::Result<Vec<Hit>> {
        let mut records = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let title = names::strip_video_words(&name.title);
            let artist = name.artist.as_deref().unwrap_or_default();
            let first = artist.split([',', ';', '&']).next().unwrap_or("").trim();
            match self.netease.search(format!("{first} {title}").trim()).await {
                Ok(more) => records.extend(more),
                Err(e) if i > 0 => tracing::info!(error = %e, "NetEase failed for another name"),
                Err(e) => return Err(e),
            }
            // The site may know the artist by another name: the title alone too.
            if !first.is_empty() {
                records.extend(self.netease.search(&title).await.unwrap_or_default());
            }
        }
        let mut seen = HashSet::new();
        records.retain(|r| seen.insert(r.id));
        // Words are fetched one by one: for the likeliest songs only.
        let wanted: Vec<MatchKey> = names.iter().map(|n| n.key()).collect();
        records.sort_by_key(|r| std::cmp::Reverse(fit(&r.title, &r.artist, &wanted)));
        let mut hits = Vec::new();
        for r in records.into_iter().take(NETEASE_TRIES) {
            match self.netease.lyric(r.id).await {
                Ok(Some(lyrics)) => {
                    let mut h = hit("netease", r.id.to_string(), &r.title, &r.artist, lyrics);
                    h.album = r.album;
                    h.duration = r.duration;
                    hits.push(h);
                }
                Ok(None) => {}
                Err(e) => tracing::debug!(error = %e, "NetEase lyric failed"),
            }
        }
        Ok(hits)
    }

    /// The entry's words, asked for again: a pick names an entry, it never
    /// hands Murmur the words.
    async fn entry_words(&self, pick: &Pick) -> Result<Option<Words>, LookupError> {
        let number = || {
            pick.id
                .parse::<i64>()
                .map_err(|_| LookupError::Invalid("no such entry".into()))
        };
        let got = match pick.source.as_str() {
            "lrclib" => self
                .lrclib
                .by_id(number()?)
                .await
                .map(|r| r.and_then(|r| r.lyrics())),
            "netease" => self.netease.lyric(number()?).await,
            "youtube_music" => {
                // The song's own video, or its release's.
                if !crate::ytm::is_video_id(&pick.id) {
                    return Err(LookupError::Invalid("no such entry".into()));
                }
                self.ytm.find(&pick.id).await.map(|f| f.map(|(l, _)| l))
            }
            _ => return Err(LookupError::Invalid("no such lyrics site".into())),
        };
        got.map_err(|e| LookupError::Db(format!("couldn't fetch those lyrics: {e}")))
    }

    /// Shows the picked entry's lyrics. What was there stays in the source
    /// menu, the user's own included.
    pub async fn pick(&self, r: &SongRef, pick: &Pick) -> Result<Picked, LookupError> {
        let song = self.resolve(r)?;
        let lyrics = self
            .entry_words(pick)
            .await?
            .ok_or_else(|| LookupError::NotFound("those lyrics aren't there any more".into()))?;
        let had = self.had(&song.key);
        let mut others = match &had {
            Some(h) => h.found.iter().chain(&h.others).cloned().collect(),
            // Nothing looked at yet: the file's own are what it has.
            None => Vec::from_iter(self.file_lyrics(&song).await),
        };
        others.retain(|f| f.source != pick.source);
        // The order "Look up" would have put them in.
        if let Some(i) = best_of(&others) {
            others.swap(0, i);
        }
        let mut tried = vec!["online", ALL_SITES, WORDS_FIRST, "chosen"];
        if song.file.is_some() {
            tried.push("file");
        }
        let found = Found {
            lyrics,
            source: pick.source.clone(),
            note: Some("Picked by you".into()),
        };
        let mut e = song.entry(Some(found), &tried);
        e.others = Some(others);
        e.possible = Some(Vec::new());
        let own = self.own(&song);
        {
            let conn = self.db.conn();
            store::put(&conn, &e)?;
            if let Some(o) = &own {
                own::set_shown(&conn, o.id, false)?;
            }
        }
        let undo = {
            let mut picks = self.picks.lock().unwrap_or_else(|e| e.into_inner());
            picks.push(Replaced {
                key: song.key.clone(),
                had,
                own_shown: own.is_some_and(|o| o.shown),
            });
            picks.len() as u64 - 1
        };
        let answer = self.answer(&song, self.cached(&song.key));
        Ok(Picked { answer, undo })
    }

    /// Puts back what the song had before that pick.
    pub fn undo_pick(&self, r: &SongRef, undo: u64) -> Result<Answer, LookupError> {
        let song = self.resolve(r)?;
        let replaced = {
            let picks = self.picks.lock().unwrap_or_else(|e| e.into_inner());
            picks
                .get(undo as usize)
                .filter(|p| p.key == song.key)
                .map(|p| (p.had.clone(), p.own_shown))
        };
        let Some((had, own_shown)) = replaced else {
            return Err(LookupError::NotFound(
                "that can't be undone any more".into(),
            ));
        };
        self.put_back(&song, had)?;
        if let (true, Some(o)) = (own_shown, self.own(&song)) {
            own::set_shown(&self.db.conn(), o.id, true)?;
        }
        Ok(self.answer(&song, self.cached(&song.key)))
    }
}
