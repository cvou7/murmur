//! The translation models: which files, from where, and their fingerprints.
//! They're Mozilla's Firefox Translations models (MPL-2.0) from the Mozilla
//! translations project's public bucket, pinned so only these exact files are
//! ever used.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use fxtranslate::engine::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Language, ENGLISH};

pub const DEFAULT_BASE: &str =
    "https://storage.googleapis.com/moz-fx-translations-data--303e-prod-translations-data/models";

/// One file of a model, as downloaded (gzip).
#[derive(Debug, Clone, Deserialize)]
pub struct File {
    /// What it's saved as: `model`, and `vocab`, or `srcvocab` and `trgvocab`
    /// where the two differ.
    pub name: String,
    pub remote: String,
    /// Bytes to download.
    pub size: u64,
    pub sha256: String,
}

/// One of `from` and `into` is always English.
#[derive(Debug, Clone, Deserialize)]
pub struct Model {
    pub from: String,
    pub into: String,
    pub folder: String,
    pub files: Vec<File>,
}

impl Model {
    /// Bytes to download.
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// What it goes by here, in the API and in the folder it's kept in:
    /// `ja` into English, `en-ru` from it.
    pub fn id(&self) -> String {
        match self.into.as_str() {
            "en" => self.from.clone(),
            into => format!("{}-{into}", self.from),
        }
    }

    fn name(&self) -> String {
        let name = |code| super::language(code).map_or("", |l| l.name);
        format!("{} to {}", name(&self.from), name(&self.into))
    }
}

pub fn catalog() -> &'static [Model] {
    static CATALOG: LazyLock<Vec<Model>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("models.json")).expect("models.json is ours")
    });
    &CATALOG
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ModelInfo {
    pub id: String,
    /// `Japanese to English`.
    pub name: String,
    /// Bytes to download.
    pub size: u64,
    pub installed: bool,
    /// Bytes so far, while downloading.
    pub downloaded: Option<u64>,
    /// Why the last download failed.
    pub error: Option<String>,
}

#[derive(Default)]
struct State {
    downloaded: Option<u64>,
    error: Option<String>,
}

/// A model's id, and it, ready to use.
type Loaded = (String, Arc<Engine>);

/// The models on this PC: downloading, removing and loading them.
#[derive(Clone)]
pub struct Models {
    /// Where they're kept; `None` when there's nowhere to (tests).
    dir: Option<PathBuf>,
    base: String,
    states: Arc<Mutex<HashMap<String, State>>>,
    /// The last one used at the end.
    engines: Arc<Mutex<Vec<Loaded>>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn model(id: &str) -> Option<&'static Model> {
    catalog().iter().find(|m| m.id() == id)
}

/// The models it takes, in order: through English unless one side is.
pub fn route(from: Language, into: Language) -> Option<Vec<&'static Model>> {
    let direct = |a: Language, b: Language| {
        catalog()
            .iter()
            .find(|m| m.from == a.code && m.into == b.code)
    };
    if from == ENGLISH || into == ENGLISH {
        return Some(vec![direct(from, into)?]);
    }
    Some(vec![direct(from, ENGLISH)?, direct(ENGLISH, into)?])
}

/// Models kept loaded at once: a song takes two at most, and one that played
/// before is likely to need the same second one.
const LOADED: usize = 3;

impl Models {
    pub fn new(dir: Option<PathBuf>, base: &str) -> Models {
        Models {
            dir,
            base: base.trim_end_matches('/').to_string(),
            states: Default::default(),
            engines: Default::default(),
        }
    }

