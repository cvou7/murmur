//! Saving an edit to one song, and taking it back.

use std::path::Path;

use murmur_core::files;
use murmur_core::names::{ARTIST_JOIN, FILE_ARTIST_JOIN};
use murmur_core::tagedit::{self, Changes, Field};
use murmur_core::{song_edits, tracks, Database};
use rusqlite::Connection;

use crate::store::{self, Edit, Shown};

fn shown(conn: &Connection, t: &tracks::Track) -> rusqlite::Result<Shown> {
    Ok(Shown {
        title: t.title.clone(),
        artist: t.artist.clone(),
        album: t.album.clone(),
        released: tracks::kept_released(conn, t.id)?,
    })
}

fn set_shown(conn: &Connection, id: i64, s: &Shown) -> rusqlite::Result<()> {
    tracks::rename(conn, id, &s.title, s.artist.as_deref())?;
    tracks::set_album(conn, id, s.album.as_deref())?;
    tracks::restore_released(conn, id, s.released.as_deref())
}

/// Artists as the app shows them, from the editor's "A; B".
fn app_artists(v: &str) -> String {
    v.split(FILE_ARTIST_JOIN)
        .collect::<Vec<_>>()
        .join(ARTIST_JOIN)
}

/// The tags a file's folder or name can come from that the app doesn't show.
fn for_folder(v: &tagedit::Values) -> [Option<&String>; 3] {
    [Field::AlbumArtist, Field::Track, Field::Disc].map(|f| v.get(&f))
}

fn tags(t: &tracks::Track) -> tagedit::Values {
    t.file_path
        .as_deref()
        .and_then(|p| tagedit::read(Path::new(p)).ok())
        .unwrap_or_default()
}

/// Notes what the user changed, for auto-organize: only details a file's
/// folder or name can come from.
fn note(
    conn: &Connection,
    id: i64,
    before: &Shown,
    after: &Shown,
    now: &tagedit::Values,
    changes: &Changes,
) -> rusqlite::Result<()> {
    let changed = |f: Field| changes.get(&f).is_some_and(|v| now.get(&f) != v.as_ref());
    if before != after
        || [Field::AlbumArtist, Field::Track, Field::Disc]
            .into_iter()
            .any(changed)
    {
        song_edits::edited(conn, id)?;
    }
    let Some(line) = after.artist.as_deref() else {
        return Ok(());
    };
    // The first artist as the editor lists them, else as the file does.
    let listed = match changes.get(&Field::Artist) {
        Some(v) => v.as_ref(),
        None => now.get(&Field::Artist).filter(|v| app_artists(v) == line),
    };
    let first = listed.and_then(|v| v.split(FILE_ARTIST_JOIN).next());
    if changed(Field::AlbumArtist) {
        song_edits::chose_album_artist(conn, id, line, first.unwrap_or(line))?;
    } else if after.artist != before.artist {
        let over = now.get(&Field::AlbumArtist).map(String::as_str);
        song_edits::pick_artists(conn, id, line, first.unwrap_or(line), over)?;
    }
    Ok(())
}

/// Writes the changes into the song's file, then into the app. The file goes
/// first: if it can't be changed, nothing is.
pub fn save(db: &Database, track_id: i64, changes: &Changes, batch: &str) -> Result<(), String> {
    let conn = db.conn();
    let t = tracks::get(&conn, track_id)
        .map_err(|e| e.to_string())?
        .ok_or("that song isn't in the library")?;
    let path = match t.file_path.as_deref() {
        Some(p) if !t.file_missing => Path::new(p),
        Some(_) => return Err("the song's file isn't there any more".into()),
        None => return Err("the song has no file to edit; download it first".into()),
    };
    let now = tagedit::read(path).map_err(|e| format!("the file's tags can't be read ({e})"))?;
    let before = shown(&conn, &t).map_err(|e| e.to_string())?;
    let mut after = before.clone();
    for (f, v) in changes {
        match f {
            Field::Title => after.title = v.clone().ok_or("a song needs a title")?,
            Field::Artist => after.artist = v.as_deref().map(app_artists),
            Field::Album => after.album = v.clone(),
            Field::Date => after.released = v.clone(),
            _ => {}
        }
    }
    let differs = changes.iter().any(|(f, v)| now.get(f) != v.as_ref());
    if !differs && after == before {
        return Ok(());
    }
    let edit = if differs {
        Some(files::edit_song(&conn, path, changes).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let kept = (|| -> rusqlite::Result<()> {
        let tx = conn.unchecked_transaction()?;
        set_shown(&tx, track_id, &after)?;
        if changes.get(&Field::Date).is_some_and(|d| d.is_none()) {
            // The file says no date now; don't read it again for one.
            tracks::set_released(&tx, track_id, None)?;
        }
        if let Some(e) = &edit {
            tracks::file_changed_here(&tx, track_id, e.was, (e.size, e.modified_ns))?;
        }
        store::add(&tx, track_id, batch, &before, &after, edit.as_ref())?;
        note(&tx, track_id, &before, &after, &now, changes)?;
        tx.commit()
    })();
    if let Err(e) = kept {
        // The app couldn't keep it: the file goes back too.
        if let Some(edit) = &edit {
            if let Err(e) = files::put_back_song(&conn, path, edit) {
                tracing::error!(file = %path.display(), copy = %edit.backup.display(), "tags not put back: {e}");
            }
        }
        return Err(e.to_string());
    }
    Ok(())
}

/// Whether Undo would still put the song back as it was.
pub fn can_undo(conn: &Connection, e: &Edit) -> bool {
    let Ok(Some(t)) = tracks::get(conn, e.track_id) else {
        return false;
    };
    let same = shown(conn, &t).is_ok_and(|s| s == e.after);
    let file = match (&e.file, t.file_path.as_deref()) {
        (Some(f), Some(p)) => files::can_put_back(Path::new(p), f),
        (Some(_), None) => false,
        (None, _) => true,
    };
    same && file
}

/// Puts the song back as it was before the edit: its exact file, and its
/// details in the app. Refused when either was changed since.
pub fn undo(db: &Database, e: &Edit) -> Result<(), String> {
    let conn = db.conn();
    let t = tracks::get(&conn, e.track_id)
        .map_err(|e| e.to_string())?
        .ok_or("the song isn't in the library any more")?;
    if shown(&conn, &t).map_err(|e| e.to_string())? != e.after {
        return Err(format!(
            "{} was changed since, so it was left as it is",
            t.title
        ));
    }
    let tags_before = tags(&t);
    let stamps = match (&e.file, t.file_path.as_deref()) {
        (Some(f), Some(p)) => Some((
            (f.size, f.modified_ns),
            files::put_back_song(&conn, Path::new(p), f).map_err(|e| e.to_string())?,
        )),
        (Some(_), None) => return Err("the song's file isn't there any more".into()),
        (None, _) => None,
    };
    (|| -> rusqlite::Result<()> {
        let tx = conn.unchecked_transaction()?;
        set_shown(&tx, e.track_id, &e.before)?;
        if let Some((was, now)) = stamps {
            tracks::file_changed_here(&tx, e.track_id, was, now)?;
        }
        store::forget(&tx, e.id)?;
        if e.before != e.after || for_folder(&tags_before) != for_folder(&tags(&t)) {
            song_edits::undone(&tx, e.track_id)?;
        }
        tx.commit()
    })()
    .map_err(|e| e.to_string())
}
