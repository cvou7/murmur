//! What auto-timing needs on this PC: which files, from where, and their
//! fingerprints. Only these exact files are ever used; they're downloaded when
//! the user asks, into Murmur's data folder.
//!
//! - ONNX Runtime (Microsoft, MIT), from its official Python package.
//! - UVR-MDX-NET Voc FT (Ultimate Vocal Remover, MIT with credit), which
//!   takes the singing out of a song.
//! - One model that hears the words, by the lyrics' language:
//!   - Japanese: a HuBERT sound recogniser (rinna and prj-beatrice,
//!     Apache-2.0), in a small ONNX build.
//!   - Russian: GigaAM v3 (Salute, MIT).
//!   - Anything else: Omnilingual ASR 300M CTC (Meta, Apache-2.0).
//!
//! Only what a song's language needs is downloaded.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::align::Hearing;

#[derive(Debug, Clone, Copy)]
pub enum Kind {
    /// Saved as it comes.
    Plain,
    /// Some files out of a zip.
    Zip(&'static [(&'static str, &'static str)]),
    /// Some files out of a .tar.bz2.
    TarBz2(&'static [(&'static str, &'static str)]),
}

/// One download.
#[derive(Debug, Clone, Copy)]
pub struct Download {
    pub url: &'static str,
    /// Bytes to download.
    pub size: u64,
    pub sha256: &'static str,
    /// The name a plain file is saved as.
    pub name: &'static str,
    pub kind: Kind,
    /// Which listening model this is; `None` for what every song needs.
    pub hears: Option<Hearing>,
}

impl Download {
    /// The files it leaves in the folder.
    fn leaves(&self) -> Vec<&'static str> {
        match self.kind {
            Kind::Plain => vec![self.name],
            Kind::Zip(files) | Kind::TarBz2(files) => files.iter().map(|f| f.1).collect(),
        }
    }
}

pub const VOICE: &str = "voice.onnx";
pub const HEARING: &str = "hearing.onnx";
pub const LETTERS: &str = "letters.txt";
pub const JAPANESE: &str = "japanese.onnx";
pub const RUSSIAN: &str = "russian.onnx";
/// Left behind when something couldn't be deleted yet.
const LEFTOVER: &str = "remove.pending";

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod runtime {
    use super::{Download, Kind};
    pub const LIBRARY: &str = "onnxruntime.dll";
    pub const DOWNLOAD: Option<Download> = Some(Download {
        url: "https://files.pythonhosted.org/packages/ee/62/9d725326f933bf8323e309956a17e52d33fb59d35bb5dda1886f94352938/onnxruntime-1.24.2-cp312-cp312-win_amd64.whl",
        size: 12506161,
        sha256: "ebcee9276420a65e5fa08b05f18379c2271b5992617e5bdc0d0d6c5ea395c1a1",
        name: "",
        hears: None,
        kind: Kind::Zip(&[
            ("onnxruntime/capi/onnxruntime.dll", LIBRARY),
            (
                "onnxruntime/capi/onnxruntime_providers_shared.dll",
                "onnxruntime_providers_shared.dll",
            ),
        ]),
    });
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod runtime {
    use super::{Download, Kind};
    pub const LIBRARY: &str = "libonnxruntime.so";
    pub const DOWNLOAD: Option<Download> = Some(Download {
        url: "https://files.pythonhosted.org/packages/35/af/ad86cfbfd65d5a86204b3a30893e92c0cf3f1a56280efc5a12e69d81f52d/onnxruntime-1.24.2-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",
        size: 17106547,
        sha256: "09aa6f8d766b4afc3cfba68dd10be39586b49f9462fbd1386c5d5644239461ca",
        name: "",
        hears: None,
        kind: Kind::Zip(&[("onnxruntime/capi/libonnxruntime.so.1.24.2", LIBRARY)]),
    });
}

#[cfg(not(all(
    any(target_os = "windows", target_os = "linux"),
    target_arch = "x86_64"
)))]
mod runtime {
    use super::Download;
    pub const LIBRARY: &str = "onnxruntime";
    pub const DOWNLOAD: Option<Download> = None;
}

pub use runtime::LIBRARY;

