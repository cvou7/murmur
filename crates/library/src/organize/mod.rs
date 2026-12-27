//! Auto-organize: moves and renames library files into one
//! layout, by default `Artist/Album/01 Title.ext`.
//!
//! It's the one deliberate exception to "the library folders are read-only"
//! , so: it runs only when the user presses it, after a preview
//! of every move; a file is never replaced (moves go through
//! [`murmur_core::files::move_file`], which refuses a taken name and never
//! copies); songs that need review or would clash stay where they are; and
//! every run is kept, with each move and folder, so it can be undone, even
//! after a restart.
//!
//! A song keeps its library entry when its file moves, so playlists,
//! ratings, plays, scrobbles, lyrics and waveforms stay with it. Library
//! scans and runs never overlap (they share the library's "busy" flag).
//!
//! Its own module, `organize`, built into the library crate since it moves
//! the library's files; it needs the library module on.

pub mod pattern;
mod routes;
pub mod store;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use murmur_core::files::{self, path_key};
use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::{names, privacy, settings, tags, tracks, Module};
use serde::{Deserialize, Serialize};

use crate::Library;
use pattern::{Fields, Pattern};

pub const NAME: &str = "organize";
const PATTERN_KEY: &str = "organize.pattern";
const REMOVE_EMPTY_KEY: &str = "organize.remove_empty";
/// Organize new downloads on their own (off until the user turns it on).
const AUTO_KEY: &str = "organize.auto_downloads";
/// How often new downloads are looked for.
const AUTO_EVERY: std::time::Duration = std::time::Duration::from_secs(30);
/// A download is left alone this long after its file last changed, so its
/// name cleanup and artist check have finished with it.
const AUTO_SETTLE_SECS: u64 = 120;

/// What a run covers.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Scope {
    Library,
    /// A library folder, or a folder inside one.
    Folder {
        path: String,
    },
    /// Songs picked in a list.
    Songs {
        ids: Vec<i64>,
    },
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Move,
    InPlace,
    Left,
}

/// One song in a preview.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Item {
    pub track_id: i64,
    pub title: String,
    pub artist: Option<String>,
    /// The library folder it's in (paths are shown from there).
    pub root: Option<String>,
    pub from: String,
    pub to: Option<String>,
    pub status: Status,
    /// Why it stays where it is.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Plan {
    /// Songs to move, and songs left in place with the reason. Songs already
    /// in place are only counted.
    pub items: Vec<Item>,
    pub to_move: usize,
    pub in_place: usize,
    pub left: usize,
}

#[derive(Clone)]
pub struct Organizer {
    lib: Library,
}

impl Organizer {
    pub fn new(lib: Library) -> anyhow::Result<Organizer> {
        lib.db().migrate(NAME, store::MIGRATIONS)?;
        let o = Organizer { lib };
        if let Err(e) = o.finish_interrupted() {
            tracing::error!("could not check organize runs a crash interrupted: {e}");
        }
        Ok(o)
    }

    fn roots(&self) -> Vec<String> {
        self.lib
            .options()
            .folders
            .iter()
            .map(|f| f.shown())
            .collect()
    }

    pub fn saved_pattern(&self) -> String {
        settings::get(&self.lib.db().conn(), PATTERN_KEY)
            .ok()
            .flatten()
            .unwrap_or_else(|| pattern::DEFAULT.to_string())
    }

    pub fn saved_remove_empty(&self) -> bool {
        settings::get(&self.lib.db().conn(), REMOVE_EMPTY_KEY)
            .ok()
            .flatten()
            .unwrap_or(true)
    }

    /// A move a crash cut short: the file is either still in its old place
    /// (forgotten) or already in its new one (the song follows it).
    fn finish_interrupted(&self) -> rusqlite::Result<()> {
        let conn = self.lib.db().conn();
        for m in store::pending(&conn)? {
            let at_new = fsp(&m.to_path).is_file();
            let at_old = fsp(&m.from_path).is_file();
            if at_new && !at_old {
                tracks::move_file(&conn, m.track_id, &m.from_path, &m.to_path)?;
                store::set_state(&conn, m.id, "done")?;
            } else {
                store::forget_move(&conn, m.id)?;
            }
        }
        store::close_unfinished(&conn)?;
        Ok(())
    }

