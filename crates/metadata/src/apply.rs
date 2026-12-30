//! Writing what the user took, and taking it back.
//!
//! The app's details always change. Murmur's own downloads also get their
//! file tags written (a backup copy first; the core gate refuses any file
//! Murmur didn't make, or one changed since). Files the library scan found
//! are left as they are: only the app's details change.

use std::path::Path;

use murmur_core::files::{self, Backup};
use murmur_core::names::{ARTIST_JOIN, FILE_ARTIST_JOIN};
use murmur_core::tags::{self, Details};
use murmur_core::tracks::{self, Chosen};
use murmur_core::{song_edits, Database};
use serde::{Deserialize, Serialize};

use crate::candidate::{Candidate, Current, Field};

/// The file's own tags, for a Murmur download.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct FileTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub released: Option<String>,
}

/// A song's details as Look up can change them.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// The release date kept for the song (not one read from elsewhere).
    pub released: Option<String>,
    pub chosen: Chosen,
    /// Only for Murmur's own downloads.
    pub file: Option<FileTags>,
}

impl Snapshot {
    /// The app's part, for "has anything changed the song since".
    pub(crate) fn app(
        &self,
    ) -> (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Chosen,
    ) {
        (
            self.title.clone(),
            self.artist.clone(),
            self.album.clone(),
            self.released.clone(),
            self.chosen.clone(),
        )
    }
}

/// Where the song's file is, when it's one Murmur made and can write.
fn own_file(db: &Database, t: &tracks::Track) -> Option<String> {
    let p = t.file_path.as_deref()?;
    let path = Path::new(p);
    (path.is_file() && files::is_owned(&db.conn(), path)).then(|| p.to_string())
}

/// Whether the song has a file Murmur won't write (one the library scan found).
pub fn file_left_alone(db: &Database, t: &tracks::Track) -> bool {
    t.file_path
        .as_deref()
        .is_some_and(|p| Path::new(p).is_file())
        && own_file(db, t).is_none()
}

pub fn snapshot(db: &Database, track_id: i64) -> anyhow::Result<Snapshot> {
    let conn = db.conn();
    let Some(t) = tracks::get(&conn, track_id)? else {
        anyhow::bail!("song {track_id} isn't in the library");
    };
    let released = tracks::kept_released(&conn, track_id)?;
    let chosen = tracks::chosen(&conn, track_id)?;
    drop(conn);
    let file = own_file(db, &t).map(|p| {
        let info = tags::read(Path::new(&p)).unwrap_or_default();
        FileTags {
            title: info.title,
            artist: (!info.artists.is_empty()).then(|| info.artists.join(FILE_ARTIST_JOIN)),
            album: info.album,
            released: info.released,
        }
    });
    Ok(Snapshot {
        title: t.title,
        artist: t.artist,
        album: t.album,
        released,
        chosen,
        file,
    })
}

/// The song as Look up compares it: what screens show.
pub fn current(db: &Database, track_id: i64) -> anyhow::Result<Current> {
    let conn = db.conn();
    let Some(t) = tracks::get(&conn, track_id)? else {
        anyhow::bail!("song {track_id} isn't in the library");
    };
    let released = tracks::release_dates(&conn)?.remove(&track_id);
    let chosen = tracks::chosen(&conn, track_id)?;
    Ok(Current {
        title: t.title,
        artist: t.artist,
        album: t.album.filter(|a| !a.trim().is_empty()),
        kind: t.release_kind,
        released,
        duration: t.duration,
        chosen_cover: chosen.cover_url,
    })
}

/// The details a file's folder or name can come from.
fn details(s: &Snapshot) -> (&str, Option<&str>, Option<&str>, Option<&str>) {
    (
        &s.title,
        s.artist.as_deref(),
        s.album.as_deref(),
        s.released.as_deref(),
    )
}

