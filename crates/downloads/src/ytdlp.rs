//! The yt-dlp commands this module runs, and how their output is read.
//!
//! Every argument is defined here. The only value that comes from a request is
//! the URL, and only after [`crate::url::clean`] has accepted and rebuilt it;
//! it is passed after `--` so it can never be read as an option. No shell is
//! involved: arguments go straight to the process.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::jobs::Progress;

/// Paths of the tools a download needs, as found by the health check.
#[derive(Clone, Default)]
pub struct ToolPaths {
    pub yt_dlp: PathBuf,
    /// Passed as `--ffmpeg-location` unless ffmpeg is on PATH.
    pub ffmpeg_location: Option<PathBuf>,
    /// yt-dlp's `--js-runtimes` value, such as `deno:C:\...\deno.exe`.
    pub js_runtime: Option<OsString>,
    /// Never logged.
    pub cookies: Option<PathBuf>,
}

impl std::fmt::Debug for ToolPaths {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolPaths")
            .field("yt_dlp", &self.yt_dlp)
            .field("ffmpeg_location", &self.ffmpeg_location)
            .field("js_runtime", &self.js_runtime)
            .field("cookies", &self.cookies.as_ref().map(|_| "<set>"))
            .finish()
    }
}

/// The file name inside the library folder. The ID keeps two different songs
/// with the same name from colliding; the app reads tags, not file names.
pub const OUTPUT_TEMPLATE: &str = "%(artist,creator,uploader)s - %(title)s [%(id)s].%(ext)s";

const PROGRESS_PREFIX: &str = "murmur-progress ";
const POSTPROCESS_PREFIX: &str = "murmur-pp ";
const FILE_PREFIX: &str = "murmur-file ";

fn common(tools: &ToolPaths) -> Vec<OsString> {
    let mut a: Vec<OsString> = [
        // The user's global yt-dlp config (the old script's) converts to FLAC and
        // uses their own cookies. Murmur defines its own options instead.
        "--ignore-config",
        "--no-playlist",
        "--no-colors",
        "--encoding",
        "utf-8",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    if let Some(loc) = &tools.ffmpeg_location {
        a.push("--ffmpeg-location".into());
        a.push(loc.into());
    }
    if let Some(js) = &tools.js_runtime {
        a.push("--js-runtimes".into());
        a.push(js.clone());
    }
    if let Some(c) = &tools.cookies {
        a.push("--cookies".into());
        a.push(c.into());
    }
    a
}

/// Step 1: read the song's metadata without downloading, to check the archive.
pub fn info_args(tools: &ToolPaths, url: &str) -> Vec<OsString> {
    let mut a = common(tools);
    a.push("--dump-single-json".into());
    a.push("--".into());
    a.push(url.into());
    a
}

/// Step 2: download from the metadata saved in step 1.
pub fn download_args(tools: &ToolPaths, info_json: &Path, library_dir: &Path) -> Vec<OsString> {
    let mut a = common(tools);
    a.push("--load-info-json".into());
    a.push(info_json.into());
    a.push("--paths".into());
    a.push(library_dir.into());
    for s in [
        "--output",
        OUTPUT_TEMPLATE,
        // Best audio stream, kept in its own codec: `-x` with no
        // `--audio-format` only remuxes, it never transcodes.
        "--format",
        "bestaudio/best",
        "--extract-audio",
        "--embed-metadata",
        "--embed-thumbnail",
        "--convert-thumbnails",
        "jpg",
        "--windows-filenames",
        "--no-overwrites",
        "--continue",
        // Machine-readable output only: JSON progress lines and the final path.
        "--quiet",
        "--progress",
        "--newline",
        "--progress-template",
        concat!(
            "download:murmur-progress ",
            r#"{"downloaded":%(progress.downloaded_bytes)j,"total":%(progress.total_bytes)j,"#,
            r#""estimate":%(progress.total_bytes_estimate)j,"speed":%(progress.speed)j,"eta":%(progress.eta)j}"#
        ),
        "--progress-template",
        r#"postprocess:murmur-pp {"status":%(progress.status)j,"pp":%(progress.postprocessor)j}"#,
        "--print",
        "after_move:murmur-file %(filepath)j",
        "--no-simulate",
    ] {
        a.push(s.into());
    }
    a
}

#[derive(Debug, PartialEq)]
pub enum Line {
    Progress(Progress),
    PostProcessing,
    File(PathBuf),
    Other,
}

#[derive(Deserialize)]
struct RawProgress {
    downloaded: Option<f64>,
    total: Option<f64>,
    estimate: Option<f64>,
    speed: Option<f64>,
    eta: Option<f64>,
}

/// yt-dlp prints `NA` for fields it doesn't have, even inside a JSON template.
fn fix_na(json: &str) -> String {
    json.replace(":NA,", ":null,").replace(":NA}", ":null}")
}

pub fn parse_line(line: &str) -> Line {
    let line = line.trim_end_matches(['\r', '\n']);
    if let Some(rest) = line.strip_prefix(PROGRESS_PREFIX) {
        if let Ok(p) = serde_json::from_str::<RawProgress>(&fix_na(rest)) {
            let finite = |v: Option<f64>| v.filter(|x| x.is_finite());
            return Line::Progress(Progress {
                downloaded_bytes: finite(p.downloaded).map(|v| v as i64),
                total_bytes: finite(p.total).or(finite(p.estimate)).map(|v| v as i64),
                speed: finite(p.speed),
                eta: finite(p.eta).map(|v| v as i64),
            });
        }
        return Line::Other;
    }
    if line.starts_with(POSTPROCESS_PREFIX) {
        return Line::PostProcessing;
    }
    if let Some(rest) = line.strip_prefix(FILE_PREFIX) {
        if let Ok(path) = serde_json::from_str::<String>(rest) {
            return Line::File(PathBuf::from(path));
        }
    }
    Line::Other
}

/// The parts of yt-dlp's metadata the backend uses.
#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    /// `youtube` or `soundcloud`.
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    pub webpage_url: Option<String>,
    /// What the site says about the names, for cleaning them.
    pub names: murmur_core::names::SourceNames,
}