    /// Where every song in scope would go. Reads tags, writes nothing.
    pub fn preview(&self, scope: &Scope, pattern: &str) -> Result<Plan, String> {
        let pattern = Pattern::parse(pattern)?;
        let roots = self.roots();
        let songs = self.songs_in(scope, &roots)?;
        let review = needs_review(&self.lib.db().conn());
        let mut items: Vec<Item> = songs
            .into_iter()
            .map(|s| place(s, &roots, &pattern, &review))
            .collect();
        flag_clashes(&mut items);
        let to_move = items.iter().filter(|i| i.status == Status::Move).count();
        let in_place = items.iter().filter(|i| i.status == Status::InPlace).count();
        let left = items.len() - to_move - in_place;
        items.retain(|i| i.status != Status::InPlace);
        // Moves first, in path order, then what stays.
        items.sort_by(|a, b| {
            (a.status != Status::Move)
                .cmp(&(b.status != Status::Move))
                .then_with(|| a.to.cmp(&b.to))
                .then_with(|| a.from.cmp(&b.from))
        });
        Ok(Plan {
            items,
            to_move,
            in_place,
            left,
        })
    }

    fn songs_in(&self, scope: &Scope, roots: &[String]) -> Result<Vec<Song>, String> {
        let all = songs(&self.lib.db().conn()).map_err(|e| e.to_string())?;
        Ok(match scope {
            Scope::Library => all,
            Scope::Folder { path } => {
                let folder = path.trim().trim_end_matches(['/', '\\']).to_string();
                let key = path_key(&folder);
                if !roots
                    .iter()
                    .any(|r| key == path_key(r) || under(&folder, r))
                {
                    return Err(format!(
                        "{folder} isn't one of the library folders or inside one"
                    ));
                }
                if !fsp(&folder).is_dir() {
                    return Err(format!("{folder} doesn't exist or isn't a folder"));
                }
                all.into_iter()
                    .filter(|s| under(&s.path, &folder))
                    .collect()
            }
            Scope::Songs { ids } => {
                if ids.len() > 50_000 {
                    return Err("that's too many songs".into());
                }
                let want: HashSet<i64> = ids.iter().copied().collect();
                all.into_iter().filter(|s| want.contains(&s.id)).collect()
            }
        })
    }

    /// Moves the songs in `only` that the preview would move (worked out
    /// again here, from the database and the files, never from the request).
    pub fn run(
        &self,
        scope: &Scope,
        pattern_text: &str,
        only: &[i64],
        remove_empty: bool,
    ) -> Result<store::Run, RunError> {
        let plan = self.preview(scope, pattern_text).map_err(RunError::Bad)?;
        let only: HashSet<i64> = only.iter().copied().collect();
        let moves: Vec<Item> = plan
            .items
            .into_iter()
            .filter(|i| i.status == Status::Move && only.contains(&i.track_id))
            .collect();
        if moves.is_empty() {
            return Err(RunError::Bad("There's nothing to move.".into()));
        }
        {
            let conn = self.lib.db().conn();
            let _ = settings::set(&conn, PATTERN_KEY, &pattern_text.trim());
            let _ = settings::set(&conn, REMOVE_EMPTY_KEY, &remove_empty);
        }
        self.apply(
            &scope_label(scope),
            pattern_text,
            moves,
            Vec::new(),
            remove_empty,
        )
    }