const MODELS: [Download; 4] = [
    Download {
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/source-separation-models/UVR-MDX-NET-Voc_FT.onnx",
        size: 66762795,
        sha256: "e411182ce2c53541fefdcc99a8f46f2fe03978eb22038b9497c1d9d95a00fad4",
        name: VOICE,
        kind: Kind::Plain,
        hears: None,
    },
    Download {
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-int8-2025-11-12.tar.bz2",
        size: 292571207,
        sha256: "cdcd0559c7c73efed54209a926e321afc914d046c5fdbf3665f00dc78180e5ed",
        name: "",
        hears: Some(Hearing::General),
        kind: Kind::TarBz2(&[
            (
                "sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-int8-2025-11-12/model.int8.onnx",
                HEARING,
            ),
            (
                "sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-int8-2025-11-12/tokens.txt",
                LETTERS,
            ),
        ]),
    },
    Download {
        url: "https://huggingface.co/air-air/japanese-hubert-base-phoneme-ctc-v4-ONNX/resolve/a36617c5fbf7cfde02caa067716961c03cf4d87e/onnx/model_q4.onnx",
        size: 63010793,
        sha256: "0151f5bd899a86aab0d34c06dba74689e60a95e6dce0a6642b6c005b74aef630",
        name: JAPANESE,
        kind: Kind::Plain,
        hears: Some(Hearing::Japanese),
    },
    Download {
        url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-ctc-giga-am-v3-russian-2025-12-16/resolve/32a4c7cc81809bd132e2d935ab99e9e6ab47fbec/model.int8.onnx",
        size: 224721476,
        sha256: "f86ebfa0429ced91be6054fc344827e9c6c2572f3c318416cd974b06f66437ec",
        name: RUSSIAN,
        kind: Kind::Plain,
        hears: Some(Hearing::Russian),
    },
];

