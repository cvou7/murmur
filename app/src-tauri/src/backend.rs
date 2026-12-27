//! Finding, starting and stopping the backend.
//!
//! On launch the UI asks for the backend. If one already answers on the
//! configured port, the app uses it and leaves it running. If not, the app
//! starts the bundled backend with no console window and `--stop-with-stdin`,
//! so it stops cleanly when the app quits, and even when the app crashes.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::Manager;

/// A trial build (`npm run build:trial`), apart from the real app. The backend
/// reads the same build setting (`murmur_core::config::TRIAL`).
pub const TRIAL: bool = option_env!("MURMUR_TRIAL").is_some();
const DEFAULT_PORT: u16 = if TRIAL { 8663 } else { 8643 };
/// Debug builds use the backend's development setup: config, database and
/// downloads in `.dev/` at the repository root, on another port.
const DEV_PORT: u16 = 8653;
/// The backend's file name next to the app's own executable.
const BACKEND_NAME: &str = "murmur-backend";
/// The development server's origin; allowed only in debug builds.
const DEV_ORIGIN: &str = "http://localhost:1420";
/// Generous: the first start after installing runs the bundled tools for the
/// first time, and antivirus scans each of them.
const START_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a backend that's just starting gets to write its key.
const KEY_TIMEOUT: Duration = Duration::from_secs(3);
const LOG_TAIL: usize = 12;

#[derive(Default)]
pub struct Backend {
    running: Mutex<Option<Running>>,
}

struct Running {
    child: Child,
    /// Closing this tells the backend to stop.
    stdin: Option<ChildStdin>,
    log: Arc<Mutex<VecDeque<String>>>,
}

#[derive(Serialize)]
pub struct Ensured {
    url: String,
    /// What every request to the backend has to carry (see [`probe`]).
    key: String,
    started_by_app: bool,
}

/// Makes sure a backend answers, starting one if needed. Errors are written
/// for the user and shown as they are.
#[tauri::command]
pub async fn ensure_backend(app: tauri::AppHandle) -> Result<Ensured, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Backend>();
        state.ensure(&app)
    })
    .await
    .map_err(|e| format!("Starting the backend failed: {e}"))?
}

/// Restarts the backend this app started, so it picks up a restored backup
/// (the backend puts a restore in place as it starts). A backend
/// the app didn't start is left alone: the user restarts it.
#[tauri::command]
pub async fn restart_backend(app: tauri::AppHandle) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Backend>();
        if !state.started_by_app() {
            return Ok(false);
        }
        state.stop();
        state.ensure(&app).map(|_| true)
    })
    .await
    .map_err(|e| format!("Restarting the backend failed: {e}"))?
}

impl Backend {
    fn started_by_app(&self) -> bool {
        self.running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
            .is_some_and(|r| r.child.try_wait().ok().flatten().is_none())
    }

    fn ensure(&self, app: &tauri::AppHandle) -> Result<Ensured, String> {
        let port = configured_port();
        let url = format!("http://127.0.0.1:{port}");
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());

        // Ours, from an earlier try, and still alive?
        if let Some(r) = running.as_mut() {
            if r.child.try_wait().ok().flatten().is_none() {
                let key = wait_until_up(port, r)?;
                return Ok(Ensured {
                    url,
                    key,
                    started_by_app: true,
                });
            }
            *running = None;
        }
        if let Some(key) = already_running(port)? {
            return Ok(Ensured {
                url,
                key,
                started_by_app: false,
            });
        }

