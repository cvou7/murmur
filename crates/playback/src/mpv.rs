//! One mpv process, driven over its JSON IPC.
//!
//! Why JSON IPC and not libmpv: mpv stays an external tool like yt-dlp and
//! ffmpeg (installed and updated on its own, found on PATH or in the config),
//! nothing has to be linked at build time, and a crash in a decoder takes
//! down mpv, not the backend. The cost is a socket (a named pipe on Windows)
//! and JSON messages, which is nothing at the rate a player needs.
//!
//! Every argument mpv gets is defined here. Requests never add arguments,
//! options or commands of their own: the engine only sends the fixed commands
//! below with a file path from the database or a cleaned stream link.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use murmur_core::process::hide_window;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot};

/// Properties the engine follows. mpv sends a change event for each.
pub const OBSERVED: &[&str] = &[
    "time-pos",
    "duration",
    "pause",
    "paused-for-cache",
    // False only while sound is really coming out.
    "core-idle",
    "media-title",
];

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    StartFile {
        entry_id: i64,
    },
    /// The file is open and decoding has started.
    FileLoaded,
    EndFile {
        entry_id: i64,
        /// `eof`, `stop`, `quit`, `error` or `redirect`.
        reason: String,
        error: Option<String>,
    },
    Property {
        name: String,
        value: Value,
    },
    /// mpv exited or its connection closed.
    Gone,
}

/// How mpv is started. Built by the engine from the config.
#[derive(Debug, Clone, Default)]
pub struct Launch {
    pub program: PathBuf,
    pub yt_dlp: Option<PathBuf>,
    /// yt-dlp's `--js-runtimes` value, such as `deno:C:\...\deno.exe`.
    pub js_runtime: Option<OsString>,
    pub normalize: bool,
    pub volume: f64,
    pub muted: bool,
    pub audio_output: Option<String>,
    /// mpv 0.40+ adds its own Windows media overlay entry; Murmur has its own.
    pub disable_media_controls: bool,
}

