//! Reading a playlist in the background: progress, cancel, and the result
//! for review. Jobs live in memory only; nothing is saved until Import.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use murmur_core::tracks;
use murmur_core::Database;
use serde::Serialize;

use crate::judge::{LibSong, Library, LibraryMatch, Wanted};
use crate::link::{Kind, Link, Site};
use crate::source::{self, Fetch, Playlist, ReadError, SourceTrack, Stream};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Reading,
    Done,
    Failed,
    Cancelled,
}

/// A song in the review.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub index: usize,
    pub title: String,
    pub artists: Vec<String>,
    /// The artists as the app shows them.
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    pub cover: Option<String>,
    pub stream: Option<Stream>,
    pub unavailable: bool,
    pub protected: bool,
    pub library: LibraryMatch,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Review {
    pub link: Link,
    pub site_name: &'static str,
    pub title: String,
    pub owner: Option<String>,
    pub cover: Option<String>,
    /// How many songs the site says the playlist has, when more than read.
    pub total: Option<usize>,
    /// Said when only part of the playlist could be read.
    pub notice: Option<String>,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Serialize)]
pub struct JobView {
    pub id: u64,
    pub state: State,
    pub done: usize,
    pub total: usize,
    pub error: Option<String>,
    pub review: Option<Review>,
}

struct Job {
    view: JobView,
    cancel: Arc<AtomicBool>,
}

#[derive(Clone, Default)]
pub struct Jobs {
    next: Arc<AtomicU64>,
    map: Arc<Mutex<HashMap<u64, Job>>>,
}

/// Jobs kept, newest last; older finished ones are forgotten.
const KEEP: usize = 8;

impl Jobs {
    pub fn start(&self, db: Arc<Database>, fetch: Arc<dyn Fetch>, link: Link) -> JobView {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let view = JobView {
            id,
            state: State::Reading,
            done: 0,
            total: 0,
            error: None,
            review: None,
        };
        {
            let mut map = self.map.lock().unwrap();
            if map.len() >= KEEP {
                let mut old: Vec<u64> = map
                    .iter()
                    .filter(|(_, j)| j.view.state != State::Reading)
                    .map(|(k, _)| *k)
                    .collect();
                old.sort();
                for k in old.into_iter().take(map.len() + 1 - KEEP) {
                    map.remove(&k);
                }
            }
            map.insert(
                id,
                Job {
                    view: view.clone(),
                    cancel: cancel.clone(),
                },
            );
        }
        let jobs = self.clone();
        tokio::spawn(async move {
            let j2 = jobs.clone();
            let progress: source::Progress = Arc::new(move |done, total| {
                j2.update(id, |v| {
                    v.done = done;
                    v.total = total;
                })
            });
            let result = source::read(fetch.as_ref(), &link, progress, cancel.clone()).await;
            if cancel.load(Ordering::Relaxed) {
                jobs.update(id, |v| v.state = State::Cancelled);
                return;
            }
            match result {
                Ok(p) => {
                    let review = tokio::task::spawn_blocking(move || review(&db, link, p)).await;
                    match review {
                        Ok(Ok(r)) => jobs.update(id, |v| {
                            v.state = State::Done;
                            v.review = Some(r);
                        }),
                        Ok(Err(e)) => jobs.fail(id, format!("The library couldn't be read: {e}")),
                        Err(e) => jobs.fail(id, e.to_string()),
                    }
                }
                Err(ReadError::Cancelled) => jobs.update(id, |v| v.state = State::Cancelled),
                Err(ReadError::Site(e)) => jobs.fail(id, e),
            }
        });
        view
    }

    fn update(&self, id: u64, f: impl FnOnce(&mut JobView)) {
        if let Some(j) = self.map.lock().unwrap().get_mut(&id) {
            if j.view.state == State::Reading {
                f(&mut j.view);
            }
        }
    }

    fn fail(&self, id: u64, e: String) {
        self.update(id, |v| {
            v.state = State::Failed;
            v.error = Some(e);
        });
    }

    pub fn get(&self, id: u64) -> Option<JobView> {
        self.map.lock().unwrap().get(&id).map(|j| j.view.clone())
    }

    pub fn cancel(&self, id: u64) -> bool {
        let mut map = self.map.lock().unwrap();
        match map.get_mut(&id) {
            Some(j) => {
                j.cancel.store(true, Ordering::Relaxed);
                if j.view.state == State::Reading {
                    j.view.state = State::Cancelled;
                }
                true
            }
            None => false,
        }
    }
}

fn joined(a: &[String]) -> Option<String> {
    (!a.is_empty()).then(|| a.join(murmur_core::names::ARTIST_JOIN))
}

/// Matches each song to the library: by its own link first (YouTube and
/// SoundCloud songs), then by name and length.
pub fn review(db: &Database, link: Link, p: Playlist) -> rusqlite::Result<Review> {
    let conn = db.conn();
    let lib = Library::load(&conn)?;
    let mut items = Vec::with_capacity(p.tracks.len());
    for (index, t) in p.tracks.into_iter().enumerate() {
        let SourceTrack {
            title,
            artists,
            album,
            duration,
            cover,
            stream,
            unavailable,
            protected,
            alt,
        } = t;
        let by_link = match &stream {
            Some(s) => tracks::find_song(&conn, &s.source, s.source_id.as_deref(), Some(&s.url))?,
            None => None,
        };
        let library = if unavailable {
            LibraryMatch::None
        } else if let Some(t) = by_link {
            LibraryMatch::Matched {
                song: LibSong {
                    downloaded: t.file_path.is_some() && !t.file_missing,
                    track_id: t.id,
                    title: t.title,
                    artist: t.artist,
                    duration: t.duration,
                },
            }
        } else {
            let first = lib.find(&Wanted {
                title: title.clone(),
                artists: artists.clone(),
                duration,
            });
            match (&first, alt) {
                (LibraryMatch::None, Some((t, a))) => lib.find(&Wanted {
                    title: t,
                    artists: a,
                    duration,
                }),
                _ => first,
            }
        };
        items.push(Item {
            index,
            artist: joined(&artists),
            title,
            artists,
            album,
            duration,
            cover,
            stream,
            unavailable,
            protected,
            library,
        });
    }
    let read = items.len();
    let notice = match (p.total, link.site) {
        (Some(t), _) if t > read => Some(format!(
            "{} shows {read} of this playlist's {t} songs on its public page; only those can be imported.",
            link.site.label()
        )),
        (None, Site::Spotify) if read == 100 && link.kind == Kind::Playlist => Some(
            "Spotify's public page lists at most 100 songs, so if this playlist is longer, only its first 100 can be imported."
                .into(),
        ),
        _ => None,
    };
    Ok(Review {
        site_name: link.site.label(),
        link,
        title: p.title,
        owner: p.owner,
        cover: p.cover,
        total: p.total,
        notice,
        items,
    })
}