        let exe = find_backend()?;
        let mut r = spawn(&exe, app)?;
        let result = wait_until_up(port, &mut r);
        *running = Some(r);
        result.map(|key| Ensured {
            url,
            key,
            started_by_app: true,
        })
    }

    /// Stops the backend if this app started it. Waits a moment so it can
    /// finish cleanly (unfinished downloads resume on the next start).
    pub fn stop(&self) {
        let Some(mut r) = self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        else {
            return;
        };
        drop(r.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline {
            if r.child.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = r.child.kill();
        let _ = r.child.wait();
    }
}

/// `MURMUR_<name>` from the environment, or the old `YAYUE_` / `STRATA_` name.
fn env_setting(name: &str) -> Option<std::ffi::OsString> {
    if TRIAL {
        return None;
    }
    ["MURMUR", "YAYUE", "STRATA"]
        .iter()
        .find_map(|p| std::env::var_os(format!("{p}_{name}")))
}

/// The backend's config file, found the way the backend finds it.
fn config_path() -> PathBuf {
    let dev = cfg!(debug_assertions);
    env_setting("CONFIG").map(PathBuf::from).unwrap_or_else(|| {
        if dev {
            // app/src-tauri -> repository root.
            return PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(".dev")
                .join("config.toml");
        }
        // The backend renames an older `Strata` / `Yayue` folder on its first
        // start; until then the old one is read.
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        if TRIAL {
            return base.join("Murmur Trial").join("config.toml");
        }
        let dir = ["Murmur", "Strata", "Yayue"]
            .iter()
            .map(|n| base.join(n))
            .find(|d| d.is_dir())
            .unwrap_or_else(|| base.join("Murmur"));
        dir.join("config.toml")
    })
}

/// The port from the backend's config file, the same file the backend reads.
fn configured_port() -> u16 {
    let dev = cfg!(debug_assertions);
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|t| t.parse::<toml::Table>().ok())
        .and_then(|t| t.get("server")?.get("port")?.as_integer())
        .and_then(|p| u16::try_from(p).ok())
        .unwrap_or(if dev { DEV_PORT } else { DEFAULT_PORT })
}

/// The key the backend keeps beside its config file, made on its first start
/// (`AppKey::path_for` in `murmur_core`). Read afresh each time: the backend may be making
/// it right now, or have just renamed the folder it's in.
fn read_key(file: &Path) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let key = text.trim();
    // It goes into a request below, so nothing but a key may.
    (key.len() == 64 && key.bytes().all(|c| c.is_ascii_hexdigit())).then(|| key.to_string())
}

/// What answers on the port.
#[derive(Debug, PartialEq)]
enum Found {
    /// This app's backend, which took the key.
    Ours(String),
    /// A Murmur backend that takes another key, or hasn't written its key yet.
    OtherKey,
    /// A Murmur backend from before there was a key: open to any program.
    Older,
    Nothing,
}

fn probe(port: u16) -> Found {
    probe_with(port, &config_path().with_extension("key"))
}

fn probe_with(port: u16, key_file: &Path) -> Found {
    // Asked without the key first, so the key only goes to a backend that
    // wants one.
    let first = ask(port, None);
    if is_modules(&first) {
        return Found::Older;
    }
    if !(first.starts_with("HTTP/1.1 401") && first.contains("\"app_key\"")) {
        return Found::Nothing;
    }
    match read_key(key_file) {
        Some(key) if is_modules(&ask(port, Some(&key))) => Found::Ours(key),
        _ => Found::OtherKey,
    }
}

fn is_modules(answer: &str) -> bool {
    answer.starts_with("HTTP/1.1 200") && answer.contains("\"modules\"")
}

/// The whole answer to `GET /api/modules`, or as much as came.
fn ask(port: u16, key: Option<&str>) -> String {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(100)) else {
        return String::new();
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
    let key = key.map_or(String::new(), |k| format!("X-Murmur-Key: {k}\r\n"));
    let req = format!(
        "GET /api/modules HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{key}Connection: close\r\n\r\n"
    );
    if s.write_all(req.as_bytes()).is_err() {
        return String::new();
    }
    let mut buf = String::new();
    let _ = s.take(64 * 1024).read_to_string(&mut buf);
    buf
}

/// The key of a backend that was running before the app, if there is one.
fn already_running(port: u16) -> Result<Option<String>, String> {
    let deadline = Instant::now() + KEY_TIMEOUT;
    loop {
        match probe(port) {
            Found::Ours(key) => return Ok(Some(key)),
            Found::Nothing => return Ok(None),
            Found::Older => {
                return Err(format!(
                    "An older Murmur backend is still running on port {port}. Close it, then press Retry."
                ))
            }
            // It may have only just started.
            Found::OtherKey if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(200));
            }
            Found::OtherKey => {
                return Err(format!(
                    "Another Murmur backend is running on port {port}, and it wasn't started for this app (its config file is another one). Close it, then press Retry."
                ))
            }
        }
    }
}