    /// Moves `moves` as one run, recording `left` (songs that stay, with
    /// the reason) with it, so History shows them.
    fn apply(
        &self,
        label: &str,
        pattern_text: &str,
        moves: Vec<Item>,
        left: Vec<store::Problem>,
        remove_empty: bool,
    ) -> Result<store::Run, RunError> {
        let _busy = self.lib.hold().ok_or(RunError::Busy)?;
        let run_id = store::start_run(&self.lib.db().conn(), pattern_text.trim(), label)
            .map_err(|e| RunError::Failed(e.to_string()))?;
        let _ = store::set_left(&self.lib.db().conn(), run_id, &left);
        let mut failed: Vec<store::Problem> = Vec::new();
        let mut moved = 0usize;
        let mut emptied: Vec<(PathBuf, String)> = Vec::new();
        for item in &moves {
            let to = item.to.clone().expect("a move has a target");
            match self.move_one(run_id, item, &to) {
                Ok(()) => {
                    moved += 1;
                    if let (Some(dir), Some(root)) = (fsp(&item.from).parent(), &item.root) {
                        emptied.push((dir.to_path_buf(), root.clone()));
                    }
                }
                Err(e) => failed.push(store::Problem {
                    title: item.title.clone(),
                    path: item.from.clone(),
                    reason: e,
                }),
            }
        }
        let mut removed = 0usize;
        if remove_empty {
            let conn = self.lib.db().conn();
            for dir in emptied_folders(&emptied) {
                if files::remove_empty_folder(&dir) {
                    removed += 1;
                    let _ = store::add_folder(&conn, run_id, &dir.shown(), "removed");
                }
            }
        }
        let conn = self.lib.db().conn();
        store::finish_run(&conn, run_id, moved, &failed, removed)
            .map_err(|e| RunError::Failed(e.to_string()))?;
        tracing::info!(
            run = run_id,
            moved,
            failed = failed.len(),
            removed,
            "organize run finished"
        );
        store::run(&conn, run_id)
            .ok()
            .flatten()
            .ok_or_else(|| RunError::Failed("the run wasn't saved".into()))
    }

    pub fn auto(&self) -> bool {
        settings::get(&self.lib.db().conn(), AUTO_KEY)
            .ok()
            .flatten()
            .unwrap_or(false)
    }

    /// Turns organizing new downloads on or off, with the layout to use.
    /// Turning it on counts every download already there as seen: only
    /// songs downloaded from now on move on their own.
    pub fn set_auto(&self, on: bool, pattern_text: Option<&str>) -> Result<(), String> {
        if let Some(p) = pattern_text {
            Pattern::parse(p)?;
        }
        let was_on = self.auto();
        let conn = self.lib.db().conn();
        if let Some(p) = pattern_text {
            settings::set(&conn, PATTERN_KEY, &p.trim()).map_err(|e| e.to_string())?;
        }
        if on && !was_on {
            store::mark_downloads_seen(&conn).map_err(|e| e.to_string())?;
        }
        settings::set(&conn, AUTO_KEY, &on).map_err(|e| e.to_string())
    }

