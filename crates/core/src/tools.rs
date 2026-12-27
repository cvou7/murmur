//! External tools: where each one is found, and whether it works.
//!
//! Every module finds its tools here, in the same order:
//!
//! 1. the path in the config, when one is set;
//! 2. the copy bundled with the installer (in `tools/` next to the backend).
//!    For yt-dlp that is Murmur's own copy of it in the data folder, which
//!    Murmur keeps up to date (see [`crate::ytdlp_update`]);
//! 3. PATH.
//!
//! Development builds have no bundled copies, so they use PATH, as before.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;

use crate::process::{find_program, hide_window};
use crate::ytdlp_update::{self, ManagedYtDlp};

/// A program Murmur runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Mpv,
    Ffmpeg,
    Ffprobe,
    YtDlp,
    /// The JavaScript runtime the installer bundles for yt-dlp.
    Deno,
    /// The JavaScript runtime the user may have installed.
    Node,
}

impl Tool {
    /// The program's name, as on PATH and in yt-dlp's `--js-runtimes`.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Mpv => "mpv",
            Tool::Ffmpeg => "ffmpeg",
            Tool::Ffprobe => "ffprobe",
            Tool::YtDlp => "yt-dlp",
            Tool::Deno => "deno",
            Tool::Node => "node",
        }
    }

    /// The argument that makes it print its version on the first line.
    pub fn version_arg(self) -> &'static str {
        match self {
            Tool::Ffmpeg | Tool::Ffprobe => "-version",
            _ => "--version",
        }
    }

    /// Where the installer puts it, inside the bundled `tools` folder.
    fn bundled(self) -> Option<PathBuf> {
        let exe = std::env::consts::EXE_SUFFIX;
        let (dir, file) = match self {
            Tool::Mpv => ("mpv", "mpv"),
            Tool::Ffmpeg => ("ffmpeg", "ffmpeg"),
            Tool::Ffprobe => ("ffmpeg", "ffprobe"),
            Tool::YtDlp => ("yt-dlp", "yt-dlp"),
            Tool::Deno => ("deno", "deno"),
            Tool::Node => return None,
        };
        Some(Path::new(dir).join(format!("{file}{exe}")))
    }
}

/// Where a tool came from, as `/health` shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Config,
    Bundled,
    Path,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Located {
    pub tool: Tool,
    pub path: PathBuf,
    pub origin: Origin,
}

impl Located {
    /// The value for yt-dlp's `--js-runtimes`, such as `deno:C:\...\deno.exe`.
    pub fn js_runtime_arg(&self) -> OsString {
        let mut v = OsString::from(format!("{}:", self.tool.name()));
        v.push(&self.path);
        v
    }
}

/// The config value, when it names something other than the tool's own
/// name. `yt_dlp = 'yt-dlp'` (the default) counts as not set, so the
/// bundled copy is used; a path, or another program name, wins.
fn configured(tool: Tool, value: Option<&str>) -> Option<&str> {
    let v = value?.trim();
    if v.is_empty() {
        return None;
    }
    let p = Path::new(v);
    let bare = p.components().count() == 1 && !p.is_absolute();
    let lower = v.to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    if bare && stem == tool.name() {
        None
    } else {
        Some(v)
    }
}

/// ffprobe sits next to ffmpeg. For a configured ffmpeg path, look beside it.
pub fn ffprobe_beside(ffmpeg: &str) -> String {
    let p = Path::new(ffmpeg);
    if p.components().count() > 1 || p.is_absolute() {
        let name = format!("ffprobe{}", std::env::consts::EXE_SUFFIX);
        let dir = if p.is_dir() {
            p
        } else {
            p.parent().unwrap_or(Path::new("."))
        };
        dir.join(name).display().to_string()
    } else {
        "ffprobe".into()
    }
}

/// Finds tools. One per server, shared by every module through the core.
pub struct Tools {
    /// The installer's `tools` folder; `None` in development builds.
    bundled_dir: Option<PathBuf>,
    yt_dlp: Option<Arc<ManagedYtDlp>>,
}

