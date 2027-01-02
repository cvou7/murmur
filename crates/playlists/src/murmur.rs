//! The Murmur playlist format: a playlist, or a folder with
//! everything inside it, as a JSON file that keeps what M3U can't: each
//! song's links, its order, whether it was downloaded and when it was added.
//!
//! On import, each song comes back as the library song it is (by its link,
//! or for a local-only song by the exact rule), else as a streaming song from
//! its link. A local-only song with no match can't come back: it is kept in
//! the playlist by name as an *unavailable* entry (a hidden library row with
//! no file and no link, listed in `playlist_unavailable`), which never plays
//! and never matches anything.
//!
//! Nothing in the file can name a file to play: full paths are never written
//! or read, and links go through the same rules as every other link.

use std::collections::HashMap;
use std::path::Path;

use murmur_core::names::MatchKey;
use murmur_core::{source_url, tracks};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::folders;
use crate::store::{self, Error, Result};

pub const FORMAT: &str = "yayue-playlist";
pub const VERSION: u32 = 1;
pub const EXTENSION: &str = "murmur-playlist";
/// Biggest file read.
pub const MAX_FILE: u64 = 20 * 1024 * 1024;
/// Most songs one file may bring in.
const MAX_SONGS: usize = 50_000;
/// Deepest folder nesting read.
const MAX_DEPTH: usize = 32;
const MAX_TEXT: usize = 500;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct File {
    pub format: String,
    pub version: u32,
    pub exported_at: String,
    pub app_version: String,
    #[serde(flatten)]
    pub item: Item,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Item {
    Playlist { playlist: PlaylistOut },
    Folder { folder: FolderOut },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FolderOut {
    pub name: String,
    #[serde(default)]
    pub folders: Vec<FolderOut>,
    #[serde(default)]
    pub playlists: Vec<PlaylistOut>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaylistOut {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The playlist's own picture, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
    #[serde(default)]
    pub songs: Vec<Song>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    pub mime: String,
    /// Base64.
    pub data: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Song {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// Seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    /// When it came out, as precisely as known ("2024", "2024-05-16").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released: Option<String>,
    /// The song's own link (YouTube or SoundCloud).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Other links the user confirmed are the same song.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_links: Vec<String>,
    /// Whether it was kept on the PC it was exported from.
    #[serde(default)]
    pub downloaded: bool,
    /// The file's name there (never its folder).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_at: Option<String>,
}

// ----- Export ---------------------------------------------------------------

fn base_name(p: &str) -> Option<String> {
    p.rsplit(['/', '\\'])
        .next()
        .filter(|n| !n.is_empty())
        .map(str::to_string)
}

fn other_links(conn: &Connection, track_id: i64) -> rusqlite::Result<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT source_url FROM track_links WHERE track_id = ?1 AND source_url IS NOT NULL ORDER BY id",
    )?;
    let rows = st.query_map([track_id], |r| r.get(0))?;
    rows.collect()
}

fn unavailable_names(conn: &Connection) -> rusqlite::Result<HashMap<i64, Option<String>>> {
    let mut st = conn.prepare("SELECT track_id, file_name FROM playlist_unavailable")?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

fn playlist_out(
    conn: &Connection,
    id: i64,
    released: &HashMap<i64, String>,
    gone: &HashMap<i64, Option<String>>,
) -> Result<PlaylistOut> {
    let p = store::get(conn, id)?;
    let picture = store::picture(conn, id)?.map(|(mime, data)| Picture {
        mime,
        data: base64::encode(&data),
    });
    let mut songs = Vec::with_capacity(p.entries.len());
    for e in p.entries {
        let t = e.track;
        let file_name = match gone.get(&t.id) {
            Some(n) => n.clone(),
            None => t.file_path.as_deref().and_then(base_name),
        };
        songs.push(Song {
            downloaded: t.file_path.is_some() && !t.file_missing,
            other_links: other_links(conn, t.id)?,
            released: released.get(&t.id).cloned(),
            title: t.title,
            artist: t.artist,
            album: t.album,
            duration: t.duration,
            link: t.source_url,
            file_name,
            added_at: Some(e.added_at),
        });
    }
    Ok(PlaylistOut {
        name: p.summary.name,
        description: p.summary.description,
        picture,
        songs,
    })
}

fn folder_out(
    conn: &Connection,
    id: i64,
    released: &HashMap<i64, String>,
    gone: &HashMap<i64, Option<String>>,
    depth: usize,
) -> Result<FolderOut> {
    if depth > MAX_DEPTH {
        return Err(Error::Invalid("folders are nested too deep".into()));
    }
    let view = folders::view(conn, id)?;
    let mut out = FolderOut {
        name: view.folder.name,
        folders: Vec::new(),
        playlists: Vec::new(),
    };
    for f in view.folders {
        out.folders
            .push(folder_out(conn, f.id, released, gone, depth + 1)?);
    }
    for p in view.playlists {
        out.playlists
            .push(playlist_out(conn, p.id, released, gone)?);
    }
    Ok(out)
}

fn wrap(item: Item) -> File {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    File {
        format: FORMAT.into(),
        version: VERSION,
        exported_at: murmur_core::matching::iso(secs),
        app_version: env!("CARGO_PKG_VERSION").into(),
        item,
    }
}

pub fn export_playlist(conn: &Connection, id: i64) -> Result<File> {
    let released = tracks::release_dates(conn)?;
    let gone = unavailable_names(conn)?;
    Ok(wrap(Item::Playlist {
        playlist: playlist_out(conn, id, &released, &gone)?,
    }))
}

pub fn export_folder(conn: &Connection, id: i64) -> Result<File> {
    let released = tracks::release_dates(conn)?;
    let gone = unavailable_names(conn)?;
    Ok(wrap(Item::Folder {
        folder: folder_out(conn, id, &released, &gone, 0)?,
    }))
}

pub fn to_text(f: &File) -> String {
    serde_json::to_string_pretty(f).expect("the format serializes")
}

/// Checks where an export may go: a full path to a `.murmur-playlist` file in
/// a folder that exists.
pub fn check_target(path: &str) -> std::result::Result<std::path::PathBuf, String> {
    if path.len() > 1024 {
        return Err("that path is too long".into());
    }
    let p = std::path::PathBuf::from(path);
    if !p.is_absolute() {
        return Err("the export needs a full path".into());
    }
    let ok = p
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION));
    if !ok {
        return Err("Murmur playlists are saved as .murmur-playlist files".into());
    }
    if p.is_dir() {
        return Err("that path is a folder".into());
    }
    match p.parent() {
        Some(d) if d.is_dir() => Ok(p),
        _ => Err("the folder to save in doesn't exist".into()),
    }
}

// ----- Import ---------------------------------------------------------------

/// Reads and checks a file the user picked. Only reads it.
pub fn read(path: &Path) -> Result<File> {
    let meta = std::fs::metadata(path)
        .map_err(|e| Error::Invalid(format!("couldn't open {}: {e}", path.display())))?;
    if !meta.is_file() {
        return Err(Error::Invalid("pick a .murmur-playlist file".into()));
    }
    if meta.len() > MAX_FILE {
        return Err(Error::Invalid(
            "that file is too big to be a Murmur playlist".into(),
        ));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|e| Error::Invalid(format!("couldn't read {}: {e}", path.display())))?;
    parse(&text)
}

pub fn parse(text: &str) -> Result<File> {
    let not_ours = || Error::Invalid("that file isn't a Murmur playlist".into());
    let v: serde_json::Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| not_ours())?;
    if v.get("format").and_then(|f| f.as_str()) != Some(FORMAT) {
        return Err(not_ours());
    }
    let version = v.get("version").and_then(|n| n.as_u64()).unwrap_or(0);
    if version == 0 || version > VERSION as u64 {
        return Err(Error::Invalid(
            "that playlist was saved by a newer Murmur; update Murmur to open it".into(),
        ));
    }
    let f: File = serde_json::from_value(v)
        .map_err(|e| Error::Invalid(format!("that Murmur playlist is damaged: {e}")))?;
    let mut n = 0;
    count_songs(&f.item, &mut n, 0)?;
    if n > MAX_SONGS {
        return Err(Error::Invalid("that file holds too many songs".into()));
    }
    Ok(f)
}