    /// Looks for new downloads every half minute while Murmur runs.
    pub fn start_auto(&self) {
        let me = self.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(AUTO_EVERY);
            if me.auto() {
                if let Err(e) = me.organize_new_downloads() {
                    tracing::warn!("new downloads not organized: {e}");
                }
            }
        });
    }

    /// Moves downloads that arrived since the last look into the layout.
    /// Songs that stay (need review, clash) are recorded in the run, and
    /// never tried again on their own. Returns the run, if there was one.
    pub fn organize_new_downloads(&self) -> Result<Option<store::Run>, String> {
        let ready = {
            let conn = self.lib.db().conn();
            store::new_downloads(&conn, AUTO_SETTLE_SECS).map_err(|e| e.to_string())?
        };
        if ready.is_empty() {
            return Ok(None);
        }
        let pattern_text = self.saved_pattern();
        let plan = self.preview(&Scope::Songs { ids: ready.clone() }, &pattern_text)?;
        let (moves, stays): (Vec<Item>, Vec<Item>) = plan
            .items
            .into_iter()
            .partition(|i| i.status == Status::Move);
        let left: Vec<store::Problem> = stays
            .into_iter()
            .map(|i| store::Problem {
                title: i.title,
                path: i.from,
                reason: i.reason.unwrap_or_default(),
            })
            .collect();
        let run = if moves.is_empty() && left.is_empty() {
            None
        } else {
            match self.apply("New downloads", &pattern_text, moves, left, false) {
                Ok(r) => Some(r),
                // A scan is running: try again next time.
                Err(RunError::Busy) => return Ok(None),
                Err(RunError::Bad(m) | RunError::Failed(m)) => return Err(m),
                Err(RunError::NotFound) => None,
            }
        };
        store::mark_seen(&self.lib.db().conn(), &ready).map_err(|e| e.to_string())?;
        Ok(run)
    }

    fn move_one(&self, run_id: i64, item: &Item, to: &str) -> Result<(), String> {
        let from = &fsp(&item.from);
        let stamp = stamp(from).ok_or("The file isn't there any more.")?;
        let lrc_from = from.with_extension("lrc");
        let lrc_to = fsp(to).with_extension("lrc");
        let has_lrc = lrc_from.is_file() && lrc_to.symlink_metadata().is_err();
        let mut conn = self.lib.db().conn();
        let was_private =
            privacy::Scope::ALL.map(|sc| privacy::is_excluded_in(&conn, sc, Some(item.track_id)));
        let move_id = store::add_move(
            &conn,
            &store::NewMove {
                run_id,
                track_id: item.track_id,
                from_path: &item.from,
                to_path: to,
                size: stamp.0,
                modified_ns: stamp.1,
                lrc: has_lrc.then(|| (lrc_from.shown(), lrc_to.shown())),
            },
        )
        .map_err(|e| e.to_string())?;
        let made = match files::move_file(&conn, from, &fsp(to)) {
            Ok(m) => m,
            Err(e) => {
                let _ = store::forget_move(&conn, move_id);
                return Err(e.to_string());
            }
        };
        for d in &made {
            let _ = store::add_folder(&conn, run_id, &d.shown(), "made");
        }
        if has_lrc {
            if let Err(e) = files::move_file(&conn, &lrc_from, &lrc_to) {
                tracing::warn!(file = %lrc_from.display(), "lyrics file not moved: {e}");
                let _ = store::drop_lrc(&conn, move_id);
            }
        }
        if let Err(e) = tracks::move_file(&conn, item.track_id, &item.from, to) {
            tracing::error!("song {} moved but not saved: {e}", item.track_id);
        }
        // Moving a song out of an excluded folder mustn't make it public: pin
        // it by itself on each list it was on.
        let mut privacy_added = 0;
        for (i, sc) in privacy::Scope::ALL.into_iter().enumerate() {
            if was_private[i] && !privacy::is_excluded_in(&conn, sc, Some(item.track_id)) {
                let added = privacy::set_in(
                    &mut conn,
                    sc,
                    privacy::Kind::Song,
                    &[item.track_id.to_string()],
                    true,
                )
                .map(|n| n > 0)
                .unwrap_or(false);
                if added {
                    privacy_added |= 1 << i;
                }
            }
        }
        store::done(&conn, move_id, privacy_added).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Puts a run's files back where they were. Refused, with nothing
    /// changed, while a newer run has moved some of them again: a run is
    /// undone only once, so those files could never go back afterwards.
    pub fn undo(&self, run_id: i64) -> Result<store::Run, RunError> {
        let run = store::run(&self.lib.db().conn(), run_id)
            .map_err(|e| RunError::Failed(e.to_string()))?
            .ok_or(RunError::NotFound)?;
        if run.undone_at.is_some() {
            return Err(RunError::Bad("That run was already undone.".into()));
        }
        let _busy = self.lib.hold().ok_or(RunError::Busy)?;
        let mut conn = self.lib.db().conn();
        match store::moved_again(&conn, run_id) {
            Ok(0) => {}
            Ok(n) => {
                let files = if n == 1 {
                    "1 of these files was".to_string()
                } else {
                    format!("{n} of these files were")
                };
                return Err(RunError::Bad(format!(
                    "{files} organized again later. Undo the newer run in History first, then this one."
                )));
            }
            Err(e) => return Err(RunError::Failed(e.to_string())),
        }
        let folders = store::folders(&conn, run_id).map_err(|e| RunError::Failed(e.to_string()))?;
        // Folders the run removed come back first (outermost first), so files
        // can go back into them.
        let mut removed: Vec<&store::Folder> =
            folders.iter().filter(|f| f.kind == "removed").collect();
        removed.sort_by_key(|f| f.path.len());
        for f in removed {
            if let Err(e) = files::make_folder(&fsp(&f.path)) {
                tracing::warn!(folder = %f.path, "folder not made again: {e}");
            }
        }
        let moves = store::moves(&conn, run_id).map_err(|e| RunError::Failed(e.to_string()))?;
        let mut back = 0usize;
        let mut left: Vec<store::Problem> = Vec::new();
        for m in moves.iter().rev().filter(|m| m.state == "done") {
            match undo_one(&mut conn, m) {
                Ok(()) => back += 1,
                Err(reason) => {
                    let _ = store::set_state(&conn, m.id, "left");
                    left.push(store::Problem {
                        title: m.title.clone().unwrap_or_default(),
                        path: m.to_path.clone(),
                        reason,
                    });
                }
            }
        }
        // Folders the run made go again once empty, innermost first.
        let mut made: Vec<&store::Folder> = folders.iter().filter(|f| f.kind == "made").collect();
        made.sort_by_key(|f| std::cmp::Reverse(f.path.len()));
        for f in made {
            files::remove_empty_folder(&fsp(&f.path));
        }
        store::finish_undo(&conn, run_id, back, &left)
            .map_err(|e| RunError::Failed(e.to_string()))?;
        tracing::info!(run = run_id, back, left = left.len(), "organize run undone");
        store::run(&conn, run_id)
            .ok()
            .flatten()
            .ok_or(RunError::NotFound)
    }
}

