//! The translation models: which files, from where, and their fingerprints.
//! They're Mozilla's Firefox Translations models (MPL-2.0) from the Mozilla
//! translations project's public bucket, pinned so only these exact files are
//! ever used.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use fxtranslate::engine::Engine;
use serde::Serialize;
use sha2::{Digest, Sha256};

pub const DEFAULT_BASE: &str =
    "https://storage.googleapis.com/moz-fx-translations-data--303e-prod-translations-data/models";

/// One file of a model, as downloaded (gzip).
#[derive(Debug, Clone, Copy)]
pub struct File {
    /// What it's saved as.
    pub name: &'static str,
    pub remote: &'static str,
    /// Bytes to download.
    pub size: u64,
    pub sha256: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct Model {
    /// The language it translates into English.
    pub lang: &'static str,
    pub folder: &'static str,
    pub files: [File; 3],
}

impl Model {
    /// Bytes to download.
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

pub const CATALOG: &[Model] = &[
    Model {
        lang: "ja",
        folder: "ja-en/cjk_retrain_base-memory_NLRJLD_pQFyrvgKtbie2nA/exported",
        files: [
            File {
                name: "lex",
                remote: "lex.50.50.jaen.s2t.bin.gz",
                size: 4819610,
                sha256: "438152f5ccd982edb43e88ef51305e3ae7c7b66ee5c20a8fa425e9f1822f9b9b",
            },
            File {
                name: "model",
                remote: "model.jaen.intgemm.alphas.bin.gz",
                size: 32577435,
                sha256: "ae56ffbb5556d8e4240b2f208a7c7a2449a4b627ac9d673981ed29eaadaab79d",
            },
            File {
                name: "vocab",
                remote: "vocab.jaen.spm.gz",
                size: 746616,
                sha256: "12d693f5055525d5cc1e133c8c1b8ed787c77b9bb797400d9a14382ac69c1236",
            },
        ],
    },
    Model {
        lang: "ru",
        folder: "ru-en/next26_RSpwfHrcSUC_rKTnhOEXzw/exported",
        files: [
            File {
                name: "lex",
                remote: "lex.50.50.ruen.s2t.bin.gz",
                size: 2139703,
                sha256: "012674431e3a248e5f647e88e254331eca37f661960ea82ceb93dab78850ccd8",
            },
            File {
                name: "model",
                remote: "model.ruen.intgemm.alphas.bin.gz",
                size: 22805722,
                sha256: "1dc70ffc7dce84d46ad13b8c1908c46f0dfbf4e2ed1daaffb8b8b04315e00aa3",
            },
            File {
                name: "vocab",
                remote: "vocab.ruen.spm.gz",
                size: 441622,
                sha256: "20f7d8032b12a7c1bba99784fca60ccf1d49e782f3cad8791e8cf0c2063b334c",
            },
        ],
    },
    Model {
        lang: "ko",
        folder: "ko-en/cjk_retrain_base-memory_QgYNtG3BTzKBFSV1wl06Pg/exported",
        files: [
            File {
                name: "lex",
                remote: "lex.50.50.koen.s2t.bin.gz",
                size: 4381854,
                sha256: "92d595d9e7cab334cf4560c4f66d0439bc4b9aeb644852f4eb280ccaf9aed587",
            },
            File {
                name: "model",
                remote: "model.koen.intgemm.alphas.bin.gz",
                size: 32152814,
                sha256: "1fa9af76c6a954fce14243d698c02edea38b74b1f3d149ca6a4d7f8f88ba1b92",
            },
            File {
                name: "vocab",
                remote: "vocab.koen.spm.gz",
                size: 706864,
                sha256: "3b17fba7f58bde82f4ebd7ea0f51fa96fc22c8c5c20a4e905e0498f6da0ca46c",
            },
        ],
    },
    Model {
        lang: "zh",
        folder: "zh-en/cjk_retrain_base-memory_cNY_yaJCStGwnTeXgW8A5w/exported",
        files: [
            File {
                name: "lex",
                remote: "lex.50.50.zhen.s2t.bin.gz",
                size: 4822158,
                sha256: "216b4f87e61c89741114fa36b3cf01fb1e3a32cf0eb97bf1cb2f992951e8691b",
            },
            File {
                name: "model",
                remote: "model.zhen.intgemm.alphas.bin.gz",
                size: 32726806,
                sha256: "c430e24baad44b8e4f725458e2454aec8a760faefbd0a4592c80f114b051f692",
            },
            File {
                name: "vocab",
                remote: "vocab.zhen.spm.gz",
                size: 738862,
                sha256: "244ac04cd4e2126852fc6f697b2aa1e04acad4492c5ec8b37453974f33f88183",
            },
        ],
    },
];

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ModelInfo {
    pub lang: &'static str,
    pub name: &'static str,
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

/// The models on this PC: downloading, removing and loading them.
#[derive(Clone)]
pub struct Models {
    /// Where they're kept; `None` when there's nowhere to (tests).
    dir: Option<PathBuf>,
    base: String,
    states: Arc<Mutex<HashMap<&'static str, State>>>,
    engines: Arc<Mutex<HashMap<&'static str, Arc<Engine>>>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn model(lang: &str) -> Option<&'static Model> {
    CATALOG.iter().find(|m| m.lang == lang)
}

fn language_name(lang: &str) -> &'static str {
    [
        super::JAPANESE,
        super::RUSSIAN,
        super::KOREAN,
        super::CHINESE,
    ]
    .iter()
    .find(|l| l.code == lang)
    .map_or("", |l| l.name)
}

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
        self.dir.as_ref().map(|d| d.join(m.lang))
    }