pub fn parse_info(v: &Value) -> Result<Info, String> {
    let s = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    if s("_type").is_some_and(|t| t == "playlist") {
        return Err("this link is a playlist, not a single song".into());
    }
    let extractor = s("extractor_key").unwrap_or_default().to_ascii_lowercase();
    let source = match extractor.as_str() {
        "youtube" => "youtube",
        "soundcloud" => "soundcloud",
        other => {
            return Err(format!(
                "yt-dlp read this link as `{other}`, which isn't supported"
            ))
        }
    };
    let source_id = s("id").ok_or("yt-dlp gave no ID for this song")?;
    // The site's own list of artists. A single `artist` string is kept whole:
    // splitting it on commas would break names like "Tyler, the Creator".
    let mut artists: Vec<String> = v
        .get("artists")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if artists.is_empty() {
        artists.extend(s("artist").or_else(|| s("creator")));
    }
    let names = murmur_core::names::SourceNames {
        title: s("title").unwrap_or_else(|| "Untitled".into()),
        track: s("track"),
        artists,
        uploader: s("uploader"),
    };
    Ok(Info {
        source: source.to_string(),
        source_id,
        title: s("track")
            .or_else(|| s("title"))
            .unwrap_or_else(|| "Untitled".into()),
        artist: s("artist")
            .or_else(|| s("creator"))
            .or_else(|| s("uploader")),
        album: s("album"),
        duration: v.get("duration").and_then(Value::as_f64),
        webpage_url: s("webpage_url"),
        names,
    })
}

/// The metadata kept in the database: everything except the bulky stream
/// lists, which are only good for a few hours anyway.
pub fn raw_metadata(v: &Value) -> String {
    let mut v = v.clone();
    if let Some(obj) = v.as_object_mut() {
        for k in [
            "formats",
            "requested_formats",
            "requested_downloads",
            "automatic_captions",
            "subtitles",
            "requested_subtitles",
            "http_headers",
            "heatmap",
            "storyboards",
            "_format_sort_fields",
        ] {
            obj.remove(k);
        }
    }
    v.to_string()
}

