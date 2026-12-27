//! Cleaning a download's title and artists.
//!
//! The rules are in [`murmur_core::names`]. Here they're applied to a finished
//! download: the cleaned names go into the database and the file's tags, the
//! names from before are kept on the job so the user can undo, and a change
//! Murmur isn't sure about is kept as a suggestion instead of being applied.

use std::path::Path;

use murmur_core::files::{self, Backup};
use murmur_core::names::{self, Names};
use murmur_core::tags;
use murmur_core::tracks::{self, Track};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::jobs::{self, Job};

/// A song's title and artist line, as the app showed or a file held them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    pub title: Option<String>,
    pub artist: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Current {
    /// The cleaned names (the default after a download).
    Cleaned,
    /// The names from before cleaning, after an undo.
    Original,
    /// The suggestion, applied by the user.
    Suggestion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionState {
    Pending,
    Dismissed,
}

/// What cleaning did to a download, stored on its job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NameChanges {
    /// What the app would have shown without cleaning.
    pub original: Shown,
    pub cleaned: Names,
    /// The file's own title and artist before Murmur wrote to it. `None`
    /// when the file's tags couldn't be read, so they were left alone.
    pub file_original: Option<Shown>,
    pub suggestion: Option<Names>,
    pub suggestion_state: Option<SuggestionState>,
    pub current: Current,
}

