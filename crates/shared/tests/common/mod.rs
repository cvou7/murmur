//! Several Murmurs in one test, each with its own database and the real
//! playlists module.
#![allow(dead_code)]

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use murmur_core::shared_lists::SharedListsSlot;
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{Config, CoreContext, Database};
use murmur_playlists::store as playlists;
use murmur_shared::lists::{Lists, View};
use murmur_shared::ops::{ListId, Role};
use murmur_shared::store::Status;

pub struct Pc {
    pub db: Arc<Database>,
    pub lists: Lists,
    pub ctx: CoreContext,
}

pub fn context() -> CoreContext {
    CoreContext {
        parts: Default::default(),
        sound: Default::default(),
        config: Arc::new(Config::parse(Path::new("t.toml"), "").unwrap()),
        db: Arc::new(Database::open_in_memory().unwrap()),
        tools: murmur_core::Tools::path_only(),
        listens: Default::default(),
        related: Default::default(),
        catalog: Default::default(),
        artist_order: Default::default(),
        shared_lists: SharedListsSlot::default(),
    }
}

pub fn yt(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id:0>11}")
}

impl Pc {
    pub fn new(name: &str) -> Pc {
        let ctx = context();
        murmur_playlists::Playlists::start(&ctx).unwrap();
        let lists = Lists::new(ctx.db.clone(), ctx.shared_lists.clone()).unwrap();
        lists.set_name(name).unwrap();
        Pc {
            db: ctx.db.clone(),
            lists,
            ctx,
        }
    }

    pub fn song(&self, id: &str) -> i64 {
        tracks::insert_or_get(
            &self.db.conn(),
            &NewTrack {
                source: "youtube".into(),
                source_id: Some(format!("{id:0>11}")),
                source_url: Some(yt(id)),
                title: format!("Song {id}"),
                artist: Some("Someone".into()),
                duration: Some(100.0),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id
    }

    pub fn file(&self, path: &str, title: &str) -> i64 {
        tracks::insert_or_get(
            &self.db.conn(),
            &NewTrack {
                source: "local".into(),
                title: title.into(),
                artist: Some("Someone".into()),
                duration: Some(100.0),
                file_path: Some(path.into()),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id
    }

    pub fn playlist(&self, name: &str, songs: &[&str]) -> i64 {
        let ids: Vec<i64> = songs.iter().map(|s| self.song(s)).collect();
        let mut c = self.db.conn();
        let p = playlists::create(&c, name).unwrap().id;
        playlists::add(&mut c, p, &ids).unwrap();
        p
    }

    pub fn add(&self, playlist: i64, song: &str) {
        let t = self.song(song);
        playlists::add(&mut self.db.conn(), playlist, &[t]).unwrap();
    }

    pub fn entries(&self, playlist: i64) -> Vec<i64> {
        let l = playlists::get(&self.db.conn(), playlist).unwrap();
        l.entries.iter().map(|e| e.entry_id).collect()
    }

    pub fn take_out(&self, playlist: i64, at: usize) {
        let e = self.entries(playlist)[at];
        playlists::remove(&mut self.db.conn(), playlist, e).unwrap();
    }

    pub fn move_song(&self, playlist: i64, from: usize, to: usize) {
        let e = self.entries(playlist)[from];
        playlists::move_entry(&mut self.db.conn(), playlist, e, to).unwrap();
    }

    pub fn titles(&self, playlist: i64) -> Vec<String> {
        let l = playlists::get(&self.db.conn(), playlist).unwrap();
        l.entries
            .into_iter()
            .map(|e| e.track.title.replace("Song ", ""))
            .collect()
    }

    pub fn view(&self, id: &ListId) -> View {
        self.lists.get(id).unwrap().unwrap()
    }

    pub fn status(&self, id: &ListId) -> Status {
        self.view(id).list.status
    }

    pub fn copy(&self, id: &ListId) -> i64 {
        self.view(id).list.playlist.unwrap()
    }

    pub fn person(&self) -> iroh::PublicKey {
        self.lists.me().unwrap().unwrap().0.public()
    }

    pub fn wait_on(&self, id: &ListId) -> bool {
        self.lists
            .get(id)
            .unwrap()
            .is_some_and(|v| v.list.status == Status::On)
    }
}

/// Hands everything `a` has to `b`, as a connection would.
pub fn send(a: &Pc, b: &Pc, id: &ListId) {
    a.lists.catch_up().unwrap();
    let have: HashSet<String> = match b.lists.get(id).unwrap() {
        Some(v) => v.state.hashes().into_iter().collect(),
        None => return,
    };
    b.lists
        .receive(id, a.view(id).state.missing_from(&have))
        .unwrap();
}

pub fn swap(a: &Pc, b: &Pc, id: &ListId) {
    send(a, b, id);
    send(b, a, id);
}

/// `b` joins through `a`.
pub fn join(owner: &Pc, via: &Pc, b: &Pc, id: &ListId, role: Role) {
    let code = owner.lists.invite(id, role).unwrap();
    if !std::ptr::eq(owner, via) {
        swap(owner, via, id);
    }
    b.lists.join(&code).unwrap();
    let request = b.view(id).list.request.unwrap();
    via.lists.receive(id, request.ops).unwrap();
    send(via, b, id);
    assert_eq!(b.status(id), Status::On);
}
