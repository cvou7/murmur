//! Auto-organize: moves and renames library files into one
//! layout, by default `Artist/Album/01 Title.ext`.
//!
//! It's the one deliberate exception to "the library folders are read-only"
//! , so: it runs only when the user presses it, after a preview
//! of every move, or by itself for new downloads and songs the user edits
//! once they've turned that on; a file is never replaced (moves go through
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
use murmur_core::song_edits::{self, ArtistPick, Waiting};
use murmur_core::{names, privacy, settings, tags, tracks, Module};
use serde::{Deserialize, Serialize};

use crate::Library;
use pattern::{Fields, Pattern};

pub const NAME: &str = "organize";
const PATTERN_KEY: &str = "organize.pattern";
const REMOVE_EMPTY_KEY: &str = "organize.remove_empty";
/// Organize new downloads and edited songs on their own (off until the user
/// turns it on). Named for the downloads, which were all it did at first.
const AUTO_KEY: &str = "organize.auto_downloads";
/// How often new downloads and edited songs are looked for.
const AUTO_EVERY: std::time::Duration = std::time::Duration::from_secs(10);
/// A download is left alone this long after its file last changed, so its
/// name cleanup and artist check have finished with it.
const AUTO_SETTLE_SECS: u64 = 120;
/// An edited song moves this long after its last change, so several edits, or
/// an Undo right away, move it once or not at all. A song whose file couldn't
/// be moved waits twice as long each time.
const EDIT_SETTLE_MS: i64 = 10_000;
/// Tries before a file that can't be moved is left and listed (over an hour).
const EDIT_TRIES: i64 = 9;
/// What History calls runs that followed the user's edits.
const EDITS_LABEL: &str = "Edited songs";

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
        let (review, picks, whole) = {
            let conn = self.lib.db().conn();
            let picks = song_edits::picks(&conn).map_err(|e| e.to_string())?;
            (needs_review(&conn), picks, whole_names(&conn))
        };
        let mut items: Vec<Item> = songs
            .into_iter()
            .map(|s| {
                let who = Who {
                    pick: picks.get(&s.id),
                    whole: &whole,
                };
                place(s, &roots, &pattern, &review, who)
            })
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

    /// Turns organizing on its own on or off, with the layout to use.
    /// Turning it on counts every download already there as seen and forgets
    /// earlier edits: only songs downloaded or edited from now on move.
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
            song_edits::forget_waiting(&conn).map_err(|e| e.to_string())?;
        }
        settings::set(&conn, AUTO_KEY, &on).map_err(|e| e.to_string())
    }

    /// Looks for new downloads and edited songs while Murmur runs.
    pub fn start_auto(&self) {
        let me = self.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(AUTO_EVERY);
            if me.auto() {
                if let Err(e) = me.organize_new_downloads() {
                    tracing::warn!("new downloads not organized: {e}");
                }
                if let Err(e) = me.organize_edited(song_edits::now_ms()) {
                    tracing::warn!("edited songs not organized: {e}");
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

    /// Moves the songs whose details the user changed to where those say, and
    /// puts a file back when the change that moved it was undone. `now` is in
    /// milliseconds since 1970. Returns the run, if anything moved or a song
    /// that should have stayed where it was.
    pub fn organize_edited(&self, now: i64) -> Result<Option<store::Run>, String> {
        let db = |e: rusqlite::Error| e.to_string();
        let (ready, new) = {
            let conn = self.lib.db().conn();
            let waiting = song_edits::waiting(&conn).map_err(db)?;
            if waiting.is_empty() {
                return Ok(None);
            }
            // The user may still be busy with these: one run for all of them.
            let first: Vec<&Waiting> = waiting.iter().filter(|w| w.tries == 0).collect();
            let quiet = first.iter().all(|w| now - w.at >= EDIT_SETTLE_MS)
                || first.iter().any(|w| now - w.at >= 30 * EDIT_SETTLE_MS);
            let ready: Vec<Waiting> = waiting
                .iter()
                .filter(|w| quiet || w.tries > 0)
                .filter(|w| now - w.at >= EDIT_SETTLE_MS << w.tries.min(EDIT_TRIES))
                .cloned()
                .collect();
            (ready, store::unseen_downloads(&conn).map_err(db)?)
        };
        let mut ready: Vec<Waiting> = ready
            .into_iter()
            .filter(|w| !new.contains(&w.track_id))
            .collect();
        if ready.is_empty() {
            return Ok(None);
        }

        // Changes that were undone first: their files go back.
        let mut stuck: HashSet<i64> = HashSet::new();
        for w in ready.iter().filter(|w| w.undone > 0) {
            match self.follow_undo(w)? {
                Back::Done => song_edits::dealt_with(&self.lib.db().conn(), w).map_err(db)?,
                Back::Busy => return Ok(None),
                Back::Failed(why) => {
                    tracing::warn!(track = w.track_id, "file not put back yet: {why}");
                    let conn = self.lib.db().conn();
                    if w.tries + 1 < EDIT_TRIES {
                        song_edits::try_again(&conn, w).map_err(db)?;
                    } else {
                        song_edits::dealt_with(&conn, w).map_err(db)?;
                    }
                }
                Back::Place => continue,
            }
            stuck.insert(w.track_id);
        }
        ready.retain(|w| !stuck.contains(&w.track_id));
        if ready.is_empty() {
            return Ok(None);
        }

        let pattern_text = self.saved_pattern();
        let ids = ready.iter().map(|w| w.track_id).collect();
        let plan = self.preview(&Scope::Songs { ids }, &pattern_text)?;
        let last_try: HashMap<i64, bool> = ready
            .iter()
            .map(|w| (w.track_id, w.tries + 1 >= EDIT_TRIES))
            .collect();
        let mut moves = Vec::new();
        let mut left = Vec::new();
        for i in plan.items {
            if i.status == Status::Move {
                moves.push(i);
            } else if i.root.is_some() {
                // A song outside the library folders is none of organize's
                // business, so only the others are worth a line in History.
                left.push(store::Problem {
                    title: i.title,
                    path: i.from,
                    reason: i.reason.unwrap_or_default(),
                });
            }
        }
        let mut again: HashSet<i64> = HashSet::new();
        let mut run = None;
        if !moves.is_empty() || !left.is_empty() {
            let from: HashMap<String, i64> =
                moves.iter().map(|i| (i.from.clone(), i.track_id)).collect();
            let remove_empty = self.saved_remove_empty();
            let r = match self.apply(
                EDITS_LABEL,
                &pattern_text,
                moves,
                left.clone(),
                remove_empty,
            ) {
                Ok(r) => r,
                // A scan is running: try again next time.
                Err(RunError::Busy) => return Ok(None),
                Err(RunError::Bad(m) | RunError::Failed(m)) => return Err(m),
                Err(RunError::NotFound) => return Ok(None),
            };
            // A file in use now is tried again later, then listed as left.
            for f in &r.failed {
                match from.get(&f.path) {
                    Some(id) if !last_try[id] => {
                        again.insert(*id);
                    }
                    _ => left.push(f.clone()),
                }
            }
            let conn = self.lib.db().conn();
            if r.moved == 0 && left.is_empty() {
                store::forget_run(&conn, r.id).map_err(db)?;
            } else {
                store::set_left(&conn, r.id, &left).map_err(db)?;
                // They're either tried again or listed as left.
                store::finish_run(
                    &conn,
                    r.id,
                    r.moved as usize,
                    &[],
                    r.folders_removed as usize,
                )
                .map_err(db)?;
                run = store::run(&conn, r.id).map_err(db)?;
            }
        }
        let conn = self.lib.db().conn();
        for w in &ready {
            if again.contains(&w.track_id) {
                song_edits::try_again(&conn, w).map_err(db)?;
            } else {
                song_edits::dealt_with(&conn, w).map_err(db)?;
            }
        }
        Ok(run)
    }

    /// The user undid changes that had moved the song's file: it goes back to
    /// where it was, even if that isn't where the layout would put it. A song
    /// no edit moved stays.
    fn follow_undo(&self, w: &Waiting) -> Result<Back, String> {
        let db = |e: rusqlite::Error| e.to_string();
        let pattern_text = self.saved_pattern();
        let ids = vec![w.track_id];
        let mut went_back = false;
        for _ in 0..w.undone {
            let plan = self.preview(&Scope::Songs { ids: ids.clone() }, &pattern_text)?;
            if plan.in_place > 0 {
                return Ok(Back::Done);
            }
            let Some(_busy) = self.lib.hold() else {
                return Ok(Back::Busy);
            };
            let mut conn = self.lib.db().conn();
            let Some((run_id, m)) =
                store::latest_move(&conn, w.track_id, EDITS_LABEL).map_err(db)?
            else {
                break;
            };
            remake_folders(&conn, run_id)?;
            if let Err(why) = undo_one(&mut conn, &m) {
                return Ok(Back::Failed(why));
            }
            went_back = true;
            remove_made_folders(&conn, run_id)?;
            let (some_left, back) = store::still_moved(&conn, run_id).map_err(db)?;
            if !some_left {
                store::finish_undo(&conn, run_id, back, &[]).map_err(db)?;
            }
        }
        // A changed file that moved some other way since goes where its
        // details say.
        let moved_before = !went_back
            && store::edit_moved(&self.lib.db().conn(), w.track_id, EDITS_LABEL).map_err(db)?;
        Ok(if moved_before {
            Back::Place
        } else {
            Back::Done
        })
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
        remake_folders(&conn, run_id).map_err(RunError::Failed)?;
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
        remove_made_folders(&conn, run_id).map_err(RunError::Failed)?;
        store::finish_undo(&conn, run_id, back, &left)
            .map_err(|e| RunError::Failed(e.to_string()))?;
        tracing::info!(run = run_id, back, left = left.len(), "organize run undone");
        store::run(&conn, run_id)
            .ok()
            .flatten()
            .ok_or(RunError::NotFound)
    }
}

/// What following an Undo came to.
enum Back {
    Done,
    /// A scan or a run is going on.
    Busy,
    Failed(String),
    /// Its file goes where the layout says, like any edited song's.
    Place,
}

/// Folders a run removed come back (outermost first), so files can go back
/// into them.
fn remake_folders(conn: &rusqlite::Connection, run_id: i64) -> Result<(), String> {
    let folders = store::folders(conn, run_id).map_err(|e| e.to_string())?;
    let mut removed: Vec<&store::Folder> = folders.iter().filter(|f| f.kind == "removed").collect();
    removed.sort_by_key(|f| f.path.len());
    for f in removed {
        if let Err(e) = files::make_folder(&fsp(&f.path)) {
            tracing::warn!(folder = %f.path, "folder not made again: {e}");
        }
    }
    Ok(())
}

/// Folders a run made go again once empty, innermost first.
fn remove_made_folders(conn: &rusqlite::Connection, run_id: i64) -> Result<(), String> {
    let folders = store::folders(conn, run_id).map_err(|e| e.to_string())?;
    let mut made: Vec<&store::Folder> = folders.iter().filter(|f| f.kind == "made").collect();
    made.sort_by_key(|f| std::cmp::Reverse(f.path.len()));
    for f in made {
        files::remove_empty_folder(&fsp(&f.path));
    }
    Ok(())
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
    known: Known,
}

fn songs(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<Song>> {
    let has_files: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'library_files')",
        [],
        |r| r.get(0),
    )?;
    // A release counts only while the song is still on the album of its name.
    let on = "LEFT JOIN track_releases r ON r.track_id = t.id
              AND lower(trim(r.title)) = lower(trim(t.album))";
    let sql = if has_files {
        format!(
            "SELECT t.id, t.title, t.artist, t.album, t.file_path, COALESCE(f.missing, 0),
                    r.track_number, r.track_count
             FROM tracks t LEFT JOIN library_files f ON f.track_id = t.id {on}
             WHERE t.file_path IS NOT NULL AND t.hidden = 0"
        )
    } else {
        format!(
            "SELECT t.id, t.title, t.artist, t.album, t.file_path, 0,
                    r.track_number, r.track_count
             FROM tracks t {on}
             WHERE t.file_path IS NOT NULL AND t.hidden = 0"
        )
    };
    let mut st = conn.prepare(&sql)?;
    let rows = st.query_map([], |r| {
        Ok(Song {
            id: r.get(0)?,
            title: r.get(1)?,
            artist: r.get(2)?,
            album: r.get(3)?,
            path: r.get(4)?,
            missing: r.get::<_, i64>(5)? != 0,
            known: Known {
                number: r.get(6)?,
                several: r.get::<_, Option<i64>>(7)?.is_some_and(|n| n > 1),
            },
        })
    })?;
    let mut songs: Vec<Song> = rows.collect::<rusqlite::Result<_>>()?;
    mark_album_mates(&mut songs);
    Ok(songs)
}

/// An album two differently titled songs by one artist are on has several
/// songs. Copies of one song don't count.
fn mark_album_mates(songs: &mut [Song]) {
    let key = |s: &Song| {
        let album = names::fold(s.album.as_deref()?);
        let artist = s.artist.as_deref()?.split(names::ARTIST_JOIN).next()?;
        let artist = names::fold(artist);
        (!album.is_empty() && !artist.is_empty()).then_some((album, artist))
    };
    let mut titles: HashMap<(String, String), HashSet<String>> = HashMap::new();
    for s in songs.iter() {
        if let Some(k) = key(s) {
            titles.entry(k).or_default().insert(names::fold(&s.title));
        }
    }
    for s in songs.iter_mut() {
        if key(s).is_some_and(|k| titles[&k].len() > 1) {
            s.known.several = true;
        }
    }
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
    who: Who,
    known: Known,
) -> Option<Fields> {
    let artist = folder_artist(artist, info, who)?;
    // Several songs, by the release's track list, the file's own numbers or
    // another of your songs on it. Not knowing counts as one.
    let several = known.several
        || info.track_total.is_some_and(|n| n > 1)
        || info.track.is_some_and(|n| n > 1);
    let album = album
        .map(str::to_string)
        .or_else(|| info.album.clone())
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        // A one-song release (the album is the song's own title) is a single.
        .filter(|a| several || names::fold(a) != names::fold(title));
    Some(Fields {
        artist,
        album,
        year: info.year,
        track: info.track.or(known.number),
        disc: info
            .disc
            .filter(|d| *d > 1 || info.disc_total.is_some_and(|t| t > 1)),
        title: title.to_string(),
    })
}

/// What Murmur knows about a song's release besides the file's tags.
#[derive(Debug, Clone, Copy, Default)]
pub struct Known {
    /// It has more than one song.
    pub several: bool,
    /// The song's number on it.
    pub number: Option<u32>,
}

/// Names with a comma in them that MusicBrainz confirmed as one artist's
/// ("Tyler, The Creator"), as `names::compact` keys (when the artist pages
/// are on, which look them up).
fn whole_names(conn: &rusqlite::Connection) -> HashSet<String> {
    let has: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'artist_lookups')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if !has {
        return HashSet::new();
    }
    conn.prepare(
        "SELECT substr(key, 7) FROM artist_lookups WHERE key LIKE 'local:%' AND mbid IS NOT NULL",
    )
    .and_then(|mut st| st.query_map([], |r| r.get(0))?.collect())
    .unwrap_or_default()
}