fn undo_one(conn: &mut rusqlite::Connection, m: &store::Move) -> Result<(), String> {
    let now: Option<String> = conn
        .query_row(
            "SELECT file_path FROM tracks WHERE id = ?1",
            [m.track_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if now.as_deref().map(path_key) != Some(path_key(&m.to_path)) {
        return Err("The song's file was moved again since.".into());
    }
    let to = &fsp(&m.to_path);
    match stamp(to) {
        None => return Err("The file isn't in its new place any more.".into()),
        Some(s) if s != (m.size, m.modified_ns) => {
            return Err("The file was changed since, so Murmur leaves it.".into())
        }
        Some(_) => {}
    }
    files::move_file(conn, to, &fsp(&m.from_path)).map_err(|e| match e {
        files::FileError::Taken(_) => "Another file is in its old place now.".to_string(),
        e => e.to_string(),
    })?;
    if let (Some(lf), Some(lt)) = (&m.lrc_from, &m.lrc_to) {
        if let Err(e) = files::move_file(conn, &fsp(lt), &fsp(lf)) {
            tracing::warn!(file = %lt, "lyrics file not moved back: {e}");
        }
    }
    tracks::move_file(conn, m.track_id, &m.to_path, &m.from_path).map_err(|e| e.to_string())?;
    for (i, sc) in privacy::Scope::ALL.into_iter().enumerate() {
        if m.privacy_added & (1 << i) != 0 {
            let _ = privacy::set_in(
                conn,
                sc,
                privacy::Kind::Song,
                &[m.track_id.to_string()],
                false,
            );
        }
    }
    store::set_state(conn, m.id, "undone").map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Debug)]
pub enum RunError {
    Bad(String),
    /// A scan or another run is going on.
    Busy,
    NotFound,
    Failed(String),
}

fn scope_label(s: &Scope) -> String {
    match s {
        Scope::Library => "Whole library".into(),
        Scope::Folder { path } => path.trim().trim_end_matches(['/', '\\']).to_string(),
        Scope::Songs { ids } if ids.len() == 1 => "1 song".into(),
        Scope::Songs { ids } => format!("{} songs", ids.len()),
    }
}

/// The folders a run emptied: each moved file's old folder and the ones
/// above it, up to (never including) its library folder, innermost first.
fn emptied_folders(dirs: &[(PathBuf, String)]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (dir, root) in dirs {
        let mut d = Some(dir.as_path());
        while let Some(x) = d {
            let s = x.shown();
            if !under(&s, root) {
                break;
            }
            if seen.insert(path_key(&s)) {
                out.push(x.to_path_buf());
            }
            d = x.parent();
        }
    }
    // Deeper first, so a parent is tried after its children are gone.
    out.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    out
}

/// A path as the library stores it (Windows style, like the scan), and
/// back. Off Windows (tests), stored backslashes are slashes on disk.
trait Shown {
    fn shown(&self) -> String;
}

impl<P: AsRef<Path>> Shown for P {
    fn shown(&self) -> String {
        murmur_core::files::stored_path(self.as_ref())
    }
}

fn fsp(s: impl AsRef<str>) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(s.as_ref())
    } else {
        PathBuf::from(s.as_ref().replace('\\', "/"))
    }
}