impl Launch {
    pub fn args(&self, ipc: &str) -> Vec<OsString> {
        let mut a: Vec<OsString> = [
            // Nothing from the user's own mpv setup (config, scripts, key
            // bindings) changes how Murmur plays.
            "--no-config",
            "--load-scripts=no",
            "--input-default-bindings=no",
            "--input-terminal=no",
            "--no-terminal",
            "--idle=yes",
            "--force-window=no",
            "--video=no",
            "--audio-display=no",
            "--osc=no",
            // Gapless between local files: the next file is opened early and
            // joined to the current one without a pause.
            "--gapless-audio=yes",
            "--prefetch-playlist=yes",
            "--keep-open=no",
            "--volume-max=100",
            // A smaller output buffer than mpv's 0.2 s, so pause and play
            // take effect sooner. The download cache is separate.
            "--audio-buffer=0.1",
            // Streams: mpv's ytdl hook opens YouTube and SoundCloud pages with
            // yt-dlp. Audio only.
            "--ytdl=yes",
            "--ytdl-format=bestaudio/best",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        let mut opt = |name: &str, value: &dyn AsRef<std::ffi::OsStr>| {
            let mut s = OsString::from(format!("--{name}="));
            s.push(value);
            a.push(s);
        };
        opt("input-ipc-server", &ipc);
        opt("volume", &format!("{:.0}", self.volume.clamp(0.0, 100.0)));
        opt("mute", &if self.muted { "yes" } else { "no" });
        // ReplayGain tags when present. Files without them get a per-file
        // `replaygain-fallback` from Murmur's own loudness measurement.
        opt("replaygain", &if self.normalize { "track" } else { "no" });
        opt("replaygain-clip", &"no");
        if let Some(ao) = &self.audio_output {
            opt("ao", ao);
        }
        if let Some(y) = &self.yt_dlp {
            let mut s = OsString::from("ytdl_hook-ytdl_path=");
            s.push(y);
            opt("script-opts-append", &s);
        }
        // Addresses Murmur found itself: when one won't open, asking yt-dlp
        // about the address (not the page) can only fail, slowly.
        opt(
            "script-opts-append",
            &"ytdl_hook-exclude=googlevideo%.com|sndcdn%.com|soundcloud%.cloud",
        );
        // yt-dlp ignores the user's yt-dlp config (the old script's FLAC
        // conversion and cookies), as downloads do.
        opt("ytdl-raw-options-append", &"ignore-config=");
        opt("ytdl-raw-options-append", &"no-playlist=");
        if let Some(js) = &self.js_runtime {
            let mut s = OsString::from("js-runtimes=");
            s.push(js);
            opt("ytdl-raw-options-append", &s);
        }
        if self.disable_media_controls {
            opt("media-controls", &"no");
        }
        a
    }
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

pub struct Mpv {
    writer: mpsc::UnboundedSender<String>,
    pending: Pending,
    next_id: AtomicU64,
    child: Mutex<Option<Child>>,
}

static IPC_COUNTER: AtomicU64 = AtomicU64::new(0);

fn ipc_path() -> String {
    let n = IPC_COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = format!("murmur-mpv-{}-{n}", std::process::id());
    if cfg!(windows) {
        format!(r"\\.\pipe\{name}")
    } else {
        std::env::temp_dir()
            .join(format!("{name}.sock"))
            .display()
            .to_string()
    }
}

impl Mpv {
    /// Starts mpv and connects to it. Events arrive on `events`, tagged with
    /// `generation` so events from an earlier mpv can be told apart, until
    /// [`Event::Gone`].
    pub async fn start(
        launch: &Launch,
        events: mpsc::UnboundedSender<(u64, Event)>,
        generation: u64,
    ) -> Result<Mpv> {
        let ipc = ipc_path();
        let mut cmd = Command::new(&launch.program);
        cmd.args(launch.args(&ipc))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        hide_window(&mut cmd);
        let mut child = cmd
            .spawn()
            .with_context(|| format!("starting mpv ({})", launch.program.display()))?;

        let connected = connect(&ipc, &mut child).await;
        // The socket's name has done its job once we're connected, and mpv
        // leaves the file behind when it's killed. Pipes on Windows aren't
        // files.
        if cfg!(unix) {
            let _ = std::fs::remove_file(&ipc);
        }
        let stream = match connected {
            Ok(s) => s,
            Err(e) => {
                let _ = child.kill().await;
                return Err(e);
            }
        };
        let (read, write) = tokio::io::split(stream);
        let pending: Pending = Arc::default();
        let (writer, rx) = mpsc::unbounded_channel();
        tokio::spawn(write_loop(write, rx));
        tokio::spawn(read_loop(read, pending.clone(), events, generation));

        let mpv = Mpv {
            writer,
            pending,
            next_id: AtomicU64::new(1),
            child: Mutex::new(Some(child)),
        };
        for (i, name) in OBSERVED.iter().enumerate() {
            mpv.command(json!(["observe_property", i + 1, name]))
                .await?;
        }
        Ok(mpv)
    }

    /// Sends a command (an array, or an object with named arguments) and
    /// waits for mpv's answer.
    pub async fn command(&self, command: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, tx);
        let line = json!({ "command": command, "request_id": id }).to_string() + "\n";
        if self.writer.send(line).is_err() {
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            bail!("mpv isn't running");
        }
        match tokio::time::timeout(Duration::from_secs(10), rx).await {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err(e))) => Err(anyhow!("mpv: {e}")),
            Ok(Err(_)) => bail!("mpv stopped"),
            Err(_) => {
                self.pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                bail!("mpv didn't answer in time")
            }
        }
    }

    pub async fn set(&self, property: &str, value: Value) -> Result<()> {
        self.command(json!(["set_property", property, value]))
            .await
            .map(|_| ())
    }

    /// Opens a file or stream link. `append` adds it after the current entry
    /// (for gapless); otherwise it replaces what's playing. Returns mpv's
    /// playlist entry id.
    pub async fn load(
        &self,
        target: &str,
        append: bool,
        options: &[(&str, String)],
    ) -> Result<i64> {
        let opts = options
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(",");
        // Named arguments, so the call works on mpv versions before and after
        // 0.38, which added an `index` argument before `options`.
        let mut cmd = json!({
            "name": "loadfile",
            "url": target,
            "flags": if append { "append" } else { "replace" },
        });
        if !opts.is_empty() {
            cmd["options"] = Value::String(opts);
        }
        let v = self.command(cmd).await?;
        v.get("playlist_entry_id")
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                anyhow!("mpv is too old: loadfile gave no playlist entry id (needs 0.33 or newer)")
            })
    }

    /// Stops mpv. Safe to call more than once.
    pub async fn quit(&self) {
        let _ =
            tokio::time::timeout(Duration::from_millis(500), self.command(json!(["quit"]))).await;
        let child = self.child.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut c) = child {
            if tokio::time::timeout(Duration::from_secs(1), c.wait())
                .await
                .is_err()
            {
                let _ = c.kill().await;
            }
        }
    }
}

trait Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + 'static> Stream for T {}

