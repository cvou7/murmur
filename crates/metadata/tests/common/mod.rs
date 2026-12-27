//! The sites answered from saved files, and small helpers.
#![allow(dead_code)]

use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur_core::module::BoxFuture;
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{Database, Module};
use murmur_metadata::sources::{Seen, Sources};
use murmur_metadata::Metadata;
use serde_json::{json, Value};
use tower::ServiceExt;

pub fn fixture(name: &str) -> Value {
    let p = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

#[derive(Default)]
pub struct Fake {
    pub page: Option<Value>,
    pub recordings: Option<Value>,
    pub release: Option<Value>,
    pub listing: Option<Value>,
    pub itunes: Option<Value>,
    pub itunes_album: Option<Value>,
    pub deezer: Option<Value>,
    pub deezer_album: Option<Value>,
    pub ytmusic: Option<Value>,
    pub cover_exists: bool,
    /// MusicBrainz is too busy to answer.
    pub mb_busy: bool,
    /// Pictures by link (a link that isn't here isn't there).
    pub pictures: Vec<(String, Vec<u8>)>,
    pub asked: Arc<Mutex<Vec<String>>>,
    /// What the site says about a link now (`None`: it doesn't answer).
    pub seen: Arc<Mutex<Option<Seen>>>,
    /// Why a link can't be opened, in the site's words.
    pub closed: Arc<Mutex<Option<String>>>,
}

impl Sources for Fake {
    fn page(&self, url: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        self.asked.lock().unwrap().push(format!("page {url}"));
        let v = self.page.clone();
        Box::pin(async move { v.ok_or_else(|| anyhow::anyhow!("the site didn't answer")) })
    }
    fn listing(&self, url: String) -> BoxFuture<'_, anyhow::Result<Value>> {
        self.asked.lock().unwrap().push(format!("listing {url}"));
        let v = self.listing.clone();
        Box::pin(async move { v.ok_or_else(|| anyhow::anyhow!("no listing")) })
    }
    fn musicbrainz(
        &self,
        path: String,
        query: Vec<(String, String)>,
    ) -> BoxFuture<'_, anyhow::Result<Option<Value>>> {
        let q: Vec<String> = query.iter().map(|(k, v)| format!("{k}={v}")).collect();
        self.asked
            .lock()
            .unwrap()
            .push(format!("mb {path} {}", q.join("&")));
        let v = if path == "recording" {
            self.recordings.clone()
        } else {
            self.release.clone()
        };
        let busy = self.mb_busy;
        Box::pin(async move {
            anyhow::ensure!(!busy, "it answered 503");
            Ok(v)
        })
    }
    fn web_json(
        &self,
        url: String,
        query: Vec<(String, String)>,
    ) -> BoxFuture<'_, anyhow::Result<Option<Value>>> {
        let q: Vec<String> = query.iter().map(|(k, v)| format!("{k}={v}")).collect();
        self.asked
            .lock()
            .unwrap()
            .push(format!("web {url} {}", q.join("&")));
        let v = if url.ends_with("/search") {
            self.itunes.clone()
        } else if url.ends_with("/lookup") {
            self.itunes_album.clone()
        } else if url.ends_with("search/track") {
            self.deezer.clone()
        } else if url.contains("deezer.com/album/") {
            self.deezer_album.clone()
        } else {
            None
        };
        Box::pin(async move { Ok(v) })
    }
    fn picture(&self, url: String) -> BoxFuture<'_, Option<Vec<u8>>> {
        let found = self
            .pictures
            .iter()
            .find(|(u, _)| url.contains(u.as_str()))
            .map(|(_, b)| b.clone());
        Box::pin(async move { found })
    }
    fn ytmusic(&self, body: Value) -> BoxFuture<'_, anyhow::Result<Value>> {
        self.asked.lock().unwrap().push(format!(
            "ytm {}",
            body["query"].as_str().unwrap_or_default()
        ));
        let v = self.ytmusic.clone().unwrap_or(json!({}));
        Box::pin(async move { Ok(v) })
    }
    fn seen(&self, url: String) -> BoxFuture<'_, anyhow::Result<Seen>> {
        self.asked.lock().unwrap().push(format!("seen {url}"));
        let v = self.seen.lock().unwrap().clone();
        Box::pin(async move { v.ok_or_else(|| anyhow::anyhow!("no connection")) })
    }
    fn playable(&self, url: String) -> BoxFuture<'_, anyhow::Result<()>> {
        self.asked.lock().unwrap().push(format!("open {url}"));
        let v = self.closed.lock().unwrap().clone();
        Box::pin(async move {
            match v {
                Some(why) => Err(anyhow::anyhow!(why)),
                None => Ok(()),
            }
        })
    }
    fn exists(&self, _url: String) -> BoxFuture<'_, bool> {
        let ok = self.cover_exists;
        Box::pin(async move { ok })
    }
}

pub struct Setup {
    pub m: Metadata,
    pub db: Arc<Database>,
    pub _dir: tempfile::TempDir,
    pub dir: std::path::PathBuf,
}

pub fn setup(fake: Fake) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let m = Metadata::with_sources(db.clone(), Arc::new(fake)).unwrap();
    let path = dir.path().to_path_buf();
    Setup {
        m,
        db,
        _dir: dir,
        dir: path,
    }
}

pub fn add(db: &Database, t: NewTrack) -> i64 {
    tracks::insert_or_get(&db.conn(), &t).unwrap().0.id
}

pub fn streaming(db: &Database) -> i64 {
    add(
        db,
        NewTrack {
            source: "youtube".into(),
            source_id: Some("abcdefghijk".into()),
            source_url: Some("https://www.youtube.com/watch?v=abcdefghijk".into()),
            title: "i am impossible (Official Video)".into(),
            artist: Some("Lucy Bedroque".into()),
            duration: Some(142.5),
            ..Default::default()
        },
    )
}

/// A tiny valid WAV file: 2 s of silence.
pub fn write_wav(path: &Path) {
    let samples = 8000u32 * 2;
    let data_len = samples * 2;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&8000u32.to_le_bytes());
    b.extend_from_slice(&16000u32.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(b.len() + data_len as usize, 0);
    std::fs::write(path, b).unwrap();
}

pub fn tag_file(p: &Path, title: &str, artist: &str) {
    use lofty::config::WriteOptions;
    use lofty::prelude::*;
    use lofty::tag::{ItemKey, Tag, TagType};
    let mut tag = Tag::new(TagType::Id3v2);
    tag.insert_text(ItemKey::TrackTitle, title.into());
    tag.insert_text(ItemKey::TrackArtist, artist.into());
    tag.save_to_path(p, WriteOptions::default()).unwrap();
}

pub async fn call(
    m: &Metadata,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let req = Request::builder().method(method).uri(uri);
    let req = match body {
        Some(b) => req
            .header("content-type", "application/json")
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    };
    let res = m.router().oneshot(req.unwrap()).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

pub fn ticked(c: &Value) -> Vec<String> {
    c["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["tick"] == true)
        .map(|r| r["field"].as_str().unwrap().to_string())
        .collect()
}