fn count_songs(item: &Item, n: &mut usize, _d: usize) -> Result<()> {
    fn folder(f: &FolderOut, n: &mut usize, d: usize) -> Result<()> {
        if d > MAX_DEPTH {
            return Err(Error::Invalid("folders are nested too deep".into()));
        }
        for p in &f.playlists {
            *n += p.songs.len();
        }
        for c in &f.folders {
            folder(c, n, d + 1)?;
        }
        Ok(())
    }
    match item {
        Item::Playlist { playlist } => {
            *n += playlist.songs.len();
            Ok(())
        }
        Item::Folder { folder: f } => folder(f, n, 0),
    }
}

/// What happens to one song on import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Already in the library: that song.
    Library,
    /// Comes in as a streaming song from its link.
    Stream,
    /// Local-only with no match here: kept by name, can't play.
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SongPlan {
    pub title: String,
    pub artist: Option<String>,
    pub outcome: Outcome,
    pub downloaded: bool,
    pub file_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaylistPlan {
    pub name: String,
    /// Folder names from the top, for playlists inside a folder.
    pub path: Vec<String>,
    pub songs: Vec<SongPlan>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Totals {
    pub playlists: usize,
    pub folders: usize,
    pub songs: usize,
    pub library: usize,
    pub stream: usize,
    pub unavailable: usize,
    /// Songs that were downloaded where they came from and now stream here.
    pub were_downloaded: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Preview {
    pub kind: &'static str,
    pub name: String,
    pub exported_at: String,
    pub playlists: Vec<PlaylistPlan>,
    pub totals: Totals,
}

fn text(s: Option<&str>) -> Option<String> {
    s.map(|s| {
        s.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(MAX_TEXT)
            .collect::<String>()
            .trim()
            .to_string()
    })
    .filter(|s| !s.is_empty())
}

/// The library as it matters for matching, loaded once per import.
struct Library {
    by_title: HashMap<String, Vec<(MatchKey, i64, bool)>>,
}

impl Library {
    fn load(conn: &Connection) -> rusqlite::Result<Library> {
        let mut by_title: HashMap<String, Vec<(MatchKey, i64, bool)>> = HashMap::new();
        for c in tracks::candidates(conn)? {
            let k = MatchKey::new(&c.title, c.artist.as_deref(), c.duration);
            if k.title.is_empty() {
                continue;
            }
            by_title
                .entry(k.title.clone())
                .or_default()
                .push((k, c.id, c.downloaded));
        }
        Ok(Library { by_title })
    }

    /// The one library song that is surely this one: same title, a shared
    /// artist, lengths within 3 seconds. With several, the one with a file
    /// if only one has a file; otherwise none.
    fn exact(&self, s: &Song) -> Option<i64> {
        let k = MatchKey::new(&s.title, s.artist.as_deref(), s.duration);
        let hits: Vec<&(MatchKey, i64, bool)> = self
            .by_title
            .get(&k.title)?
            .iter()
            .filter(|(o, _, _)| k.same_song(o))
            .collect();
        match hits.as_slice() {
            [one] => Some(one.1),
            [] => None,
            many => {
                let files: Vec<_> = many.iter().filter(|h| h.2).collect();
                (files.len() == 1).then(|| files[0].1)
            }
        }
    }
}

/// What a song becomes: an existing library song, a new streaming song
/// (`NewTrack`), or unavailable.
enum Resolved {
    Existing(i64),
    New(Box<tracks::NewTrack>, Option<String>),
    Unavailable,
}

fn resolve(conn: &Connection, lib: &Library, s: &Song) -> rusqlite::Result<Resolved> {
    let links: Vec<source_url::CleanUrl> = s
        .link
        .iter()
        .chain(s.other_links.iter())
        .take(20)
        .filter_map(|l| source_url::clean(l).ok())
        .collect();
    for c in &links {
        if let Some(t) =
            tracks::find_song(conn, c.site.source(), c.source_id.as_deref(), Some(&c.url))?
        {
            return Ok(Resolved::Existing(t.id));
        }
    }
    if let Some(id) = lib.exact(s) {
        return Ok(Resolved::Existing(id));
    }
    let Some(c) = links.into_iter().next() else {
        return Ok(Resolved::Unavailable);
    };
    let title = text(Some(&s.title)).unwrap_or_else(|| "Untitled".into());
    Ok(Resolved::New(
        Box::new(tracks::NewTrack {
            source: c.site.source().to_string(),
            source_id: c.source_id,
            source_url: Some(c.url),
            title,
            artist: text(s.artist.as_deref()),
            album: text(s.album.as_deref()),
            duration: s
                .duration
                .filter(|d| d.is_finite() && *d > 0.0 && *d < 86_400.0),
            ..Default::default()
        }),
        s.released.as_deref().and_then(tracks::tidy_date),
    ))
}

fn plan_songs(
    conn: &Connection,
    lib: &Library,
    songs: &[Song],
    t: &mut Totals,
) -> rusqlite::Result<Vec<SongPlan>> {
    let mut out = Vec::with_capacity(songs.len());
    for s in songs {
        let outcome = match resolve(conn, lib, s)? {
            Resolved::Existing(_) => Outcome::Library,
            Resolved::New(..) => Outcome::Stream,
            Resolved::Unavailable => Outcome::Unavailable,
        };
        t.songs += 1;
        match outcome {
            Outcome::Library => t.library += 1,
            Outcome::Stream => {
                t.stream += 1;
                if s.downloaded {
                    t.were_downloaded += 1;
                }
            }
            Outcome::Unavailable => t.unavailable += 1,
        }
        out.push(SongPlan {
            title: text(Some(&s.title)).unwrap_or_else(|| "Untitled".into()),
            artist: text(s.artist.as_deref()),
            outcome,
            downloaded: s.downloaded,
            file_name: s.file_name.as_deref().and_then(base_name),
        });
    }
    Ok(out)
}

/// What importing the file would do. Changes nothing.
pub fn preview(conn: &Connection, f: &File) -> Result<Preview> {
    let lib = Library::load(conn)?;
    let mut totals = Totals::default();
    let mut playlists = Vec::new();
    fn walk(
        conn: &Connection,
        lib: &Library,
        f: &FolderOut,
        path: &mut Vec<String>,
        out: &mut Vec<PlaylistPlan>,
        t: &mut Totals,
    ) -> rusqlite::Result<()> {
        t.folders += 1;
        path.push(f.name.clone());
        for c in &f.folders {
            walk(conn, lib, c, path, out, t)?;
        }
        for p in &f.playlists {
            t.playlists += 1;
            out.push(PlaylistPlan {
                name: p.name.clone(),
                path: path.clone(),
                songs: plan_songs(conn, lib, &p.songs, t)?,
            });
        }
        path.pop();
        Ok(())
    }
    let (kind, name) = match &f.item {
        Item::Playlist { playlist } => {
            totals.playlists = 1;
            playlists.push(PlaylistPlan {
                name: playlist.name.clone(),
                path: vec![],
                songs: plan_songs(conn, &lib, &playlist.songs, &mut totals)?,
            });
            ("playlist", playlist.name.clone())
        }
        Item::Folder { folder } => {
            walk(
                conn,
                &lib,
                folder,
                &mut Vec::new(),
                &mut playlists,
                &mut totals,
            )?;
            ("folder", folder.name.clone())
        }
    };
    Ok(Preview {
        kind,
        name,
        exported_at: f.exported_at.clone(),
        playlists,
        totals,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Imported {
    /// The new playlists' IDs, in the file's order.
    pub playlist_ids: Vec<i64>,
    /// The new folders' IDs, top first.
    pub folder_ids: Vec<i64>,
    /// Library songs added as streaming songs (the download question is
    /// asked for these, as for any new song).
    pub new_tracks: Vec<tracks::Track>,
    pub totals: Totals,
}

/// A hidden library row that only shows a song's name: no file, no link.
fn keep_by_name(tx: &Connection, song: &Song) -> Result<i64> {
    let (t, _) = tracks::insert_or_get(
        tx,
        &tracks::NewTrack {
            source: tracks::UNAVAILABLE.into(),
            title: text(Some(&song.title)).unwrap_or_else(|| "Untitled".into()),
            artist: text(song.artist.as_deref()),
            album: text(song.album.as_deref()),
            duration: song.duration.filter(|d| d.is_finite() && *d > 0.0),
            ..Default::default()
        },
    )?;
    tracks::set_hidden(tx, &[t.id], true)?;
    tx.execute(
        "INSERT INTO playlist_unavailable (track_id, file_name) VALUES (?1, ?2)",
        params![t.id, song.file_name.as_deref().and_then(base_name)],
    )?;
    Ok(t.id)
}

/// Songs a friend put in a shared playlist, found or added by the same rules
/// as an import. Their library IDs, in the same order.
pub(crate) fn bring_in(
    conn: &Connection,
    songs: &[murmur_core::shared_lists::SongRef],
) -> Result<Vec<i64>> {
    let lib = Library::load(conn)?;
    songs
        .iter()
        .map(|s| {
            let song = Song {
                title: s.title.clone(),
                artist: s.artist.clone(),
                album: s.album.clone(),
                duration: s.duration,
                link: s.link.clone(),
                ..Default::default()
            };
            Ok(match resolve(conn, &lib, &song)? {
                Resolved::Existing(id) => id,
                Resolved::New(new, _) => tracks::insert_or_get(conn, &new)?.0.id,
                Resolved::Unavailable => keep_by_name(conn, &song)?,
            })
        })
        .collect()
}

fn import_playlist(
    tx: &Connection,
    lib: &Library,
    p: &PlaylistOut,
    folder: Option<i64>,
    out: &mut Imported,
) -> Result<()> {
    let s = store::create(tx, &p.name)?;
    if let Some(d) = p.description.as_deref() {
        store::describe(tx, s.id, d)?;
    }
    if folder.is_some() {
        store::set_folder(tx, s.id, folder)?;
    }
    if let Some(pic) = &p.picture {
        // A bad picture is left out rather than failing the import.
        if let Some(bytes) = base64::decode(&pic.data) {
            if let Err(e) = store::set_picture(tx, s.id, &bytes) {
                tracing::warn!("left out an imported playlist picture: {e:?}");
            }
        }
    }
    let mut position = 0i64;
    for song in &p.songs {
        out.totals.songs += 1;
        let track_id = match resolve(tx, lib, song)? {
            Resolved::Existing(id) => {
                out.totals.library += 1;
                id
            }
            Resolved::New(new, released) => {
                let (t, added) = tracks::insert_or_get(tx, &new)?;
                if added {
                    out.new_tracks.push(t.clone());
                    if let Some(d) = released.as_deref() {
                        tracks::set_released(tx, t.id, Some(d))?;
                    }
                }
                out.totals.stream += 1;
                if song.downloaded {
                    out.totals.were_downloaded += 1;
                }
                t.id
            }
            Resolved::Unavailable => {
                out.totals.unavailable += 1;
                keep_by_name(tx, song)?
            }
        };
        let added_at = song
            .added_at
            .as_deref()
            .filter(|a| a.len() == 20 && a.ends_with('Z') && a.as_bytes()[10] == b'T');
        let n = tx.execute(
            "INSERT OR IGNORE INTO playlist_entries (playlist_id, track_id, position, added_at)
             VALUES (?1, ?2, ?3, COALESCE(?4, strftime('%Y-%m-%dT%H:%M:%SZ', 'now')))",
            params![s.id, track_id, position, added_at],
        )?;
        position += n as i64;
    }
    out.totals.playlists += 1;
    out.playlist_ids.push(s.id);
    Ok(())
}

fn import_folder(
    tx: &Connection,
    lib: &Library,
    f: &FolderOut,
    parent: Option<i64>,
    out: &mut Imported,
    depth: usize,
) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(Error::Invalid("folders are nested too deep".into()));
    }
    let made = folders::create(tx, &f.name, parent)?;
    out.totals.folders += 1;
    out.folder_ids.push(made.id);
    for c in &f.folders {
        import_folder(tx, lib, c, Some(made.id), out, depth + 1)?;
    }
    for p in &f.playlists {
        import_playlist(tx, lib, p, Some(made.id), out)?;
    }
    Ok(())
}

/// Brings the file in, all or nothing.
pub fn import(conn: &mut Connection, f: &File) -> Result<Imported> {
    let tx = conn.transaction()?;
    let lib = Library::load(&tx)?;
    let mut out = Imported {
        playlist_ids: vec![],
        folder_ids: vec![],
        new_tracks: vec![],
        totals: Totals::default(),
    };
    match &f.item {
        Item::Playlist { playlist } => import_playlist(&tx, &lib, playlist, None, &mut out)?,
        Item::Folder { folder } => import_folder(&tx, &lib, folder, None, &mut out, 0)?,
    }
    tx.commit()?;
    Ok(out)
}

/// Unavailable songs no playlist holds anymore are removed for good. Run at
/// start, so Undo after removing one from a playlist still works meanwhile.
pub fn forget_unused(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM tracks WHERE id IN (
             SELECT u.track_id FROM playlist_unavailable u
             WHERE NOT EXISTS (SELECT 1 FROM playlist_entries e WHERE e.track_id = u.track_id))",
        [],
    )
}

/// Every unavailable song: its library row's ID and the file name it had.
pub fn unavailable(conn: &Connection) -> rusqlite::Result<Vec<(i64, Option<String>)>> {
    let mut st = conn.prepare("SELECT track_id, file_name FROM playlist_unavailable")?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

mod base64 {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b = [
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ];
            let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    pub fn decode(text: &str) -> Option<Vec<u8>> {
        let clean: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
        if !clean.len().is_multiple_of(4) {
            return None;
        }
        let val = |c: u8| ABC.iter().position(|&a| a == c).map(|p| p as u32);
        let mut out = Vec::with_capacity(clean.len() / 4 * 3);
        for chunk in clean.chunks(4) {
            let pad = chunk.iter().rev().take_while(|&&c| c == b'=').count();
            if pad > 2 {
                return None;
            }
            let mut n = 0u32;
            for (i, &c) in chunk.iter().enumerate() {
                let v = if i >= 4 - pad { 0 } else { val(c)? };
                n = n << 6 | v;
            }
            let b = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
            out.extend_from_slice(&b[..3 - pad]);
        }
        Some(out)
    }

    #[test]
    fn round_trips() {
        for s in [
            &b""[..],
            b"f",
            b"fo",
            b"foo",
            b"foob",
            b"fooba",
            b"foobar",
            &[0, 255, 128, 7],
        ] {
            assert_eq!(decode(&encode(s)).unwrap(), s);
        }
        assert_eq!(encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode(b"fo"), "Zm8=");
        assert!(decode("abc").is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use murmur_core::Database;

    fn setup() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.migrate("playlists", store::MIGRATIONS).unwrap();
        db
    }

    fn add(conn: &Connection, t: tracks::NewTrack) -> i64 {
        tracks::insert_or_get(conn, &t).unwrap().0.id
    }

    fn stream(url: &str, id: &str, title: &str, artist: &str) -> tracks::NewTrack {
        tracks::NewTrack {
            source: "youtube".into(),
            source_id: Some(id.into()),
            source_url: Some(url.into()),
            title: title.into(),
            artist: Some(artist.into()),
            duration: Some(200.0),
            ..Default::default()
        }
    }

    /// A playlist with a streaming song, a downloaded song with a link and a
    /// local-only file, in that order.
    fn source_playlist(conn: &mut Connection) -> i64 {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("demo.mp3");
        std::fs::write(&file, b"x").unwrap();
        let a = add(
            conn,
            stream(
                "https://www.youtube.com/watch?v=aaaaaaaaaaa",
                "aaaaaaaaaaa",
                "Alpha",
                "A",
            ),
        );
        let mut b = stream(
            "https://www.youtube.com/watch?v=bbbbbbbbbbb",
            "bbbbbbbbbbb",
            "Beta",
            "B",
        );
        b.file_path = Some(file.display().to_string());
        let b = add(conn, b);
        let c = add(
            conn,
            tracks::NewTrack {
                source: "local".into(),
                title: "Demo".into(),
                artist: Some("Me".into()),
                file_path: Some("D:/Music/Me/demo take 3.flac".into()),
                duration: Some(95.0),
                ..Default::default()
            },
        );
        let p = store::create(conn, "Night").unwrap();
        store::describe(conn, p.id, "late").unwrap();
        store::add(conn, p.id, &[a, b, c]).unwrap();
        std::mem::forget(dir);
        p.id
    }

    #[test]
    fn a_playlist_comes_back_on_an_empty_library_in_order() {
        let src = setup();
        let id = source_playlist(&mut src.conn());
        let file = export_playlist(&src.conn(), id).unwrap();
        let text = to_text(&file);
        assert!(!text.contains("D:/Music"), "full paths stay out: {text}");
        let file = parse(&text).unwrap();

        let dst = setup();
        let pv = preview(&dst.conn(), &file).unwrap();
        assert_eq!(
            (pv.totals.stream, pv.totals.unavailable, pv.totals.library),
            (2, 1, 0)
        );
        assert_eq!(pv.totals.were_downloaded, 1);
        let done = import(&mut dst.conn(), &file).unwrap();
        assert_eq!(done.new_tracks.len(), 2);
        let conn = dst.conn();
        let p = store::get(&conn, done.playlist_ids[0]).unwrap();
        assert_eq!(p.summary.name, "Night");
        assert_eq!(p.summary.description.as_deref(), Some("late"));
        let titles: Vec<&str> = p.entries.iter().map(|e| e.track.title.as_str()).collect();
        assert_eq!(titles, ["Alpha", "Beta", "Demo"]);
        // Streaming songs come back streaming, from their links.
        assert!(p.entries[1].track.file_path.is_none());
        assert_eq!(
            p.entries[1].track.source_url.as_deref(),
            Some("https://www.youtube.com/watch?v=bbbbbbbbbbb")
        );
        // The local-only one is kept by name, unavailable, hidden, unmatched.
        let gone = unavailable(&conn).unwrap();
        assert_eq!(
            gone,
            vec![(p.entries[2].track.id, Some("demo take 3.flac".into()))]
        );
        assert!(p.entries[2].track.source_url.is_none() && p.entries[2].track.file_path.is_none());
        assert_eq!(tracks::count(&conn).unwrap(), 2);
        assert!(tracks::candidates(&conn)
            .unwrap()
            .iter()
            .all(|c| c.title != "Demo"));
    }

    #[test]
    fn importing_onto_the_same_library_reuses_its_songs() {
        let db = setup();
        let id = source_playlist(&mut db.conn());
        let file = export_playlist(&db.conn(), id).unwrap();
        let before = tracks::count(&db.conn()).unwrap();
        let done = import(&mut db.conn(), &file).unwrap();
        assert_eq!(done.totals.library, 3);
        assert!(done.new_tracks.is_empty());
        assert_eq!(tracks::count(&db.conn()).unwrap(), before);
        assert!(unavailable(&db.conn()).unwrap().is_empty());
    }

    #[test]
    fn a_folder_comes_back_with_everything_inside() {
        let src = setup();
        let id = source_playlist(&mut src.conn());
        {
            let conn = src.conn();
            let top = folders::create(&conn, "Rap", None).unwrap();
            let inner = folders::create(&conn, "internet", Some(top.id)).unwrap();
            store::set_folder(&conn, id, Some(inner.id)).unwrap();
            store::create(&conn, "Empty")
                .and_then(|p| store::set_folder(&conn, p.id, Some(top.id)))
                .unwrap();
        }
        let top_id = folders::list(&src.conn())
            .unwrap()
            .iter()
            .find(|f| f.name == "Rap")
            .unwrap()
            .id;
        let file = parse(&to_text(&export_folder(&src.conn(), top_id).unwrap())).unwrap();
        let dst = setup();
        let pv = preview(&dst.conn(), &file).unwrap();
        assert_eq!(
            (pv.kind, pv.totals.folders, pv.totals.playlists),
            ("folder", 2, 2)
        );
        assert_eq!(pv.playlists[0].path, ["Rap", "internet"]);
        let done = import(&mut dst.conn(), &file).unwrap();
        let conn = dst.conn();
        let fs = folders::list(&conn).unwrap();
        let inner = fs.iter().find(|f| f.name == "internet").unwrap();
        assert_eq!(inner.parent_id, Some(done.folder_ids[0]));
        let night = store::list(&conn)
            .unwrap()
            .into_iter()
            .find(|p| p.name == "Night")
            .unwrap();
        assert_eq!(night.folder_id, Some(inner.id));
        assert_eq!(night.track_count, 3);
    }

    #[test]
    fn bad_files_and_links_are_refused() {
        assert!(parse("{}").is_err());
        assert!(parse("not json").is_err());
        assert!(parse(r#"{"format":"yayue-playlist","version":99,"kind":"playlist"}"#).is_err());
        let f = parse(
            r#"{"format":"yayue-playlist","version":1,"exported_at":"","app_version":"",
                "kind":"playlist","playlist":{"name":"X","songs":[
                  {"title":"Evil","link":"https://evil.example/x.mp3","file_name":"C:\\Windows\\x.exe"}]}}"#,
        )
        .unwrap();
        let db = setup();
        let done = import(&mut db.conn(), &f).unwrap();
        // A link from another site isn't followed: the song is unavailable.
        assert_eq!(done.totals.unavailable, 1);
        assert_eq!(
            unavailable(&db.conn()).unwrap()[0].1.as_deref(),
            Some("x.exe")
        );
        // A huge file isn't read.
        let dir = tempfile::tempdir().unwrap();
        let big = dir.path().join("big.murmur-playlist");
        std::fs::File::create(&big)
            .unwrap()
            .set_len(MAX_FILE + 1)
            .unwrap();
        assert!(read(&big).is_err());
    }

    #[test]
    fn unused_unavailable_songs_are_forgotten() {
        let src = setup();
        let id = source_playlist(&mut src.conn());
        let file = export_playlist(&src.conn(), id).unwrap();
        let dst = setup();
        let done = import(&mut dst.conn(), &file).unwrap();
        let conn = dst.conn();
        assert_eq!(forget_unused(&conn).unwrap(), 0);
        store::delete(&conn, done.playlist_ids[0]).unwrap();
        assert_eq!(forget_unused(&conn).unwrap(), 1);
        assert!(unavailable(&conn).unwrap().is_empty());
    }
}
