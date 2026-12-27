//! Where a stream's audio is: the address a page link plays from, read with
//! yt-dlp once and shared by everything that needs it.
//!
//! Finding the address is most of the wait when a stream starts. mpv could
//! find it by itself, but only once it's told to play, and playing, measuring
//! and naming one song would each ask the site again. So Murmur asks once and
//! keeps the answer until shortly before the address runs out. mpv gets the
//! address; its own yt-dlp hook stays as the way back when that won't open.
//!
//! Only a cleaned link ever reaches yt-dlp, with fixed options.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use futures_util::future::{BoxFuture, FutureExt, Shared};
use murmur_core::process::hide_window;
use murmur_core::source_url;
use murmur_core::tools::{Tool, Tools};
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};
use tokio::task::AbortHandle;

use crate::config::PlaybackConfig;
use crate::stream::{self, StreamInfo};

/// How long an address is kept when it doesn't say when it runs out.
const UNKNOWN_LIFE: Duration = Duration::from_secs(4 * 60);
/// An address isn't handed out this close to its end: a song has to be read
/// to its last second with it. Half its life, when that's less.
const MARGIN: Duration = Duration::from_secs(15 * 60);
/// Addresses kept at a time.
const KEPT: usize = 200;
const TIMEOUT: Duration = Duration::from_secs(60);
/// A yt-dlp waiting for the next link is let go after this long unused.
const SPARE_LIFE: Duration = Duration::from_secs(10 * 60);

/// The error of a lookup called off with [`Addresses::abandon`].
pub const ABANDONED: &str = "another song was picked";

#[derive(Debug)]
pub struct Found {
    pub info: StreamInfo,
    /// What mpv opens. `None`: only mpv's own hook can put it together.
    pub audio: Option<Audio>,
    /// yt-dlp's whole answer, for a later yt-dlp run to start from.
    pub json: Vec<u8>,
    until: Instant,
}