/// The bundled backend sits next to the app. `MURMUR_BACKEND` overrides it.
fn find_backend() -> Result<PathBuf, String> {
    if let Some(p) = env_setting("BACKEND") {
        return Ok(PathBuf::from(p));
    }
    let name = format!("{BACKEND_NAME}{}", std::env::consts::EXE_SUFFIX);
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let candidate = exe.parent().map(|d| d.join(&name));
    match candidate {
        Some(p) if p.is_file() => Ok(p),
        _ => Err(format!(
            "The backend ({name}) wasn't found next to the app. Reinstall Murmur, or start the backend yourself and press Retry."
        )),
    }
}

fn spawn(exe: &PathBuf, app: &tauri::AppHandle) -> Result<Running, String> {
    let mut cmd = Command::new(exe);
    cmd.arg("--stop-with-stdin")
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if cfg!(debug_assertions) {
        cmd.args(["--allow-origin", DEV_ORIGIN]);
    } else if let Ok(dir) = app.path().resource_dir() {
        // mpv, ffmpeg, yt-dlp and Deno from the installer. Development
        // builds use the config and PATH instead.
        let tools = dir.join("tools");
        if tools.is_dir() {
            cmd.arg("--tools-dir").arg(tools);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Couldn't start the backend ({}): {e}", exe.display()))?;
    let stdin = child.stdin.take();
    let log = Arc::new(Mutex::new(VecDeque::new()));

    // Keep reading the backend's log so it never blocks on a full pipe. It
    // goes to a file for troubleshooting, and the last lines explain a failed start.
    if let Some(stderr) = child.stderr.take() {
        let log = log.clone();
        let mut file = app.path().app_log_dir().ok().and_then(|d| {
            std::fs::create_dir_all(&d).ok()?;
            std::fs::File::create(d.join("backend.log")).ok()
        });
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some(f) = file.as_mut() {
                    let _ = writeln!(f, "{line}");
                }
                let mut l = log.lock().unwrap_or_else(|e| e.into_inner());
                if l.len() == LOG_TAIL {
                    l.pop_front();
                }
                l.push_back(line);
            }
        });
    }
    Ok(Running { child, stdin, log })
}

/// Waits for the backend this app started, and gives its key.
fn wait_until_up(port: u16, r: &mut Running) -> Result<String, String> {
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        if let Found::Ours(key) = probe(port) {
            return Ok(key);
        }
        if let Ok(Some(status)) = r.child.try_wait() {
            // Give the log thread a moment to catch the last lines.
            std::thread::sleep(Duration::from_millis(150));
            return Err(format!(
                "The backend stopped right after starting ({status}).\n\n{}",
                tail(r)
            ));
        }
        if Instant::now() > deadline {
            return Err(format!(
                "The backend started but didn't answer on port {port} within {} seconds.\n\n{}",
                START_TIMEOUT.as_secs(),
                tail(r)
            ));
        }
        // Short, so the app opens as soon as the backend answers.
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn tail(r: &Running) -> String {
    let l = r.log.lock().unwrap_or_else(|e| e.into_inner());
    l.iter().cloned().collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /// Answers like a backend; `key` is the one it takes, or none for a
    /// backend from before there was one. Gives its port.
    fn backend(key: Option<&'static str>) -> u16 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut asked = String::new();
                for line in BufReader::new(&stream).lines().map_while(Result::ok) {
                    if line.is_empty() {
                        break;
                    }
                    asked.push_str(&line);
                    asked.push('\n');
                }
                let ok = key.is_none_or(|k| asked.contains(&format!("X-Murmur-Key: {k}\n")));
                let answer = if ok {
                    "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"modules\":[]}"
                } else {
                    "HTTP/1.1 401 Unauthorized\r\nConnection: close\r\n\r\n{\"code\":\"app_key\"}"
                };
                stream.write_all(answer.as_bytes()).unwrap();
            }
        });
        port
    }

    #[test]
    fn it_tells_its_own_backend_from_the_others() {
        let dir = std::env::temp_dir().join(format!("murmur-key-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.key");
        let port = backend(Some(KEY));
        // Not written yet, or another backend's.
        assert_eq!(probe_with(port, &file), Found::OtherKey);
        std::fs::write(&file, "f".repeat(64)).unwrap();
        assert_eq!(probe_with(port, &file), Found::OtherKey);
        std::fs::write(&file, format!("{KEY}\n")).unwrap();
        assert_eq!(probe_with(port, &file), Found::Ours(KEY.into()));
        assert_eq!(probe_with(backend(None), &file), Found::Older);
        let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert_eq!(probe_with(free, &file), Found::Nothing);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