/// Writes the taken fields of a candidate. Returns the song before and after.
pub fn apply(
    db: &Database,
    track_id: i64,
    c: &Candidate,
    fields: &[Field],
) -> anyhow::Result<(Snapshot, Snapshot)> {
    let before = snapshot(db, track_id)?;
    let take = |f: Field| fields.contains(&f);
    let title = if take(Field::Title) && !c.title.trim().is_empty() {
        c.title.trim().to_string()
    } else {
        before.title.clone()
    };
    let artist = if take(Field::Artist) && !c.artists.is_empty() {
        Some(c.artists.join(ARTIST_JOIN))
    } else {
        before.artist.clone()
    };
    let album = take(Field::Album).then(|| c.album.clone()).flatten();
    let released = take(Field::Released)
        .then(|| c.released.as_deref().and_then(tracks::tidy_date))
        .flatten();
    let mut chosen = before.chosen.clone();
    if take(Field::Kind) {
        if let Some(k) = c
            .kind
            .clone()
            .filter(|k| ["album", "ep", "single"].contains(&k.as_str()))
        {
            chosen.kind = Some(k);
        }
    }
    if take(Field::Cover) {
        if let Some(u) = c.cover_url.clone().filter(|u| u.starts_with("https://")) {
            chosen.cover_url = Some(u);
        }
    }
    if released.is_some() {
        chosen.date_taken = true;
    }

    let t = {
        let conn = db.conn();
        tracks::rename(&conn, track_id, &title, artist.as_deref())?;
        if let Some(a) = &album {
            tracks::set_album(&conn, track_id, Some(a))?;
        }
        if let Some(d) = &released {
            tracks::set_released(&conn, track_id, Some(d))?;
        }
        tracks::set_chosen(&conn, track_id, &chosen)?;
        tracks::get(&conn, track_id)?.expect("still there")
    };

    if let Some(p) = own_file(db, &t) {
        let file_artist = (take(Field::Artist) && !c.artists.is_empty())
            .then(|| c.artists.join(FILE_ARTIST_JOIN))
            .or_else(|| before.file.as_ref().and_then(|f| f.artist.clone()));
        let file_title = if take(Field::Title) {
            title.clone()
        } else {
            before
                .file
                .as_ref()
                .and_then(|f| f.title.clone())
                .unwrap_or(title.clone())
        };
        let d = Details {
            title: &file_title,
            artist: file_artist.as_deref(),
            album: album.as_ref().map(|a| Some(a.as_str())),
            date: released.as_ref().map(|d| Some(d.as_str())),
        };
        if let Err(e) = files::write_details(&db.conn(), Path::new(&p), &d, Backup::Yes) {
            tracing::warn!(file = %p, "looked-up details not written into the file: {e}");
        }
    }
    let after = snapshot(db, track_id)?;
    if details(&before) != details(&after) {
        song_edits::edited(&db.conn(), track_id)?;
    }
    if let (true, Some(line), Some(first)) = (
        after.artist != before.artist,
        &after.artist,
        c.artists.first(),
    ) {
        let over = t
            .file_path
            .as_deref()
            .and_then(|p| tags::read(Path::new(p)).ok())
            .and_then(|i| i.album_artist);
        song_edits::pick_artists(&db.conn(), track_id, line, first, over.as_deref())?;
    }
    Ok((before, after))
}

/// Why Undo can't go ahead.
#[derive(Debug)]
pub enum UndoError {
    /// Something else changed the song since: undoing would lose that.
    ChangedSince,
    Failed(anyhow::Error),
}

impl From<anyhow::Error> for UndoError {
    fn from(e: anyhow::Error) -> Self {
        UndoError::Failed(e)
    }
}

impl From<rusqlite::Error> for UndoError {
    fn from(e: rusqlite::Error) -> Self {
        UndoError::Failed(e.into())
    }
}

/// Whether undoing would still put the song back as it was.
pub fn can_undo(db: &Database, track_id: i64, after: &Snapshot) -> bool {
    snapshot(db, track_id).is_ok_and(|now| now.app() == after.app())
}

/// Puts the song back as `before`, if nothing changed it since `after`.
pub fn undo(
    db: &Database,
    track_id: i64,
    before: &Snapshot,
    after: &Snapshot,
) -> Result<(), UndoError> {
    if !can_undo(db, track_id, after) {
        return Err(UndoError::ChangedSince);
    }
    let t = {
        let conn = db.conn();
        tracks::rename(&conn, track_id, &before.title, before.artist.as_deref())?;
        tracks::set_album(&conn, track_id, before.album.as_deref())?;
        tracks::restore_released(&conn, track_id, before.released.as_deref())?;
        tracks::set_chosen(&conn, track_id, &before.chosen)?;
        tracks::get(&conn, track_id)?.expect("still there")
    };
    if let (Some(f), Some(p)) = (&before.file, own_file(db, &t)) {
        let title = f.title.clone().unwrap_or(before.title.clone());
        let d = Details {
            title: &title,
            artist: f.artist.as_deref(),
            album: Some(f.album.as_deref()),
            date: Some(f.released.as_deref()),
        };
        if let Err(e) = files::write_details(&db.conn(), Path::new(&p), &d, Backup::Yes) {
            tracing::warn!(file = %p, "details not put back in the file: {e}");
        }
    }
    if details(before) != details(after) {
        song_edits::undone(&db.conn(), track_id)?;
    }
    Ok(())
}