/// Everything to download on this kind of PC; empty where it can't run.
pub fn catalog() -> Vec<Download> {
    match runtime::DOWNLOAD {
        Some(r) => std::iter::once(r).chain(MODELS).collect(),
        None => Vec::new(),
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FilesInfo {
    /// Whether this kind of PC can do it at all.
    pub supported: bool,
    /// Bytes still to download for what was asked about.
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
    /// Bytes this download is fetching in all.
    total: u64,
    error: Option<String>,
}

/// The files on this PC: downloading and removing them.
#[derive(Clone)]
pub struct Files {
    /// Where they're kept; `None` when there's nowhere to (tests).
    dir: Option<PathBuf>,
    downloads: Arc<Vec<Download>>,
    state: Arc<Mutex<State>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Files {
    pub fn new(dir: Option<PathBuf>, downloads: Vec<Download>) -> Files {
        let files = Files {
            dir,
            downloads: Arc::new(downloads),
            state: Default::default(),
        };
        // Finish a removal that a loaded library held up last time.
        if files.path(LEFTOVER).is_some_and(|p| p.is_file()) {
            if let Err(e) = files.remove() {
                tracing::warn!(error = %e, "couldn't remove the auto-timing files");
            }
        }
        files
    }

    /// Where a file is, once installed.
    pub fn path(&self, name: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(name))
    }

    fn has(&self, d: &Download) -> bool {
        d.leaves()
            .iter()
            .all(|n| self.path(n).is_some_and(|p| p.is_file()))
    }

    /// The downloads a song heard this way needs.
    fn needed(&self, hearing: Hearing) -> impl Iterator<Item = &Download> {
        self.downloads
            .iter()
            .filter(move |d| d.hears.is_none_or(|h| h == hearing))
    }

    /// Whether everything is here for a song heard this way.
    pub fn installed(&self, hearing: Hearing) -> bool {
        self.needed(hearing).next().is_some() && self.needed(hearing).all(|d| self.has(d))
    }

    /// What a song heard this way needs; with `None`, what's on this PC.
    pub fn info(&self, hearing: Option<Hearing>) -> FilesInfo {
        let state = lock(&self.state);
        let size = |d: &Download| d.size;
        let (size, installed) = match hearing {
            Some(h) => (
                self.needed(h).filter(|d| !self.has(d)).map(size).sum(),
                self.installed(h),
            ),
            None => {
                let here = self.downloads.iter().filter(|d| self.has(d));
                (here.clone().map(size).sum(), here.count() > 0)
            }
        };
        FilesInfo {
            supported: !self.downloads.is_empty(),
            size: if state.downloaded.is_some() {
                state.total
            } else {
                size
            },
            installed,
            downloaded: state.downloaded,
            error: state.error.clone(),
        }
    }

    /// Starts downloading what's missing for a song heard this way, in the
    /// background; asking while something is downloading does nothing.
    pub fn download(&self, hearing: Hearing) -> Result<()> {
        let dir = self.dir.clone().context("nowhere to keep the files")?;
        let missing: Vec<Download> = self
            .needed(hearing)
            .filter(|d| !self.has(d))
            .copied()
            .collect();
        {
            let mut state = lock(&self.state);
            if state.downloaded.is_some() || missing.is_empty() {
                return Ok(());
            }
            *state = State {
                downloaded: Some(0),
                total: missing.iter().map(|d| d.size).sum(),
                error: None,
            };
        }
        let me = self.clone();
        tokio::spawn(async move {
            let result = me.fetch(&dir, &missing).await;
            let mut state = lock(&me.state);
            state.downloaded = None;
            if let Err(e) = result {
                tracing::warn!(error = %format!("{e:#}"), "auto-timing download failed");
                state.error = Some(format!("{e:#}"));
            }
        });
        Ok(())
    }

    async fn fetch(&self, dir: &Path, missing: &[Download]) -> Result<()> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .build()?;
        std::fs::create_dir_all(dir)?;
        // Asked for again, so nothing is to be removed at the next start.
        let _ = std::fs::remove_file(dir.join(LEFTOVER));
        let part = dir.join("download.part");
        let mut done = 0;
        for d in missing {
            if !self.has(d) {
                let mut res = http
                    .get(d.url)
                    .send()
                    .await
                    .and_then(|r| r.error_for_status())
                    .context("couldn't download the files")?;
                // To disk as it comes: the big one is hundreds of megabytes.
                let mut to = std::fs::File::create(&part)?;
                let mut hash = Sha256::new();
                let mut got = 0;
                while let Some(chunk) = res.chunk().await.context("the download broke off")? {
                    got += chunk.len() as u64;
                    if got > d.size {
                        break;
                    }
                    hash.update(&chunk);
                    to.write_all(&chunk)?;
                    lock(&self.state).downloaded = Some(done + got);
                }
                // On the disk before anything is renamed to a real name.
                to.sync_all()?;
                drop(to);
                let hex: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
                if got != d.size || hex != d.sha256 {
                    let _ = std::fs::remove_file(&part);
                    bail!("a downloaded file isn't the expected one");
                }
                let (d, dir, part) = (*d, dir.to_path_buf(), part.clone());
                tokio::task::spawn_blocking(move || place(&d, &part, &dir)).await??;
            }
            done += d.size;
        }
        let _ = std::fs::remove_file(&part);
        Ok(())
    }

    /// Deletes them (Murmur's own files), as many as it can. A library this
    /// run has loaded can't be deleted on Windows: it goes at the next start.
    pub fn remove(&self) -> Result<()> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        *lock(&self.state) = State::default();
        let names = self.downloads.iter().flat_map(|d| d.leaves());
        let mut stuck = Vec::new();
        for name in names.chain(["download.part", LEFTOVER]) {
            match std::fs::remove_file(dir.join(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => stuck.push((name, e)),
                _ => {}
            }
        }
        if stuck.is_empty() {
            // Only if nothing else was put in it.
            let _ = std::fs::remove_dir(dir);
            return Ok(());
        }
        std::fs::write(dir.join(LEFTOVER), "")?;
        match stuck
            .into_iter()
            .find(|(name, _)| !name.starts_with("onnxruntime") && !name.starts_with("libonnx"))
        {
            Some((name, e)) => Err(e).with_context(|| format!("couldn't delete {name}")),
            None => Ok(()),
        }
    }
}

/// Puts a checked download's files in place, each whole or not at all. Only
/// the names listed here are ever written, whatever the archive holds.
fn place(d: &Download, part: &Path, dir: &Path) -> Result<()> {
    let save = |from: &mut dyn Read, name: &str| -> Result<()> {
        let half = dir.join(format!("{name}.half"));
        let mut to = std::fs::File::create(&half)?;
        std::io::copy(from, &mut to)?;
        // A power cut mustn't leave junk under the real name.
        to.sync_all()?;
        drop(to);
        let target = dir.join(name);
        if let Err(e) = std::fs::rename(&half, &target) {
            // Windows won't replace a library that's loaded. The same bytes
            // already there will do.
            if std::fs::read(&target).ok() != Some(std::fs::read(&half)?) {
                return Err(e.into());
            }
            std::fs::remove_file(&half)?;
        }
        Ok(())
    };
    match d.kind {
        Kind::Plain => std::fs::rename(part, dir.join(d.name))?,
        Kind::Zip(files) => {
            let mut zip = zip::ZipArchive::new(std::fs::File::open(part)?)?;
            for (inside, name) in files {
                save(&mut zip.by_name(inside)?, name)?;
            }
        }
        Kind::TarBz2(files) => {
            let mut tar =
                tar::Archive::new(bzip2::read::BzDecoder::new(std::fs::File::open(part)?));
            let mut left = files.len();
            for entry in tar.entries()? {
                let mut entry = entry?;
                let path = entry.path()?.into_owned();
                if let Some((_, name)) = files.iter().find(|f| Path::new(f.0) == path) {
                    save(&mut entry, name)?;
                    left -= 1;
                }
            }
            if left > 0 {
                bail!("the download is missing files");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_named_files_come_out_of_an_archive() {
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("download.part");
        let mut tar = tar::Builder::new(bzip2::write::BzEncoder::new(
            std::fs::File::create(&part).unwrap(),
            bzip2::Compression::fast(),
        ));
        for name in ["pack/wanted.txt", "pack/extra.txt"] {
            let mut head = tar::Header::new_gnu();
            head.set_size(2);
            head.set_mode(0o644);
            tar.append_data(&mut head, name, &b"hi"[..]).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
        let d = Download {
            url: "",
            size: 0,
            sha256: "",
            name: "",
            hears: None,
            kind: Kind::TarBz2(&[("pack/wanted.txt", "kept.txt")]),
        };
        place(&d, &part, dir.path()).unwrap();
        assert_eq!(std::fs::read(dir.path().join("kept.txt")).unwrap(), b"hi");
        assert!(!dir.path().join("pack").exists());
        let missing = Download {
            kind: Kind::TarBz2(&[("pack/other.txt", "other.txt")]),
            ..d
        };
        assert!(place(&missing, &part, dir.path()).is_err());
    }

    #[test]
    fn each_language_asks_only_for_its_own_model() {
        let dir = tempfile::tempdir().unwrap();
        let files = Files::new(Some(dir.path().to_path_buf()), MODELS.to_vec());
        let voice = MODELS[0].size;
        let size = |h| files.info(Some(h)).size;
        assert_eq!(size(Hearing::Japanese), voice + MODELS[2].size);
        assert_eq!(size(Hearing::Russian), voice + MODELS[3].size);
        std::fs::write(dir.path().join(VOICE), "x").unwrap();
        std::fs::write(dir.path().join(JAPANESE), "x").unwrap();
        assert!(files.installed(Hearing::Japanese));
        assert!(!files.installed(Hearing::Russian));
        assert_eq!(size(Hearing::Russian), MODELS[3].size);
        // What Settings offers to remove.
        assert!(files.info(None).installed);
    }

    #[test]
    fn removing_takes_only_its_own_files() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("auto-timing");
        std::fs::create_dir(&folder).unwrap();
        for name in [VOICE, "mine.txt"] {
            std::fs::write(folder.join(name), "x").unwrap();
        }
        let files = Files::new(Some(folder.clone()), vec![MODELS[0]]);
        assert!(files.installed(Hearing::General));
        files.remove().unwrap();
        assert!(!files.installed(Hearing::General));
        assert!(folder.join("mine.txt").exists());
    }

    #[test]
    fn one_stuck_file_does_not_keep_the_others_and_goes_later() {
        let dir = tempfile::tempdir().unwrap();
        // A folder under a file's name: deleting it as a file fails.
        let stuck = dir.path().join(VOICE);
        std::fs::create_dir(&stuck).unwrap();
        std::fs::write(dir.path().join(HEARING), "x").unwrap();
        let downloads = vec![MODELS[0], MODELS[1]];
        let files = Files::new(Some(dir.path().to_path_buf()), downloads.clone());
        assert!(files.remove().is_err());
        assert!(!dir.path().join(HEARING).exists());
        assert!(dir.path().join(LEFTOVER).exists());
        // Free by the next start.
        std::fs::remove_dir(&stuck).unwrap();
        std::fs::write(&stuck, "x").unwrap();
        Files::new(Some(dir.path().to_path_buf()), downloads);
        assert!(!stuck.exists());
        assert!(!dir.path().join(LEFTOVER).exists());
    }
}