/// mpv creates its socket shortly after it starts; keep trying until then.
async fn connect(path: &str, child: &mut Child) -> Result<Box<dyn Stream>> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        match open(path).await {
            Ok(s) => return Ok(s),
            Err(e) => {
                if let Ok(Some(status)) = child.try_wait() {
                    bail!("mpv exited right after starting ({status}). Try running `mpv --version` to check the install.");
                }
                if tokio::time::Instant::now() > deadline {
                    return Err(
                        anyhow!(e).context("mpv started but its control connection never opened")
                    );
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
}

#[cfg(windows)]
async fn open(path: &str) -> std::io::Result<Box<dyn Stream>> {
    let pipe = tokio::net::windows::named_pipe::ClientOptions::new().open(path)?;
    Ok(Box::new(pipe))
}

#[cfg(unix)]
async fn open(path: &str) -> std::io::Result<Box<dyn Stream>> {
    let sock = tokio::net::UnixStream::connect(path).await?;
    Ok(Box::new(sock))
}

async fn write_loop(
    mut w: tokio::io::WriteHalf<Box<dyn Stream>>,
    mut rx: mpsc::UnboundedReceiver<String>,
) {
    while let Some(line) = rx.recv().await {
        if w.write_all(line.as_bytes()).await.is_err() || w.flush().await.is_err() {
            break;
        }
    }
}

async fn read_loop(
    r: tokio::io::ReadHalf<Box<dyn Stream>>,
    pending: Pending,
    events: mpsc::UnboundedSender<(u64, Event)>,
    generation: u64,
) {
    let mut lines = BufReader::new(r).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(id) = msg.get("request_id").and_then(Value::as_u64) {
            let tx = pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            if let Some(tx) = tx {
                let result = match msg.get("error").and_then(Value::as_str) {
                    Some("success") | None => Ok(msg.get("data").cloned().unwrap_or(Value::Null)),
                    Some(e) => Err(e.to_string()),
                };
                let _ = tx.send(result);
            }
            continue;
        }
        if let Some(ev) = parse_event(&msg) {
            if events.send((generation, ev)).is_err() {
                break;
            }
        }
    }
    // Fail whatever is still waiting.
    pending.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let _ = events.send((generation, Event::Gone));
}

pub fn parse_event(msg: &Value) -> Option<Event> {
    let entry = || msg.get("playlist_entry_id").and_then(Value::as_i64);
    match msg.get("event")?.as_str()? {
        "start-file" => Some(Event::StartFile { entry_id: entry()? }),
        "file-loaded" => Some(Event::FileLoaded),
        "end-file" => Some(Event::EndFile {
            entry_id: entry()?,
            reason: msg
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            error: msg
                .get("file_error")
                .and_then(Value::as_str)
                .map(str::to_string),
        }),
        "property-change" => Some(Event::Property {
            name: msg.get("name")?.as_str()?.to_string(),
            value: msg.get("data").cloned().unwrap_or(Value::Null),
        }),
        _ => None,
    }
}

/// Whether this mpv knows an option. Unknown options stop mpv from starting,
/// so version-dependent ones are checked first.
pub async fn supports_option(program: &Path, option: &str) -> bool {
    let mut cmd = Command::new(program);
    cmd.args(["--no-config", option, "--version"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    hide_window(&mut cmd);
    matches!(
        tokio::time::timeout(Duration::from_secs(10), cmd.status()).await,
        Ok(Ok(s)) if s.success()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_parsed() {
        let e = parse_event(
            &json!({"event":"end-file","reason":"error","playlist_entry_id":3,"file_error":"unrecognized file format"}),
        );
        assert_eq!(
            e,
            Some(Event::EndFile {
                entry_id: 3,
                reason: "error".into(),
                error: Some("unrecognized file format".into())
            })
        );
        let e =
            parse_event(&json!({"event":"property-change","id":1,"name":"time-pos","data":1.5}));
        assert_eq!(
            e,
            Some(Event::Property {
                name: "time-pos".into(),
                value: json!(1.5)
            })
        );
        assert_eq!(parse_event(&json!({"event":"audio-reconfig"})), None);
    }

    #[test]
    fn launch_args_are_fixed_and_ignore_the_owners_mpv_config() {
        let l = Launch {
            program: "mpv".into(),
            yt_dlp: Some("C:/Tools/yt-dlp.exe".into()),
            js_runtime: Some("node:C:/Program Files/nodejs/node.exe".into()),
            normalize: true,
            volume: 140.0,
            ..Default::default()
        };
        let a: Vec<String> = l
            .args(r"\\.\pipe\x")
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert_eq!(a[0], "--no-config");
        assert!(a.contains(&"--gapless-audio=yes".to_string()));
        assert!(a.contains(&"--replaygain=track".to_string()));
        assert!(a.contains(&"--volume=100".to_string()), "volume is clamped");
        assert!(a.contains(&r"--input-ipc-server=\\.\pipe\x".to_string()));
        assert!(
            a.contains(&"--script-opts-append=ytdl_hook-ytdl_path=C:/Tools/yt-dlp.exe".to_string())
        );
        assert!(a.contains(
            &"--ytdl-raw-options-append=js-runtimes=node:C:/Program Files/nodejs/node.exe"
                .to_string()
        ));
        assert!(!a.iter().any(|x| x.starts_with("--media-controls")));
    }
}