/// Picks yt-dlp's error message out of its stderr. Keeps `ERROR:` lines when
/// there are any, otherwise the last few lines.
pub fn error_message(stderr_lines: &[String], exit: Option<i32>) -> String {
    let errors: Vec<&str> = stderr_lines
        .iter()
        .map(|l| l.trim())
        .filter(|l| l.starts_with("ERROR:"))
        .collect();
    let picked: Vec<&str> = if errors.is_empty() {
        let lines: Vec<&str> = stderr_lines
            .iter()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect();
        lines[lines.len().saturating_sub(5)..].to_vec()
    } else {
        errors
    };
    let mut msg = picked.join("\n");
    if msg.is_empty() {
        msg = match exit {
            Some(code) => format!("yt-dlp exited with code {code} and printed no error"),
            None => "yt-dlp was stopped before it finished".into(),
        };
    }
    const MAX: usize = 4000;
    if msg.len() > MAX {
        let mut cut = MAX;
        while !msg.is_char_boundary(cut) {
            cut -= 1;
        }
        msg.truncate(cut);
        msg.push('…');
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn url_is_last_and_after_double_dash() {
        let a = info_args(
            &ToolPaths::default(),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        );
        let n = a.len();
        assert_eq!(a[n - 2], "--");
        assert_eq!(a[n - 1], "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
        assert!(a.contains(&OsString::from("--ignore-config")));
    }

    #[test]
    fn download_keeps_source_format() {
        let a = download_args(&ToolPaths::default(), Path::new("i.json"), Path::new("lib"));
        assert!(a.contains(&OsString::from("--extract-audio")));
        assert!(!a.contains(&OsString::from("--audio-format")));
        assert!(!a.iter().any(|s| s.to_string_lossy().contains("flac")));
        assert!(a.contains(&OsString::from("--embed-metadata")));
        assert!(a.contains(&OsString::from("--embed-thumbnail")));
    }

    #[test]
    fn parses_progress_lines_with_missing_fields() {
        let l = parse_line(
            r#"murmur-progress {"downloaded":1024,"total":NA,"estimate":4096.5,"speed":NA,"eta":NA}"#,
        );
        assert_eq!(
            l,
            Line::Progress(Progress {
                downloaded_bytes: Some(1024),
                total_bytes: Some(4096),
                speed: None,
                eta: None
            })
        );
        let l = parse_line(
            r#"murmur-progress {"downloaded":10,"total":40,"estimate":NA,"speed":12.5,"eta":3}"#,
        );
        let Line::Progress(p) = l else { panic!() };
        assert_eq!(p.fraction(), Some(0.25));
        assert_eq!(parse_line("murmur-progress garbage"), Line::Other);
    }

    #[test]
    fn parses_final_path_with_unicode() {
        let l =
            parse_line(r#"murmur-file "D:\\Music\\T\u00ebst - S\u00f6ng \u65e5\u672c [x].opus""#);
        assert_eq!(
            l,
            Line::File(PathBuf::from(r"D:\Music\Tëst - Söng 日本 [x].opus"))
        );
        assert_eq!(
            parse_line(r#"murmur-pp {"status":"started","pp":"Metadata"}"#),
            Line::PostProcessing
        );
        assert_eq!(parse_line("[youtube] something"), Line::Other);
    }

    #[test]
    fn info_maps_sources() {
        let i = parse_info(
            &json!({"extractor_key":"Youtube","id":"dQw4w9WgXcQ","title":"T","uploader":"U"}),
        )
        .unwrap();
        assert_eq!(
            (i.source.as_str(), i.artist.as_deref()),
            ("youtube", Some("U"))
        );
        let i = parse_info(
            &json!({"extractor_key":"Soundcloud","id":"123","title":"T","track":"Tr","artist":"A"}),
        )
        .unwrap();
        assert_eq!(
            (i.source.as_str(), i.title.as_str(), i.artist.as_deref()),
            ("soundcloud", "Tr", Some("A"))
        );
        assert!(parse_info(&json!({"extractor_key":"Generic","id":"x"})).is_err());
        assert!(
            parse_info(&json!({"_type":"playlist","extractor_key":"Youtube","id":"x"})).is_err()
        );
    }

    #[test]
    fn raw_metadata_drops_stream_lists() {
        let raw = raw_metadata(&json!({"id":"x","formats":[1,2,3],"artist":"A"}));
        assert!(!raw.contains("formats"));
        assert!(raw.contains("\"artist\""));
    }

    #[test]
    fn error_message_prefers_error_lines() {
        let lines = vec![
            "WARNING: meh".to_string(),
            "ERROR: [soundcloud] Unable to extract client id".to_string(),
        ];
        assert_eq!(
            error_message(&lines, Some(1)),
            "ERROR: [soundcloud] Unable to extract client id"
        );
        assert_eq!(
            error_message(&[], Some(2)),
            "yt-dlp exited with code 2 and printed no error"
        );
    }
}