/// What's known about a song's artists besides its artist line.
#[derive(Clone, Copy)]
pub struct Who<'a> {
    /// Artists the user gave it.
    pub pick: Option<&'a ArtistPick>,
    /// Names that hold a comma.
    pub whole: &'a HashSet<String>,
}

/// Whose folder a song goes in: the first artist Murmur shows for it.
///
/// The file's album artist stands above that, so an album whose songs have
/// different artists stays in one folder. It stops counting once the user
/// gave the song another artist, since it's still about the old one, unless
/// the new line names it too or it only says "Various Artists".
fn folder_artist(
    line: Option<&str>,
    info: &tags::FileInfo,
    Who { pick, whole }: Who,
) -> Option<String> {
    let tidy = |s: &str| Some(names::tidy(s)).filter(|s| !s.is_empty());
    let album_artist = info.album_artist.as_deref().and_then(tidy);
    let in_file = info.artists.first().and_then(|a| tidy(a));
    let Some(line) = line.and_then(tidy) else {
        return album_artist.or(in_file);
    };
    let parts: Vec<&str> = line.split(names::ARTIST_JOIN).collect();
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    // The artist's name can hold the separator ("Tyler, The Creator").
    let at = |name: &str, from: usize| {
        (from + 1..=parts.len())
            .map(|to| parts[from..to].join(names::ARTIST_JOIN))
            .find(|n| same(n, name))
    };
    let from_file = in_file.as_deref().and_then(|a| at(a, 0));
    // Typed as one line, so split at every comma, even in a name MusicBrainz
    // says is one artist's.
    let confirmed = (2..=parts.len())
        .rev()
        .map(|to| parts[..to].join(names::ARTIST_JOIN))
        .find(|n| whole.contains(&names::compact(n)));
    let own = confirmed
        .or_else(|| pick.and_then(|p| tidy(&p.first)))
        .or_else(|| from_file.clone())
        .unwrap_or_else(|| parts[0].to_string());
    let Some(album_artist) = album_artist else {
        return Some(own);
    };
    let named = (0..parts.len()).any(|i| at(&album_artist, i).is_some());
    let various = ["various artists", "various", "va", "v.a."]
        .contains(&album_artist.to_lowercase().as_str());
    // With no pick on record (a song changed before Murmur kept them), the
    // file still naming someone else says the artist was changed here.
    let changed = match pick {
        Some(p) => p.over == album_artist,
        None => from_file.is_none(),
    };
    Some(if changed && !named && !various {
        own
    } else {
        album_artist
    })
}

