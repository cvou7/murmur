//! Health check for the tools downloads need: yt-dlp, ffmpeg (with ffprobe)
//! and a JavaScript runtime for yt-dlp (the bundled Deno, or Node).

use murmur_core::tools::{Origin, Tool, ToolStatus, Tools};
use serde::Serialize;

use crate::config::DownloadsConfig;
use crate::ytdlp::ToolPaths;

#[derive(Debug, Clone, Serialize)]
pub struct ToolReport {
    /// True when every required tool was found.
    pub ok: bool,
    pub tools: Vec<ToolStatus>,
    /// Plain-language lines about what's missing or out of date.
    pub problems: Vec<String>,
    #[serde(skip)]
    pub paths: Option<ToolPaths>,
}

impl ToolReport {
    /// Before the first check.
    pub(crate) fn unchecked() -> ToolReport {
        ToolReport {
            ok: false,
            tools: Vec::new(),
            problems: Vec::new(),
            paths: None,
        }
    }
}

/// Where each tool is right now. Cheap (no programs run), so a download
/// can ask again and pick up a yt-dlp that was just updated.
pub fn locate(cfg: &DownloadsConfig, tools: &Tools) -> Option<ToolPaths> {
    let yt = tools.find(Tool::YtDlp, Some(&cfg.yt_dlp)).ok()?;
    let ff = tools.find(Tool::Ffmpeg, cfg.ffmpeg.as_deref()).ok();
    let js = tools.js_runtime(cfg.node.as_deref()).ok();
    Some(ToolPaths {
        yt_dlp: yt.path,
        // yt-dlp finds an ffmpeg on PATH by itself; any other needs pointing to.
        ffmpeg_location: ff.filter(|f| f.origin != Origin::Path).map(|f| f.path),
        js_runtime: js.map(|j| j.js_runtime_arg()),
        cookies: cfg.cookies_file.clone(),
    })
}

pub async fn check(cfg: &DownloadsConfig, tools: &Tools) -> ToolReport {
    let js_name = |r: &Result<murmur_core::tools::Located, String>| match r {
        Ok(l) => l.tool.name(),
        Err(_) => "node",
    };
    let js = tools.js_runtime(cfg.node.as_deref());
    let js_label = js_name(&js);
    let (yt, ff, fp, js) = tokio::join!(
        tools.status(
            "yt-dlp",
            tools.find(Tool::YtDlp, Some(&cfg.yt_dlp)),
            true,
            "all downloads"
        ),
        tools.status(
            "ffmpeg",
            tools.find(Tool::Ffmpeg, cfg.ffmpeg.as_deref()),
            true,
            "extracting audio and embedding cover art"
        ),
        tools.status(
            "ffprobe",
            tools.find(Tool::Ffprobe, cfg.ffmpeg.as_deref()),
            true,
            "extracting audio (comes with ffmpeg)"
        ),
        tools.status(
            js_label,
            js,
            true,
            "YouTube and YouTube Music (yt-dlp's JavaScript runtime)"
        ),
    );
    let mut problems: Vec<String> = [&yt, &ff, &fp, &js]
        .iter()
        .filter_map(|t| {
            t.problem
                .as_ref()
                .map(|p| format!("{p} It's needed for {}.", t.needed_for))
        })
        .collect();
    // Murmur keeps its own yt-dlp current; only a user's copy can go stale.
    if yt.origin != Some(Origin::Bundled) {
        if let Some(note) = yt.version.as_deref().and_then(stale_note) {
            problems.push(note);
        }
    }
    let ok = [&yt, &ff, &fp, &js].iter().all(|t| t.found || !t.required);
    let paths = if yt.found { locate(cfg, tools) } else { None };
    ToolReport {
        ok,
        tools: vec![yt, ff, fp, js],
        problems,
        paths,
    }
}

/// yt-dlp versions are dates (`2026.11.23`). Old versions break on site
/// changes, like the old script's SoundCloud "Unable to extract client id".
fn stale_note(version: &str) -> Option<String> {
    let mut parts = version.trim().split('.').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    let age = today_days() - days_from_civil(y, m, d);
    (age > 60).then(|| {
        format!(
            "yt-dlp {version} is {age} days old. Sites change often; update it with `yt-dlp -U`."
        )
    })
}

fn today_days() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    secs / 86_400
}

/// Days since 1970-01-01 for a calendar date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
    }

    #[test]
    fn old_versions_get_a_note() {
        assert!(stale_note("2020.01.01").is_some());
        assert!(stale_note("not-a-date").is_none());
    }

    #[tokio::test]
    async fn missing_tools_are_named() {
        let cfg = DownloadsConfig {
            yt_dlp: "/definitely/not/here/yt-dlp".into(),
            node: Some("/definitely/not/here/node".into()),
            ..Default::default()
        };
        let r = check(&cfg, &Tools::path_only()).await;
        assert!(!r.ok);
        assert!(r.paths.is_none());
        let names: Vec<_> = r
            .tools
            .iter()
            .filter(|t| !t.found)
            .map(|t| t.name.as_str())
            .collect();
        assert!(names.contains(&"yt-dlp") && names.contains(&"node"));
        assert!(
            r.problems
                .iter()
                .any(|p| p.starts_with("yt-dlp was not found")),
            "{:?}",
            r.problems
        );
    }
}