impl Tools {
    /// Config and PATH only: what development builds and tests use.
    pub fn path_only() -> Arc<Tools> {
        Arc::new(Tools {
            bundled_dir: None,
            yt_dlp: None,
        })
    }

    /// The installer's `tools` folder next to the running backend. Release
    /// builds only: a development build never finds bundled copies.
    pub fn default_bundled_dir() -> Option<PathBuf> {
        if cfg!(debug_assertions) {
            return None;
        }
        let dir = std::env::current_exe().ok()?.parent()?.join("tools");
        dir.is_dir().then_some(dir)
    }

    /// Sets up the tools: when the installer bundled yt-dlp, makes sure
    /// Murmur's own updatable copy of it exists under `data_dir`.
    pub async fn start(bundled_dir: Option<PathBuf>, data_dir: &Path) -> Arc<Tools> {
        Self::start_with(bundled_dir, data_dir, Arc::new(ytdlp_update::Real)).await
    }

    pub async fn start_with(
        bundled_dir: Option<PathBuf>,
        data_dir: &Path,
        runner: Arc<dyn ytdlp_update::Runner>,
    ) -> Arc<Tools> {
        let bundled_yt_dlp = bundled_dir
            .as_ref()
            .and_then(|d| Tool::YtDlp.bundled().map(|rel| d.join(rel)))
            .filter(|p| p.is_file());
        let yt_dlp = match bundled_yt_dlp {
            Some(exe) => {
                let root = data_dir.join("tools").join("yt-dlp");
                Some(Arc::new(ManagedYtDlp::prepare(root, &exe, runner).await))
            }
            None => None,
        };
        Arc::new(Tools {
            bundled_dir,
            yt_dlp,
        })
    }

    /// Murmur's own yt-dlp, when the installer bundled one.
    pub fn managed_yt_dlp(&self) -> Option<&Arc<ManagedYtDlp>> {
        self.yt_dlp.as_ref()
    }

    fn bundled(&self, tool: Tool) -> Option<PathBuf> {
        if tool == Tool::YtDlp {
            if let Some(m) = &self.yt_dlp {
                // The updatable copy; the bundled original only if copying failed.
                if let Some(p) = m.current() {
                    return Some(p);
                }
            }
        }
        let p = self.bundled_dir.as_ref()?.join(tool.bundled()?);
        p.is_file().then_some(p)
    }

    /// Finds a tool: config, then bundled, then PATH. `configured` is the
    /// module's config value for it (for ffprobe, its ffmpeg value).
    pub fn find(&self, tool: Tool, configured_value: Option<&str>) -> Result<Located, String> {
        let name = tool.name();
        let configured_value = match tool {
            Tool::Ffprobe => configured_value.map(ffprobe_beside),
            _ => configured_value.map(str::to_string),
        };
        if let Some(v) = configured(tool, configured_value.as_deref()) {
            return find_program(v)
                .map(|path| Located {
                    tool,
                    path,
                    origin: Origin::Config,
                })
                .ok_or_else(|| {
                    format!("{name} was not found at `{v}`, which is set in the config file. Fix that path or remove it.")
                });
        }
        if let Some(path) = self.bundled(tool) {
            return Ok(Located {
                tool,
                path,
                origin: Origin::Bundled,
            });
        }
        find_program(name)
            .map(|path| Located {
                tool,
                path,
                origin: Origin::Path,
            })
            .ok_or_else(|| {
                format!("{name} was not found (looked for `{name}`). Install it or set its path in the config file.")
            })
    }

    /// yt-dlp's JavaScript runtime, for YouTube: a configured Node, then
    /// the bundled Deno, then Node or Deno on PATH.
    pub fn js_runtime(&self, configured_node: Option<&str>) -> Result<Located, String> {
        if configured(Tool::Node, configured_node).is_some() {
            return self.find(Tool::Node, configured_node);
        }
        if let Some(path) = self.bundled(Tool::Deno) {
            return Ok(Located {
                tool: Tool::Deno,
                path,
                origin: Origin::Bundled,
            });
        }
        self.find(Tool::Node, None)
            .or_else(|_| self.find(Tool::Deno, None))
            .map_err(|_| {
                "No JavaScript runtime for yt-dlp was found (looked for `node` and `deno`). Install Node or set its path in the config file.".to_string()
            })
    }