    fn folder(&self, m: &Model) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(m.id()))
    }

    pub fn installed(&self, m: &Model) -> bool {
        self.folder(m)
            .is_some_and(|d| m.files.iter().all(|f| d.join(&f.name).is_file()))
    }

    pub fn info(&self, m: &Model) -> ModelInfo {
        let states = lock(&self.states);
        let state = states.get(&m.id());
        ModelInfo {
            id: m.id(),
            name: m.name(),
            size: m.size(),
            installed: self.installed(m),
            downloaded: state.and_then(|s| s.downloaded),
            error: state.and_then(|s| s.error.clone()),
        }
    }

    pub fn all(&self) -> Vec<ModelInfo> {
        catalog().iter().map(|m| self.info(m)).collect()
    }

    /// Starts downloading a model in the background; asking again while it's
    /// downloading does nothing.
    pub fn download(&self, m: &'static Model) -> Result<()> {
        let folder = self.folder(m).context("nowhere to keep models")?;
        {
            let mut states = lock(&self.states);
            let state = states.entry(m.id()).or_default();
            if state.downloaded.is_some() || self.installed(m) {
                return Ok(());
            }
            *state = State {
                downloaded: Some(0),
                error: None,
            };
        }
        let me = self.clone();
        tokio::spawn(async move {
            let result = me.fetch(m, &folder).await;
            let mut states = lock(&me.states);
            let state = states.entry(m.id()).or_default();
            state.downloaded = None;
            if let Err(e) = result {
                tracing::warn!(model = m.id(), error = %format!("{e:#}"), "model download failed");
                state.error = Some(format!("{e:#}"));
            }
        });
        Ok(())
    }

    async fn fetch(&self, m: &'static Model, folder: &Path) -> Result<()> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .build()?;
        std::fs::create_dir_all(folder)?;
        let id = m.id();
        let mut done = 0;
        for f in &m.files {
            let url = format!("{}/{}/{}", self.base, m.folder, f.remote);
            let mut res = http
                .get(url)
                .send()
                .await
                .and_then(|r| r.error_for_status())
                .context("couldn't download the model")?;
            let mut packed = Vec::with_capacity(f.size as usize);
            while let Some(chunk) = res.chunk().await.context("the download broke off")? {
                packed.extend_from_slice(&chunk);
                if packed.len() as u64 > f.size {
                    break;
                }
                if let Some(s) = lock(&self.states).get_mut(&id) {
                    s.downloaded = Some(done + packed.len() as u64);
                }
            }
            done += f.size;
            let target = folder.join(&f.name);
            tokio::task::spawn_blocking(move || unpack(&packed, f, &target)).await??;
        }
        Ok(())
    }

    /// Deletes a downloaded model (Murmur's own files).
    pub fn remove(&self, m: &'static Model) -> Result<()> {
        let id = m.id();
        lock(&self.engines).retain(|(e, _)| *e != id);
        lock(&self.states).remove(&id);
        let Some(folder) = self.folder(m) else {
            return Ok(());
        };
        // `lex` was part of a model once.
        for name in m.files.iter().map(|f| f.name.as_str()).chain(["lex"]) {
            match std::fs::remove_file(folder.join(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        // Only if nothing else was put in it.
        let _ = std::fs::remove_dir(folder);
        Ok(())
    }

    /// The loaded model. Reads it from disk the first time: not for async threads.
    pub fn engine(&self, m: &'static Model) -> Result<Arc<Engine>> {
        let id = m.id();
        let mut engines = lock(&self.engines);
        if let Some(i) = engines.iter().position(|(e, _)| *e == id) {
            let used = engines.remove(i);
            let engine = used.1.clone();
            engines.push(used);
            return Ok(engine);
        }
        let folder = self.folder(m).context("nowhere to keep models")?;
        let read = |name: &str| std::fs::read(folder.join(name));
        let (from, into) = if m.files.iter().any(|f| f.name == "vocab") {
            let vocab = read("vocab")?;
            (vocab.clone(), vocab)
        } else {
            (read("srcvocab")?, read("trgvocab")?)
        };
        let engine = Engine::from_bytes(&read("model")?, &from, &into)
            .map_err(|e| anyhow::anyhow!("couldn't load the model: {e}"))?;
        let engine = Arc::new(engine);
        if engines.len() >= LOADED {
            engines.remove(0);
        }
        engines.push((id, engine.clone()));
        Ok(engine)
    }
}

/// Checks the downloaded file is exactly the pinned one, then unpacks it.
fn unpack(packed: &[u8], f: &File, target: &Path) -> Result<()> {
    let got: String = Sha256::digest(packed)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if got != f.sha256 {
        bail!("the downloaded model isn't the expected file");
    }
    let mut data = Vec::new();
    flate2::read::GzDecoder::new(packed).read_to_end(&mut data)?;
    // Whole or not at all.
    let part = target.with_extension("part");
    let mut to = std::fs::File::create(&part)?;
    to.write_all(&data)?;
    // On the disk before it takes the name, so a power cut can't leave junk
    // that counts as installed.
    to.sync_all()?;
    drop(to);
    std::fs::rename(&part, target)?;
    Ok(())
}