fn under(p: &str, folder: &str) -> bool {
    path_key(p).starts_with(&format!("{}\\", path_key(folder)))
}

fn stamp(p: &Path) -> Option<(i64, i64)> {
    let m = std::fs::metadata(p).ok().filter(|m| m.is_file())?;
    let ns = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    Some((m.len() as i64, ns))
}

/// A library song with a file, as organize sees it.
#[derive(Debug, Clone)]
struct Song {
    id: i64,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    path: String,
    missing: bool,
}

fn songs(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<Song>> {
    let has_files: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'library_files')",
        [],
        |r| r.get(0),
    )?;
    let sql = if has_files {
        "SELECT t.id, t.title, t.artist, t.album, t.file_path, COALESCE(f.missing, 0)
         FROM tracks t LEFT JOIN library_files f ON f.track_id = t.id
         WHERE t.file_path IS NOT NULL AND t.hidden = 0"
    } else {
        "SELECT id, title, artist, album, file_path, 0 FROM tracks
         WHERE file_path IS NOT NULL AND hidden = 0"
    };
    let mut st = conn.prepare(sql)?;
    let rows = st.query_map([], |r| {
        Ok(Song {
            id: r.get(0)?,
            title: r.get(1)?,
            artist: r.get(2)?,
            album: r.get(3)?,
            path: r.get(4)?,
            missing: r.get::<_, i64>(5)? != 0,
        })
    })?;
    rows.collect()
}

/// Songs whose artists wait for the user in Credits (when that module is on).
fn needs_review(conn: &rusqlite::Connection) -> HashSet<i64> {
    let has: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'credit_checks')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if !has {
        return HashSet::new();
    }
    conn.prepare("SELECT track_id FROM credit_checks WHERE state = 'review'")
        .and_then(|mut st| st.query_map([], |r| r.get(0))?.collect())
        .unwrap_or_default()
}

fn left(s: &Song, root: Option<&str>, reason: &str) -> Item {
    Item {
        track_id: s.id,
        title: s.title.clone(),
        artist: s.artist.clone(),
        root: root.map(str::to_string),
        from: s.path.clone(),
        to: None,
        status: Status::Left,
        reason: Some(reason.into()),
    }
}

/// What a song's tags fill the pattern with.
pub fn fields_for(
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
    info: &tags::FileInfo,
) -> Option<Fields> {
    let artist = info
        .album_artist
        .clone()
        .or_else(|| info.artists.first().cloned())
        .or_else(|| artist.map(str::to_string))
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())?;
    let album = album
        .map(str::to_string)
        .or_else(|| info.album.clone())
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        // A one-song release (the album is the song's own title) is a single.
        .filter(|a| names::fold(a) != names::fold(title));
    Some(Fields {
        artist,
        album,
        year: info.year,
        track: info.track,
        disc: info
            .disc
            .filter(|d| *d > 1 || info.disc_total.is_some_and(|t| t > 1)),
        title: title.to_string(),
    })
}