fn place(s: Song, roots: &[String], pattern: &Pattern, review: &HashSet<i64>, who: Who) -> Item {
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
    // Artists the user gave the song themselves need no review.
    if review.contains(&s.id) && who.pick.is_none() {
        return left(&s, Some(root), "Its artists need review in Clean up first.");
    }
    let info = tags::read(path).unwrap_or_default();
    let Some(fields) = fields_for(
        &s.title,
        s.artist.as_deref(),
        s.album.as_deref(),
        &info,
        who,
        s.known,
    ) else {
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

    fn nobody() -> Who<'static> {
        static NONE: std::sync::LazyLock<HashSet<String>> = std::sync::LazyLock::new(HashSet::new);
        Who {
            pick: None,
            whole: &NONE,
        }
    }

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
            nobody(),
            Known::default(),
        )
        .unwrap();
        assert_eq!(f.artist, "Tyler, The Creator");
        info.album_artist = Some("Various Artists".into());
        let f = fields_for("x", None, Some("Comp"), &info, nobody(), Known::default()).unwrap();
        assert_eq!(f.artist, "Various Artists");
        assert!(fields_for(
            "x",
            None,
            None,
            &tags::FileInfo::default(),
            nobody(),
            Known::default()
        )
        .is_none());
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
            nobody(),
            Known::default(),
        )
        .unwrap();
        assert_eq!(f.album, None);
    }

    #[test]
    fn a_release_with_several_songs_keeps_its_folder() {
        let fields = |info: &tags::FileInfo, known| {
            fields_for(
                "Mantras",
                Some("diegointhedark"),
                Some("mantras"),
                info,
                nobody(),
                known,
            )
            .unwrap()
        };
        let bare = tags::FileInfo::default();
        assert_eq!(fields(&bare, Known::default()).album, None);
        let listed = Known {
            several: true,
            number: Some(2),
        };
        let f = fields(&bare, listed);
        assert_eq!(f.album.as_deref(), Some("mantras"));
        assert_eq!(f.track, Some(2));
        let tagged = tags::FileInfo {
            track: Some(1),
            track_total: Some(3),
            ..Default::default()
        };
        let f = fields(&tagged, listed);
        assert!(f.album.is_some());
        assert_eq!(f.track, Some(1), "the file's number comes first");
    }

    #[test]
    fn emptied_folders_stop_at_the_library_folder() {
        let root = if cfg!(windows) { "C:\\lib" } else { "/lib" };
        let d = Path::new(root).join("rap").join("old");
        let out = emptied_folders(&[(d.clone(), root.to_string())]);
        assert_eq!(out, vec![d.clone(), d.parent().unwrap().to_path_buf()]);
    }
}
