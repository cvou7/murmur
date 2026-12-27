//! Folders of playlists: each playlist is in at most one folder, and a folder
//! can sit inside another, to any depth (a folder has at most one parent).
//! A folder plays as one big playlist of everything inside it.

use murmur_core::tracks::{self, Track};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::store::{self, clean_name, Error, Result, Summary};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Folder {
    pub id: i64,
    pub name: String,
    /// The folder it's in, or none for the top level.
    pub parent_id: Option<i64>,
    pub created_at: String,
}

/// A folder with its playlists, for the folder screen.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FolderView {
    #[serde(flatten)]
    pub folder: Folder,
    /// The folders directly inside it, by name.
    pub folders: Vec<Folder>,
    /// The playlists directly inside it, in the library panel's order (by name).
    pub playlists: Vec<Summary>,
    /// Songs the folder plays (everything inside it, at any depth), counting
    /// a song in two playlists once.
    pub track_count: u32,
    /// Their total length in seconds, as far as it's known.
    pub duration: f64,
}

pub(crate) fn exists(conn: &Connection, id: i64) -> Result<()> {
    let found: Option<i64> = conn
        .query_row("SELECT id FROM playlist_folders WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?;
    found
        .map(|_| ())
        .ok_or_else(|| Error::NotFound(format!("no folder {id}")))
}

fn folder(conn: &Connection, id: i64) -> Result<Folder> {
    conn.query_row(
        "SELECT id, name, parent_id, created_at FROM playlist_folders WHERE id = ?1",
        [id],
        |r| {
            Ok(Folder {
                id: r.get(0)?,
                name: r.get(1)?,
                parent_id: r.get(2)?,
                created_at: r.get(3)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(format!("no folder {id}")))
}

/// Makes a folder, at the top level or inside `parent`.
pub fn create(conn: &Connection, name: &str, parent: Option<i64>) -> Result<Folder> {
    let name = clean_name(name)?;
    if let Some(p) = parent {
        exists(conn, p)?;
    }
    conn.execute(
        "INSERT INTO playlist_folders (name, parent_id) VALUES (?1, ?2)",
        params![name, parent],
    )?;
    folder(conn, conn.last_insert_rowid())
}

/// Whether `id` is `of` or somewhere inside it.
fn is_within(conn: &Connection, id: i64, of: i64) -> Result<bool> {
    let mut at = Some(id);
    // A chain can't be longer than the folders there are; the bound also
    // keeps bad data (a loop) from hanging.
    for _ in 0..100_000 {
        match at {
            None => return Ok(false),
            Some(x) if x == of => return Ok(true),
            Some(x) => at = folder(conn, x)?.parent_id,
        }
    }
    Err(Error::Invalid("the folders form a loop".into()))
}

/// Puts a folder inside another (or at the top level with `None`). A folder
/// can't go inside itself or inside one of its own folders.
pub fn set_parent(conn: &Connection, id: i64, parent: Option<i64>) -> Result<Folder> {
    exists(conn, id)?;
    if let Some(p) = parent {
        exists(conn, p)?;
        if is_within(conn, p, id)? {
            return Err(Error::Invalid(
                "a folder can't go inside itself or one of its own folders".into(),
            ));
        }
    }
    conn.execute(
        "UPDATE playlist_folders SET parent_id = ?2 WHERE id = ?1",
        params![id, parent],
    )?;
    folder(conn, id)
}

pub fn rename(conn: &Connection, id: i64, name: &str) -> Result<Folder> {
    let name = clean_name(name)?;
    exists(conn, id)?;
    conn.execute(
        "UPDATE playlist_folders SET name = ?2 WHERE id = ?1",
        params![id, name],
    )?;
    folder(conn, id)
}

/// Deletes only the folder: the playlists (saved site ones too) and folders inside it move up to
/// the folder it was in (the top level, for a top-level folder), and no
/// playlist, song or file is touched.
pub fn delete(conn: &mut Connection, id: i64) -> Result<()> {
    let parent = folder(conn, id)?.parent_id;
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE playlists SET folder_id = ?2 WHERE folder_id = ?1",
        params![id, parent],
    )?;
    tx.execute(
        "UPDATE site_playlists SET folder_id = ?2 WHERE folder_id = ?1",
        params![id, parent],
    )?;
    tx.execute(
        "UPDATE playlist_folders SET parent_id = ?2 WHERE parent_id = ?1",
        params![id, parent],
    )?;
    tx.execute("DELETE FROM playlist_folders WHERE id = ?1", [id])?;
    tx.commit()?;
    Ok(())
}

/// Every folder, by name.
pub fn list(conn: &Connection) -> Result<Vec<Folder>> {
    let mut stmt =
        conn.prepare("SELECT id FROM playlist_folders ORDER BY name COLLATE NOCASE, id")?;
    let ids = stmt
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ids.into_iter().map(|id| folder(conn, id)).collect()
}

fn child_ids(conn: &Connection, id: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM playlist_folders WHERE parent_id = ?1 ORDER BY name COLLATE NOCASE, id",
    )?;
    let ids = stmt
        .query_map([id], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(ids)
}

fn playlist_ids(conn: &Connection, id: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM playlists WHERE folder_id = ?1 ORDER BY name COLLATE NOCASE, id",
    )?;
    let ids = stmt
        .query_map([id], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(ids)
}

/// What the folder plays: the folders inside it first (by name, each the
/// same way), then its own playlists in name order, each in its own order.
/// A song in two of them only plays the first time.
pub fn tracks(conn: &Connection, id: i64) -> Result<Vec<Track>> {
    exists(conn, id)?;
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    collect(conn, id, &mut seen, &mut out, 0)?;
    Ok(out)
}

/// Deeper than any real nesting; stops a loop in bad data.
const MAX_DEPTH: usize = 1000;

fn collect(
    conn: &Connection,
    id: i64,
    seen: &mut std::collections::HashSet<i64>,
    out: &mut Vec<Track>,
    depth: usize,
) -> Result<()> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    for child in child_ids(conn, id)? {
        collect(conn, child, seen, out, depth + 1)?;
    }
    let mut stmt = conn.prepare(
        "SELECT track_id FROM playlist_entries WHERE playlist_id = ?1 ORDER BY position",
    )?;
    for p in playlist_ids(conn, id)? {
        let ids = stmt
            .query_map([p], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for t in ids {
            if seen.insert(t) {
                if let Some(track) = tracks::get(conn, t)? {
                    out.push(track);
                }
            }
        }
    }
    Ok(())
}

pub fn view(conn: &Connection, id: i64) -> Result<FolderView> {
    let folder = self::folder(conn, id)?;
    let playlists = playlist_ids(conn, id)?
        .into_iter()
        .map(|p| store::summary(conn, p))
        .collect::<Result<Vec<_>>>()?;
    let songs = tracks(conn, id)?;
    let folders = child_ids(conn, id)?
        .into_iter()
        .map(|c| self::folder(conn, c))
        .collect::<Result<Vec<_>>>()?;
    Ok(FolderView {
        folder,
        folders,
        playlists,
        track_count: songs.len() as u32,
        duration: songs.iter().filter_map(|t| t.duration).sum(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use murmur_core::tracks::NewTrack;
    use murmur_core::Database;

    fn setup() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.migrate("playlists", store::MIGRATIONS).unwrap();
        db
    }

    fn song(conn: &Connection, id: &str) -> i64 {
        tracks::insert_or_get(
            conn,
            &NewTrack {
                source: "youtube".into(),
                source_id: Some(id.into()),
                source_url: Some(format!("https://www.youtube.com/watch?v={id}")),
                title: format!("Song {id}"),
                duration: Some(100.0),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id
    }

    #[test]
    fn a_folder_plays_its_playlists_in_order_with_repeats_once() {
        let db = setup();
        let mut conn = db.conn();
        let (a, b, c) = (song(&conn, "a"), song(&conn, "b"), song(&conn, "c"));
        let f = create(&conn, " Workout ", None).unwrap();
        assert_eq!(f.name, "Workout");
        let gym = store::create(&conn, "Gym").unwrap().id;
        let run = store::create(&conn, "Run").unwrap().id;
        let loose = store::create(&conn, "Loose").unwrap().id;
        store::add(&mut conn, run, &[c, a]).unwrap();
        store::add(&mut conn, gym, &[b, a]).unwrap();
        store::add(&mut conn, loose, &[c]).unwrap();
        store::set_folder(&conn, run, Some(f.id)).unwrap();
        store::set_folder(&conn, gym, Some(f.id)).unwrap();

        let order: Vec<i64> = tracks(&conn, f.id).unwrap().iter().map(|t| t.id).collect();
        assert_eq!(order, vec![b, a, c], "Gym then Run, a only once");
        let v = view(&conn, f.id).unwrap();
        let names: Vec<_> = v.playlists.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Gym", "Run"]);
        assert_eq!((v.track_count, v.duration), (3, 300.0));

        store::set_folder(&conn, gym, None).unwrap();
        assert_eq!(view(&conn, f.id).unwrap().playlists.len(), 1);
        assert!(matches!(
            store::set_folder(&conn, gym, Some(999)),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn deleting_a_folder_keeps_its_playlists_and_songs() {
        let db = setup();
        let mut conn = db.conn();
        let a = song(&conn, "a");
        let f = create(&conn, "Old", None).unwrap();
        let p = store::create(&conn, "Keep me").unwrap().id;
        store::add(&mut conn, p, &[a]).unwrap();
        store::set_folder(&conn, p, Some(f.id)).unwrap();
        assert_eq!(rename(&conn, f.id, "Older").unwrap().name, "Older");
        assert!(rename(&conn, f.id, "  ").is_err());

        delete(&mut conn, f.id).unwrap();
        assert!(list(&conn).unwrap().is_empty());
        let kept = store::get(&conn, p).unwrap();
        assert_eq!(kept.summary.folder_id, None);
        assert_eq!(kept.entries.len(), 1);
        assert!(tracks::get(&conn, a).unwrap().is_some());
        assert!(matches!(delete(&mut conn, f.id), Err(Error::NotFound(_))));
    }

    #[test]
    fn folders_nest_and_play_everything_inside() {
        let db = setup();
        let mut conn = db.conn();
        let (a, b, c, d) = (
            song(&conn, "a"),
            song(&conn, "b"),
            song(&conn, "c"),
            song(&conn, "d"),
        );
        let rap = create(&conn, "Rap", None).unwrap();
        let net = create(&conn, "Internet", Some(rap.id)).unwrap();
        let deep = create(&conn, "Deep", Some(net.id)).unwrap();
        assert_eq!(
            (net.parent_id, deep.parent_id),
            (Some(rap.id), Some(net.id))
        );
        assert!(matches!(
            create(&conn, "Nope", Some(999)),
            Err(Error::NotFound(_))
        ));

        let top = store::create(&conn, "Top").unwrap().id;
        let mid = store::create(&conn, "Mid").unwrap().id;
        let low = store::create(&conn, "Low").unwrap().id;
        store::add(&mut conn, top, &[a, b]).unwrap();
        store::add(&mut conn, mid, &[b, c]).unwrap();
        store::add(&mut conn, low, &[d, a]).unwrap();
        store::set_folder(&conn, top, Some(rap.id)).unwrap();
        store::set_folder(&conn, mid, Some(net.id)).unwrap();
        store::set_folder(&conn, low, Some(deep.id)).unwrap();

        // Inner folders first, then the folder's own playlists; repeats once.
        let order: Vec<i64> = tracks(&conn, rap.id)
            .unwrap()
            .iter()
            .map(|t| t.id)
            .collect();
        assert_eq!(order, vec![d, a, b, c]);
        let v = view(&conn, rap.id).unwrap();
        assert_eq!(v.folders.len(), 1);
        assert_eq!(v.folders[0].id, net.id);
        assert_eq!(v.playlists.len(), 1, "only its own playlists");
        assert_eq!(v.track_count, 4);
        assert_eq!(tracks(&conn, net.id).unwrap().len(), 4);

        // A folder can't go into itself or its own descendants.
        for bad in [rap.id, net.id, deep.id] {
            assert!(matches!(
                set_parent(&conn, rap.id, Some(bad)),
                Err(Error::Invalid(_))
            ));
        }
        assert!(matches!(
            set_parent(&conn, rap.id, Some(999)),
            Err(Error::NotFound(_))
        ));
        // Moving one up and out works, and its contents come along.
        assert_eq!(
            set_parent(&conn, deep.id, Some(rap.id)).unwrap().parent_id,
            Some(rap.id)
        );
        assert_eq!(set_parent(&conn, deep.id, None).unwrap().parent_id, None);
        assert_eq!(tracks(&conn, deep.id).unwrap().len(), 2);
        set_parent(&conn, deep.id, Some(net.id)).unwrap();

        // Deleting a middle folder lifts what's in it to its parent.
        delete(&mut conn, net.id).unwrap();
        let v = view(&conn, rap.id).unwrap();
        assert_eq!(
            v.folders.iter().map(|f| f.id).collect::<Vec<_>>(),
            vec![deep.id]
        );
        let names: Vec<_> = v.playlists.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Mid", "Top"]);
        // Deleting a top-level folder lifts to the top level.
        delete(&mut conn, rap.id).unwrap();
        assert_eq!(folder(&conn, deep.id).unwrap().parent_id, None);
        assert_eq!(store::get(&conn, top).unwrap().summary.folder_id, None);
        assert_eq!(
            store::get(&conn, low).unwrap().summary.folder_id,
            Some(deep.id)
        );
    }
}