fn place(s: Song, roots: &[String], pattern: &Pattern, review: &HashSet<i64>) -> Item {
    let path = &fsp(&s.path);
    if s.missing || !path.is_file() {
        return left(&s, None, "The file is missing.");
    }
    // The innermost library folder it's in.
    let Some(root) = roots
        .iter()
        .filter(|r| under(&s.path, r))
        .max_by_key(|r| r.len())
    else {
        return left(&s, None, "It isn't in one of the library folders.");
    };
    if review.contains(&s.id) {
        return left(
            &s,
            Some(root),
            "Its artists need review in Resolve metadata first.",
        );
    }
    let info = tags::read(path).unwrap_or_default();
    let Some(fields) = fields_for(&s.title, s.artist.as_deref(), s.album.as_deref(), &info) else {
        return left(&s, Some(root), "It has no artist.");
    };
    let parts = pattern.render(&fields);
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut target = PathBuf::from(root);
    for p in &parts {
        target.push(p);
    }
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    if !ext.is_empty() {
        name.push(".");
        name.push(&ext);
    }
    target.set_file_name(name);
    let to = target.shown();
    if path_key(&to) == path_key(&s.path) {
        let mut it = left(&s, Some(root), "");
        it.status = Status::InPlace;
        it.reason = None;
        it.to = Some(s.path.clone());
        return it;
    }
    if to.chars().count() > pattern::MAX_PATH {
        return left(
            &s,
            Some(root),
            "The new path would be too long for a file path.",
        );
    }
    if fsp(&to).symlink_metadata().is_ok() {
        let mut it = left(&s, Some(root), "Another file is already in its new place.");
        it.to = Some(to);
        return it;
    }
    Item {
        track_id: s.id,
        title: s.title,
        artist: s.artist,
        root: Some(root.clone()),
        from: s.path,
        to: Some(to),
        status: Status::Move,
        reason: None,
    }
}

/// Two songs that would go to the same place both stay where they are.
fn flag_clashes(items: &mut [Item]) {
    let mut count: HashMap<String, usize> = HashMap::new();
    for i in items.iter().filter(|i| i.status == Status::Move) {
        *count
            .entry(path_key(i.to.as_deref().unwrap_or("")))
            .or_default() += 1;
    }
    for i in items.iter_mut().filter(|i| i.status == Status::Move) {
        if count
            .get(&path_key(i.to.as_deref().unwrap_or("")))
            .copied()
            .unwrap_or(0)
            > 1
        {
            i.status = Status::Left;
            i.reason =
                Some("Another song would go to the same place (the same song twice?).".into());
        }
    }
}

impl Module for Organizer {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            ModuleHealth {
                ok: true,
                details: serde_json::json!({}),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_prefer_the_album_artist_then_the_first_artist() {
        let mut info = tags::FileInfo {
            artists: vec!["Tyler, The Creator".into(), "Kali Uchis".into()],
            track: Some(4),
            ..Default::default()
        };
        let f = fields_for(
            "See You Again",
            Some("Tyler, The Creator, Kali Uchis"),
            Some("Flower Boy"),
            &info,
        )
        .unwrap();
        assert_eq!(f.artist, "Tyler, The Creator");
        info.album_artist = Some("Various Artists".into());
        let f = fields_for("x", None, Some("Comp"), &info).unwrap();
        assert_eq!(f.artist, "Various Artists");
        assert!(fields_for("x", None, None, &tags::FileInfo::default()).is_none());
    }

    #[test]
    fn a_one_song_release_is_a_single() {
        let info = tags::FileInfo {
            track: Some(1),
            ..Default::default()
        };
        let f = fields_for(
            "i am impossible",
            Some("Lucy Bedroque"),
            Some("I Am Impossible"),
            &info,
        )
        .unwrap();
        assert_eq!(f.album, None);
    }

    #[test]
    fn emptied_folders_stop_at_the_library_folder() {
        let root = if cfg!(windows) { "C:\\lib" } else { "/lib" };
        let d = Path::new(root).join("rap").join("old");
        let out = emptied_folders(&[(d.clone(), root.to_string())]);
        assert_eq!(out, vec![d.clone(), d.parent().unwrap().to_path_buf()]);
    }
}