/// mpv options for one file, by name.
pub type MpvOptions = Vec<(&'static str, String)>;

#[derive(Debug, Clone, PartialEq)]
pub struct Audio {
    pub url: String,
    /// Per-file mpv options the address needs.
    pub options: MpvOptions,
}

type Answer = Result<Arc<Found>, Arc<str>>;

struct Running {
    number: u64,
    task: AbortHandle,
    answer: Shared<BoxFuture<'static, Answer>>,
}

#[derive(Default)]
struct Known {
    found: HashMap<String, Arc<Found>>,
    running: HashMap<String, Running>,
    started: u64,
}

/// A yt-dlp that has started up and waits for its link. Starting takes it up
/// to a second or more, which the next song then doesn't wait for.
struct Spare {
    child: Child,
    program: PathBuf,
    number: u64,
}

pub struct Addresses {
    tools: Arc<Tools>,
    cfg: PlaybackConfig,
    known: Mutex<Known>,
    spare: Mutex<(u64, Option<Spare>)>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Addresses {
    pub fn new(cfg: PlaybackConfig, tools: Arc<Tools>) -> Arc<Addresses> {
        Arc::new(Addresses {
            tools,
            cfg,
            known: Mutex::default(),
            spare: Mutex::default(),
        })
    }

    /// The address of a cleaned page link, when it's known already.
    pub fn ready(&self, url: &str) -> Option<Arc<Found>> {
        lock(&self.known)
            .found
            .get(url)
            .filter(|f| f.until > Instant::now())
            .cloned()
    }

    /// Finds the address of a cleaned page link. Everyone asking for the same
    /// link at the same time shares one yt-dlp run. A failure isn't kept.
    pub async fn get(self: &Arc<Self>, url: &str) -> Answer {
        if let Some(f) = self.ready(url) {
            return Ok(f);
        }
        let answer = {
            let mut known = lock(&self.known);
            match known.running.get(url) {
                Some(r) => r.answer.clone(),
                None => {
                    known.started += 1;
                    let number = known.started;
                    let this = self.clone();
                    let link = url.to_string();
                    let task = tokio::spawn(async move {
                        let answer = this.look_up(&link).await;
                        this.keep(&link, number, &answer);
                        answer
                    });
                    let abort = task.abort_handle();
                    let answer =
                        async move { task.await.unwrap_or_else(|_| Err(ABANDONED.into())) }
                            .boxed()
                            .shared();
                    known.running.insert(
                        url.to_string(),
                        Running {
                            number,
                            task: abort,
                            answer: answer.clone(),
                        },
                    );
                    answer
                }
            }
        };
        answer.await
    }

    /// Drops an address that turned out not to play.
    pub fn forget(&self, url: &str) {
        lock(&self.known).found.remove(url);
    }

    /// Calls off a lookup nobody waits for anymore; whoever still does gets
    /// [`ABANDONED`]. An address that's known already stays.
    pub fn abandon(&self, url: &str) {
        if let Some(r) = lock(&self.known).running.remove(url) {
            r.task.abort();
        }
    }

    fn keep(&self, url: &str, number: u64, answer: &Answer) {
        let mut known = lock(&self.known);
        if known.running.get(url).is_some_and(|r| r.number == number) {
            known.running.remove(url);
        }
        let Ok(found) = answer else { return };
        let now = Instant::now();
        known.found.retain(|_, f| f.until > now);
        if known.found.len() >= KEPT {
            let soonest = known.found.iter().min_by_key(|(_, f)| f.until);
            if let Some(u) = soonest.map(|(u, _)| u.clone()) {
                known.found.remove(&u);
            }
        }
        known.found.insert(url.to_string(), found.clone());
    }

    async fn look_up(self: &Arc<Self>, url: &str) -> Answer {
        let clean = source_url::clean(url).map_err(|e| e.to_string())?;
        let url = clean.url.as_str();
        let program = self
            .tools
            .find(Tool::YtDlp, Some(&self.cfg.yt_dlp))
            .map_err(Arc::<str>::from)?
            .path;
        let js = self
            .tools
            .js_runtime(self.cfg.node.as_deref())
            .ok()
            .map(|l| l.js_runtime_arg());
        let began = Instant::now();
        let mut answer = self.ask(&program, js.clone(), url, true).await;
        // Some videos (live ones) only come as the kinds left out at first.
        if answer
            .as_ref()
            .is_err_and(|e| lacks_formats(&format!("{e:#}")))
        {
            answer = self.ask(&program, js, url, false).await;
        }
        match answer {
            Ok(found) => {
                tracing::info!(url = %url, took = ?began.elapsed(), "found the stream's address");
                Ok(Arc::new(found))
            }
            Err(e) => {
                let why = format!("{e:#}");
                tracing::warn!(url = %url, "couldn't find the stream's address: {why}");
                self.tools.yt_dlp_failed(&program, &why);
                Err(why.into())
            }
        }
    }

    async fn ask(
        self: &Arc<Self>,
        program: &Path,
        js: Option<OsString>,
        url: &str,
        quick: bool,
    ) -> Result<Found> {
        let spare = if quick {
            self.take_spare(program)
        } else {
            None
        };
        let mut child = match spare {
            Some(c) => c,
            None => start(program, js.clone(), quick)?,
        };
        // Now, not after: this lookup may be called off for another song's.
        self.start_spare(program.to_path_buf(), js);
        let mut stdin = child.stdin.take().context("yt-dlp's input")?;
        // One that stopped early says why itself.
        let _ = stdin.write_all(format!("{url}\n").as_bytes()).await;
        drop(stdin);
        let out = tokio::time::timeout(TIMEOUT, child.wait_with_output())
            .await
            .context("yt-dlp took too long")?
            .context("running yt-dlp")?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            bail!(
                "{}",
                err.lines()
                    .rev()
                    .find(|l| l.contains("ERROR"))
                    .unwrap_or("yt-dlp failed")
                    .trim()
            );
        }
        read(out.stdout)
    }

    fn take_spare(&self, program: &Path) -> Option<Child> {
        let mut spare = lock(&self.spare).1.take()?;
        // Not one from before an update, or that ended meanwhile.
        (spare.program == program && matches!(spare.child.try_wait(), Ok(None)))
            .then_some(spare.child)
    }

    fn start_spare(self: &Arc<Self>, program: PathBuf, js: Option<OsString>) {
        let mut slot = lock(&self.spare);
        if slot.1.is_none() {
            let Ok(child) = start(&program, js, true) else {
                return;
            };
            slot.0 += 1;
            let number = slot.0;
            slot.1 = Some(Spare {
                child,
                program,
                number,
            });
            let this = Arc::downgrade(self);
            tokio::spawn(async move {
                tokio::time::sleep(SPARE_LIFE).await;
                if let Some(this) = this.upgrade() {
                    let mut slot = lock(&this.spare);
                    if slot.1.as_ref().is_some_and(|s| s.number == number) {
                        slot.1 = None;
                    }
                }
            });
        }
    }

    /// Lets the waiting yt-dlp go. Called when the server stops.
    pub fn close(&self) {
        lock(&self.spare).1 = None;
    }
}

/// `js_runtime` is yt-dlp's `--js-runtimes` value. The link itself comes on
/// standard input, so yt-dlp can be started before there is one.
pub fn args(js_runtime: Option<OsString>, quick: bool) -> Vec<OsString> {
    let mut a: Vec<OsString> = [
        "--ignore-config",
        "--no-playlist",
        "--no-colors",
        "--no-warnings",
        "--encoding",
        "utf-8",
        "--skip-download",
        "--dump-single-json",
        "--format",
        "bestaudio/best",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    if quick {
        // The best audio is a plain file; these lists are extra requests.
        a.push("--extractor-args".into());
        a.push("youtube:skip=hls,dash".into());
    }
    if let Some(js) = js_runtime {
        a.push("--js-runtimes".into());
        a.push(js);
    }
    a.push("--batch-file".into());
    a.push("-".into());
    a
}

fn start(program: &Path, js: Option<OsString>, quick: bool) -> Result<Child> {
    let mut cmd = Command::new(program);
    cmd.args(args(js, quick))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    hide_window(&mut cmd);
    cmd.spawn().context("starting yt-dlp")
}

fn lacks_formats(error: &str) -> bool {
    error.contains("Requested format is not available") || error.contains("No video formats found")
}

fn read(json: Vec<u8>) -> Result<Found> {
    let v: Value = serde_json::from_slice(&json).context("reading yt-dlp's answer")?;
    let audio = audio(&v);
    let life = audio
        .as_ref()
        .and_then(|a| expires(&a.url))
        .map_or(UNKNOWN_LIFE, |at| {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            let left = Duration::from_secs(at).saturating_sub(now);
            left - MARGIN.min(left / 2)
        });
    Ok(Found {
        info: stream::parse(&v),
        audio,
        json,
        until: Instant::now() + life.min(Duration::from_secs(24 * 3600)),
    })
}

/// The address and what mpv needs to open it, as mpv's own hook would set it
/// up. `None` for what only the hook handles: pieces to join, cookies, and
/// anything that isn't plain http.
fn audio(v: &Value) -> Option<Audio> {
    let requested = v
        .get("requested_downloads")
        .and_then(Value::as_array)
        .and_then(|d| d.first());
    let field = |k: &str| requested.and_then(|r| r.get(k)).or_else(|| v.get(k));
    let text = |k: &str| field(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    let url = text("url").filter(|u| u.starts_with("https://") || u.starts_with("http://"))?;
    let plain = matches!(
        text("protocol"),
        None | Some("https" | "http" | "m3u8" | "m3u8_native")
    );
    if !plain || text("cookies").is_some() || v.get("requested_formats").is_some() {
        return None;
    }
    let mut options = Vec::new();
    let header = |k: &str| {
        field("http_headers")
            .and_then(|h| h.get(k))
            .and_then(Value::as_str)
    };
    if header("Cookie").is_some() {
        return None;
    }
    if let Some(agent) = header("User-Agent") {
        options.push(("user-agent", agent.to_string()));
    }
    // mpv takes a list here, and a comma would split it.
    if let Some(from) = header("Referer").filter(|r| !r.contains(',')) {
        options.push(("http-header-fields", format!("Referer: {from}")));
    }
    // The site slows down a file asked for in one go.
    if let Some(size) = field("downloader_options")
        .and_then(|o| o.get("http_chunk_size"))
        .and_then(Value::as_u64)
    {
        options.push(("stream-lavf-o", format!("request_size={size}")));
    }
    Some(Audio {
        url: url.to_string(),
        options,
    })
}

/// When an address runs out, in seconds since 1970, when it says so.
fn expires(url: &str) -> Option<u64> {
    let query = url.split_once('?')?.1;
    query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| k.eq_ignore_ascii_case("expire") || k.eq_ignore_ascii_case("expires"))
        .and_then(|(_, v)| v.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(unix)]
    const GOOD: &str = "https://www.youtube.com/watch?v=good0000001";
    #[cfg(unix)]
    const BAD: &str = "https://www.youtube.com/watch?v=bad00000001";

    fn in_an_hour() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 3600
    }

    #[test]
    fn an_address_comes_with_what_the_site_wants() {
        let v = json!({
            "url": "https://a.example/x?expire=1798153763&id=1",
            "protocol": "https",
            "http_headers": { "User-Agent": "Agent (X, like Y)", "Accept": "*/*" },
            "requested_downloads": [{
                "url": "https://a.example/x?expire=1798153763&id=1",
                "protocol": "https",
                "http_headers": { "User-Agent": "Agent (X, like Y)" },
                "downloader_options": { "http_chunk_size": 10485760 },
            }],
        });
        let a = audio(&v).unwrap();
        assert_eq!(expires(&a.url), Some(1798153763));
        assert_eq!(
            a.options,
            [
                ("user-agent", "Agent (X, like Y)".to_string()),
                ("stream-lavf-o", "request_size=10485760".to_string()),
            ]
        );
    }

    #[test]
    fn what_only_mpvs_hook_can_open_is_left_to_it() {
        for v in [
            json!({ "url": "file:///etc/passwd" }),
            json!({ "url": "edl://x" }),
            json!({ "url": "https://a.example/x", "protocol": "http_dash_segments" }),
            json!({ "url": "https://a.example/x", "cookies": "a=b" }),
            json!({ "title": "no address" }),
        ] {
            assert_eq!(audio(&v), None, "{v}");
        }
    }

    #[test]
    fn an_address_about_to_run_out_is_not_kept() {
        let with = |at: u64| {
            read(
                json!({ "url": format!("https://a.example/x?expire={at}") })
                    .to_string()
                    .into_bytes(),
            )
            .unwrap()
        };
        let now = Instant::now();
        assert!(with(in_an_hour()).until > now + Duration::from_secs(40 * 60));
        assert!(with(in_an_hour() - 3500).until < now + Duration::from_secs(60));
        // One that has run out already doesn't trip anything either.
        assert!(with(5).until <= Instant::now());
    }

    #[test]
    fn the_link_never_is_an_argument() {
        let a = args(Some("deno:/x".into()), true);
        let n = a.len();
        assert_eq!(a[0], "--ignore-config");
        assert_eq!(a[n - 2..], ["--batch-file", "-"]);
    }

    /// A yt-dlp stand-in that takes `secs` and notes every link it's asked.
    #[cfg(unix)]
    fn stand_in(dir: &Path, secs: f64) -> Arc<Addresses> {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join("yt-dlp");
        let text = format!(
            "#!/bin/sh\nread link || exit 2\necho \"$link\" >> '{}'\nsleep {secs}\n\
             case \"$link\" in *v=bad*) echo 'ERROR: no' >&2; exit 1 ;; esac\n\
             echo '{{\"url\":\"https://a.example/x?expire={}\",\"title\":\"T\"}}'\n",
            dir.join("asked").display(),
            in_an_hour(),
        );
        std::fs::write(&script, text).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cfg = PlaybackConfig {
            yt_dlp: script.display().to_string(),
            ..Default::default()
        };
        Addresses::new(cfg, Tools::path_only())
    }

    #[cfg(unix)]
    fn asked(dir: &Path) -> Vec<String> {
        let text = std::fs::read_to_string(dir.join("asked")).unwrap_or_default();
        text.lines().map(str::to_string).collect()
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn one_run_answers_everyone_and_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let a = stand_in(dir.path(), 0.2);
        let (x, y) = tokio::join!(a.get(GOOD), a.get(GOOD));
        assert_eq!(x.unwrap().info.title.as_deref(), Some("T"));
        assert!(y.is_ok() && a.ready(GOOD).is_some());
        a.get(GOOD).await.unwrap();
        assert_eq!(asked(dir.path()), [GOOD]);
        a.forget(GOOD);
        a.get(GOOD).await.unwrap();
        assert_eq!(asked(dir.path()).len(), 2);
        // A failure is told to everyone and asked again the next time.
        assert_eq!(&*a.get(BAD).await.unwrap_err(), "ERROR: no");
        assert!(a.get(BAD).await.is_err());
        assert_eq!(asked(dir.path()).len(), 4);
        // Nothing but a supported site's link gets that far.
        for bad in [
            "https://example.com/song.mp3",
            "--exec=calc",
            "https://soundcloud.com/a/b\nx",
        ] {
            let _ = a.get(bad).await;
        }
        assert!(asked(dir.path())[4..]
            .iter()
            .all(|l| l.starts_with("https://soundcloud.com/a/b")));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_lookup_nobody_wants_is_called_off() {
        let dir = tempfile::tempdir().unwrap();
        let a = stand_in(dir.path(), 30.0);
        let waiting = tokio::spawn({
            let a = a.clone();
            async move { a.get(GOOD).await }
        });
        while asked(dir.path()).is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        a.abandon(GOOD);
        assert_eq!(&*waiting.await.unwrap().unwrap_err(), ABANDONED);
        assert!(lock(&a.known).running.is_empty());
    }
}