    /// A download or stream failed with this message. When a newer yt-dlp
    /// might fix it and Murmur manages the yt-dlp that failed, an update
    /// starts in the background.
    pub fn yt_dlp_failed(&self, used: &Path, message: &str) {
        if let Some(m) = &self.yt_dlp {
            m.failed(used, Some(message));
        }
    }

    /// mpv couldn't open a stream. mpv doesn't pass on yt-dlp's error, so
    /// this checks for a newer yt-dlp whatever the cause (at most hourly).
    pub fn yt_dlp_stream_failed(&self, used: &Path) {
        if let Some(m) = &self.yt_dlp {
            m.failed(used, None);
        }
    }

    /// Finds and runs a tool to read its version.
    pub async fn status(
        &self,
        name: &str,
        found: Result<Located, String>,
        required: bool,
        needed_for: &str,
    ) -> ToolStatus {
        let mut status = probe(name, found, required, needed_for).await;
        if status.origin == Some(Origin::Bundled) {
            if let Some(m) = self.yt_dlp.as_ref().filter(|_| name == "yt-dlp") {
                status.updates = Some(m.update_status());
            }
        }
        status
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ToolStatus {
    pub name: String,
    /// What the tool is needed for, shown when it's missing.
    pub needed_for: String,
    pub required: bool,
    pub found: bool,
    pub path: Option<String>,
    /// Where it came from: the config, the installer, or PATH.
    pub origin: Option<Origin>,
    pub version: Option<String>,
    /// Why the tool couldn't be used, in plain words.
    pub problem: Option<String>,
    /// For Murmur's own yt-dlp: when it was last checked for updates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updates: Option<ytdlp_update::UpdateStatus>,
}

/// Runs the found tool's version command and reads the first line.
pub async fn probe(
    name: &str,
    found: Result<Located, String>,
    required: bool,
    needed_for: &str,
) -> ToolStatus {
    let mut status = ToolStatus {
        name: name.to_string(),
        needed_for: needed_for.to_string(),
        required,
        found: false,
        path: None,
        origin: None,
        version: None,
        problem: None,
        updates: None,
    };
    let located = match found {
        Ok(l) => l,
        Err(problem) => {
            status.problem = Some(problem);
            return status;
        }
    };
    let version_arg = located.tool.version_arg();
    status.path = Some(located.path.display().to_string());
    status.origin = Some(located.origin);
    match version_of(&located.path, version_arg).await {
        Ok(v) => {
            status.found = true;
            status.version = v;
        }
        Err(e) => status.problem = Some(format!("{name} {e}")),
    }
    status
}

/// The first line a program prints for its version argument.
pub(crate) async fn version_of(path: &Path, version_arg: &str) -> Result<Option<String>, String> {
    let mut cmd = tokio::process::Command::new(path);
    cmd.arg(version_arg)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    hide_window(&mut cmd);
    match tokio::time::timeout(Duration::from_secs(30), cmd.output()).await {
        Err(_) => Err(format!("did not answer `{version_arg}` within 30 seconds")),
        Ok(Err(e)) => Err(format!("could not be started: {e}")),
        Ok(Ok(out)) if !out.status.success() => {
            Err(format!("`{version_arg}` exited with {}", out.status))
        }
        Ok(Ok(out)) => {
            let text = String::from_utf8_lossy(&out.stdout);
            Ok(text.lines().next().map(|l| l.trim().to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = std::env::consts::EXE_SUFFIX;

    fn touch(p: &Path) -> PathBuf {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"fake").unwrap();
        p.to_path_buf()
    }

    fn bundled_only(dir: &Path) -> Tools {
        Tools {
            bundled_dir: Some(dir.to_path_buf()),
            yt_dlp: None,
        }
    }

    #[test]
    fn default_names_count_as_not_set() {
        assert_eq!(configured(Tool::YtDlp, Some("yt-dlp")), None);
        assert_eq!(configured(Tool::YtDlp, Some("YT-DLP.exe")), None);
        assert_eq!(configured(Tool::Mpv, Some("")), None);
        assert_eq!(configured(Tool::Mpv, None), None);
        assert_eq!(configured(Tool::Mpv, Some("mpvnet")), Some("mpvnet"));
        assert_eq!(
            configured(Tool::Mpv, Some("C:/Tools/mpv.exe")),
            Some("C:/Tools/mpv.exe")
        );
    }

    #[test]
    fn config_wins_over_bundled() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join(format!("bundled/mpv/mpv{EXE}")));
        let mine = touch(&dir.path().join(format!("mine/mpv{EXE}")));
        let tools = bundled_only(&dir.path().join("bundled"));
        let l = tools
            .find(Tool::Mpv, Some(&mine.display().to_string()))
            .unwrap();
        assert_eq!(l.origin, Origin::Config);
        assert_eq!(l.path, mine);
    }

    #[test]
    fn a_wrong_config_path_is_reported_not_skipped() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join(format!("bundled/mpv/mpv{EXE}")));
        let tools = bundled_only(&dir.path().join("bundled"));
        let err = tools.find(Tool::Mpv, Some("C:/nope/mpv.exe")).unwrap_err();
        assert!(err.contains("set in the config file"), "{err}");
    }

    #[test]
    fn bundled_wins_over_path() {
        let dir = tempfile::tempdir().unwrap();
        let mpv = touch(&dir.path().join(format!("bundled/mpv/mpv{EXE}")));
        let ffprobe = touch(&dir.path().join(format!("bundled/ffmpeg/ffprobe{EXE}")));
        let tools = bundled_only(&dir.path().join("bundled"));
        // The default config value is the bare name, which isn't "set".
        let l = tools.find(Tool::Mpv, Some("mpv")).unwrap();
        assert_eq!((l.origin, l.path), (Origin::Bundled, mpv));
        let l = tools.find(Tool::Ffprobe, None).unwrap();
        assert_eq!((l.origin, l.path), (Origin::Bundled, ffprobe));
    }

    #[test]
    fn without_bundled_copies_path_is_used() {
        let tools = Tools::path_only();
        assert!(tools.bundled(Tool::Mpv).is_none());
        // Whether mpv is on this machine's PATH or not, PATH is where it's looked for.
        match tools.find(Tool::Mpv, Some("mpv")) {
            Ok(l) => assert_eq!(l.origin, Origin::Path),
            Err(e) => assert!(e.contains("Install it"), "{e}"),
        }
    }

    #[test]
    fn ffprobe_follows_a_configured_ffmpeg() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join(format!("bundled/ffmpeg/ffprobe{EXE}")));
        let ffmpeg = touch(&dir.path().join(format!("mine/ffmpeg{EXE}")));
        let probe = touch(&dir.path().join(format!("mine/ffprobe{EXE}")));
        let tools = bundled_only(&dir.path().join("bundled"));
        let l = tools
            .find(Tool::Ffprobe, Some(&ffmpeg.display().to_string()))
            .unwrap();
        assert_eq!((l.origin, l.path), (Origin::Config, probe));
    }

    #[test]
    fn js_runtime_order() {
        let dir = tempfile::tempdir().unwrap();
        let deno = touch(&dir.path().join(format!("bundled/deno/deno{EXE}")));
        let node = touch(&dir.path().join(format!("mine/node{EXE}")));
        let tools = bundled_only(&dir.path().join("bundled"));
        let l = tools.js_runtime(Some(&node.display().to_string())).unwrap();
        assert_eq!((l.tool, l.origin), (Tool::Node, Origin::Config));
        let l = tools.js_runtime(Some("node")).unwrap();
        assert_eq!(
            (l.tool, l.origin, &l.path),
            (Tool::Deno, Origin::Bundled, &deno)
        );
        let arg = l.js_runtime_arg();
        assert!(arg.to_string_lossy().starts_with("deno:"));
    }
}