impl NameChanges {
    /// Whether cleaning changed what the app shows.
    pub fn changed(&self) -> bool {
        self.original.title.as_deref() != Some(self.cleaned.title.as_str())
            || self.original.artist != self.cleaned.artist()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Back to the names from before cleaning.
    Undo,
    /// Apply the suggestion.
    Apply,
    /// Stop showing the suggestion.
    Dismiss,
}

/// Cleans a finished download: writes the names into the file, and returns
/// the names for the database with what to remember on the job. `before` is
/// what the app would show without cleaning. `shown` is the streaming entry's
/// names when the song was in the library already: they win unless the site's
/// own data names the same song (it often lists the artists better).
pub fn on_download(
    conn: &Connection,
    file: &Path,
    source: &names::SourceNames,
    shown: Option<&names::SourceNames>,
    before: Shown,
) -> (Names, Option<NameChanges>) {
    let from_site = names::clean(source);
    let c = match shown.map(names::clean) {
        Some(s) if names::title_key(&s.names.title) != names::title_key(&from_site.names.title) => {
            s
        }
        _ => from_site,
    };
    let file_original = match tags::read_names(file) {
        Ok((title, artist)) => Some(Shown { title, artist }),
        Err(e) => {
            tracing::warn!(file = %file.display(), "tags not read, so not cleaned in the file: {e}");
            None
        }
    };
    let mut written = file_original.clone();
    if let Some(orig) = &file_original {
        let want = Shown {
            title: Some(c.names.title.clone()),
            artist: c.names.file_artist(),
        };
        if *orig != want {
            // The file was made moments ago by this download: no backup.
            if let Err(e) = files::write_names(
                conn,
                file,
                &c.names.title,
                c.names.file_artist().as_deref(),
                Backup::No,
            ) {
                tracing::warn!(file = %file.display(), "cleaned names not written to the file: {e}");
                written = None;
            }
        }
    }
    let changes = NameChanges {
        original: before,
        cleaned: c.names.clone(),
        file_original: written,
        suggestion_state: c.suggestion.as_ref().map(|_| SuggestionState::Pending),
        suggestion: c.suggestion,
        current: Current::Cleaned,
    };
    let keep = changes.changed() || changes.suggestion.is_some();
    (c.names, keep.then_some(changes))
}

/// The names an action sets: (app title, app artist, file title, file artist).
type Target = (String, Option<String>, Option<String>, Option<String>);

#[derive(Debug, thiserror::Error)]
pub enum ActionError {
    #[error("no download {0}")]
    NotFound(i64),
    #[error("{0}")]
    Conflict(String),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
}

/// Undoes the cleanup, or applies or dismisses the suggestion. Writes the
/// app's names and, when Murmur wrote the file's, the file's too.
pub fn act(conn: &Connection, job_id: i64, action: Action) -> Result<(Job, Track), ActionError> {
    let job = jobs::get(conn, job_id)?.ok_or(ActionError::NotFound(job_id))?;
    let mut ch = job
        .names
        .clone()
        .ok_or_else(|| ActionError::Conflict("this download's names weren't changed".into()))?;
    let track_id = job
        .track_id
        .ok_or_else(|| ActionError::Conflict("this download has no song yet".into()))?;
    let track = tracks::get(conn, track_id)?.ok_or(ActionError::NotFound(job_id))?;

    let target: Option<Target> = match action {
        Action::Dismiss => {
            if ch.suggestion.is_none() {
                return Err(ActionError::Conflict(
                    "there's no suggestion to dismiss".into(),
                ));
            }
            ch.suggestion_state = Some(SuggestionState::Dismissed);
            None
        }
        Action::Undo => {
            if ch.current == Current::Original {
                return Err(ActionError::Conflict(
                    "the original names are already back".into(),
                ));
            }
            ch.current = Current::Original;
            let title = ch
                .original
                .title
                .clone()
                .unwrap_or_else(|| track.title.clone());
            let file = ch.file_original.clone();
            Some((
                title,
                ch.original.artist.clone(),
                file.as_ref().and_then(|f| f.title.clone()),
                file.and_then(|f| f.artist),
            ))
        }
        Action::Apply => {
            let s = ch
                .suggestion
                .clone()
                .ok_or_else(|| ActionError::Conflict("there's no suggestion to apply".into()))?;
            if ch.current == Current::Suggestion {
                return Err(ActionError::Conflict(
                    "the suggestion is already applied".into(),
                ));
            }
            ch.current = Current::Suggestion;
            Some((
                s.title.clone(),
                s.artist(),
                Some(s.title.clone()),
                s.file_artist(),
            ))
        }
    };

    if let Some((title, artist, file_title, file_artist)) = target {
        // The file first: if it can't be written, nothing changes.
        if ch.file_original.is_some() {
            if let Some(path) = &track.file_path {
                let ft = file_title.unwrap_or_else(|| title.clone());
                files::write_names(
                    conn,
                    Path::new(path),
                    &ft,
                    file_artist.as_deref(),
                    Backup::Yes,
                )
                .map_err(|e| {
                    ActionError::Conflict(format!("the file's tags couldn't be written: {e}"))
                })?;
            }
        }
        tracks::rename(conn, track_id, &title, artist.as_deref())?;
    }
    let job = jobs::set_names(conn, job_id, Some(&ch))?;
    let track = tracks::get(conn, track_id)?.ok_or(ActionError::NotFound(job_id))?;
    Ok((job, track))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(title: &str, uploader: &str) -> names::SourceNames {
        names::SourceNames {
            title: title.into(),
            uploader: Some(uploader.into()),
            ..Default::default()
        }
    }

    #[test]
    fn nothing_is_kept_when_nothing_changed() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("missing.opus");
        let db = murmur_core::Database::open_in_memory().unwrap();
        let (n, ch) = on_download(
            &db.conn(),
            &p,
            &source("Song", "Artist"),
            None,
            Shown {
                title: Some("Song".into()),
                artist: Some("Artist".into()),
            },
        );
        assert_eq!(n.title, "Song");
        assert!(ch.is_none());
    }

    #[test]
    fn a_change_is_kept_even_when_the_file_cant_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("missing.opus");
        let db = murmur_core::Database::open_in_memory().unwrap();
        let (n, ch) = on_download(
            &db.conn(),
            &p,
            &source("Artist - Song (Official Video)", "ArtistVEVO"),
            None,
            Shown {
                title: Some("Artist - Song (Official Video)".into()),
                artist: Some("ArtistVEVO".into()),
            },
        );
        assert_eq!(n.title, "Song");
        let ch = ch.unwrap();
        assert!(ch.changed());
        assert_eq!(ch.file_original, None);
        assert_eq!(ch.current, Current::Cleaned);
    }
}