    pub fn installed(&self, m: &Model) -> bool {
        self.folder(m)
            .is_some_and(|d| m.files.iter().all(|f| d.join(f.name).is_file()))
    }

    pub fn info(&self, m: &Model) -> ModelInfo {
        let states = lock(&self.states);
        let state = states.get(m.lang);
        ModelInfo {
            lang: m.lang,
            name: language_name(m.lang),
            size: m.size(),
            installed: self.installed(m),
            downloaded: state.and_then(|s| s.downloaded),
            error: state.and_then(|s| s.error.clone()),
        }
    }

    pub fn all(&self) -> Vec<ModelInfo> {
        CATALOG.iter().map(|m| self.info(m)).collect()
    }

    /// Starts downloading a model in the background; asking again while it's
    /// downloading does nothing.
    pub fn download(&self, m: &'static Model) -> Result<()> {
        let folder = self.folder(m).context("nowhere to keep models")?;
        {
            let mut states = lock(&self.states);
            let state = states.entry(m.lang).or_default();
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
            let state = states.entry(m.lang).or_default();
            state.downloaded = None;
            if let Err(e) = result {
                tracing::warn!(lang = m.lang, error = %format!("{e:#}"), "model download failed");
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
                if let Some(s) = lock(&self.states).get_mut(m.lang) {
                    s.downloaded = Some(done + packed.len() as u64);
                }
            }
            done += f.size;
            let target = folder.join(f.name);
            tokio::task::spawn_blocking(move || unpack(&packed, f, &target)).await??;
        }
        Ok(())
    }

    /// Deletes a downloaded model (Murmur's own files).
    pub fn remove(&self, m: &'static Model) -> Result<()> {
        lock(&self.engines).remove(m.lang);
        lock(&self.states).remove(m.lang);
        let Some(folder) = self.folder(m) else {
            return Ok(());
        };
        for f in &m.files {
            match std::fs::remove_file(folder.join(f.name)) {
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
        let mut engines = lock(&self.engines);
        if let Some(e) = engines.get(m.lang) {
            return Ok(e.clone());
        }
        let folder = self.folder(m).context("nowhere to keep models")?;
        let read = |name: &str| std::fs::read(folder.join(name));
        let vocab = read("vocab")?;
        let engine = Engine::from_bytes(&read("model")?, &vocab, &vocab)
            .map_err(|e| anyhow::anyhow!("couldn't load the model: {e}"))?
            .with_shortlist_bytes(&read("lex")?);
        let engine = Arc::new(engine);
        engines.insert(m.lang, engine.clone());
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
