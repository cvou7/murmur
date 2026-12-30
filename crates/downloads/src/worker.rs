//! Download workers: take queued jobs and run yt-dlp for them.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use murmur_core::files;
use murmur_core::names::{SourceNames, ARTIST_JOIN};
use murmur_core::other_copy;
use murmur_core::process::hide_window;
use murmur_core::tracks::{self, NewTrack};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Command;

use crate::cleanup;
use crate::jobs::{self, stage, Job};
use crate::ytdlp::{self, Line, ToolPaths};
use crate::Downloads;

const INFO_TIMEOUT: Duration = Duration::from_secs(180);
/// A stuck download (no output at all) is stopped after this long.
const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
const PROGRESS_EVERY: Duration = Duration::from_millis(500);

pub async fn run(d: Downloads, n: usize) {
    loop {
        let claimed = jobs::claim_next(&d.inner.db.conn());
        match claimed {
            Ok(Some(job)) => {
                let id = job.id;
                d.publish(job.clone());
                let result = process(&d, job).await;
                let finished = {
                    let conn = d.inner.db.conn();
                    match result {
                        Ok(job) => Ok(job),
                        Err(msg) => {
                            tracing::warn!(job = id, error = %msg, "download failed");
                            // A site change? A newer yt-dlp may fix it for the retry.
                            if let Some(t) = crate::tools::locate(&d.inner.cfg, &d.inner.tools) {
                                d.inner.tools.yt_dlp_failed(&t.yt_dlp, &msg);
                            }
                            jobs::fail(&conn, id, &msg)
                        }
                    }
                };
                match finished {
                    Ok(job) => d.publish(job),
                    Err(e) => tracing::error!(job = id, "could not record job result: {e}"),
                }
                let _ = tokio::fs::remove_file(info_path(&d, id)).await;
                // Only Murmur's own work folder for this job.
                let _ = tokio::fs::remove_dir_all(staging_path(&d, id)).await;
            }
            Ok(None) => {
                // Woken by a new job, or check again after a while anyway.
                let _ =
                    tokio::time::timeout(Duration::from_secs(30), d.inner.wake.notified()).await;
            }
            Err(e) => {
                tracing::error!(worker = n, "could not read the job queue: {e}");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

fn info_path(d: &Downloads, id: i64) -> PathBuf {
    d.inner.work_dir.join(format!("job-{id}.info.json"))
}

/// Where yt-dlp saves the song first: Murmur's own work folder, outside the
/// library, so yt-dlp never sees (or re-tags) a file already in the library.
fn staging_path(d: &Downloads, id: i64) -> PathBuf {
    d.inner.work_dir.join("incoming").join(format!("job-{id}"))
}

fn db_err(e: rusqlite::Error) -> String {
    format!("database error: {e}")
}

/// Runs one job to the end. `Err` is the message stored on the failed job.
async fn process(d: &Downloads, job: Job) -> Result<Job, String> {
    let tools = d.tool_paths().await.ok_or_else(|| {
        format!(
            "Downloads can't run until these are fixed: {}",
            d.tool_report().problems.join(" ")
        )
    })?;

    // Step 1: metadata only, to learn the song's ID before downloading.
    let (info_value, info, copy_from) = match fetch_info(&tools, &job.url).await {
        Ok(v) => {
            let info = ytdlp::parse_info(&v)?;
            (v, info, None)
        }
        Err(e) if other_copy::is_age_restricted(&e) => {
            let (v, info, place) = from_copy(d, &tools, &job.url).await?;
            (v, info, Some(place))
        }
        Err(e) => return Err(e),
    };
    if let Some(place) = copy_from {
        let job = jobs::set_copy_from(&d.inner.db.conn(), job.id, place).map_err(db_err)?;
        d.publish(job);
    }
    let job = jobs::set_info(
        &d.inner.db.conn(),
        job.id,
        &info.source,
        &info.source_id,
        &info.title,
    )
    .map_err(db_err)?;
    d.publish(job.clone());

    // Another link to the same song may be downloading right now. Let it finish.
    loop {
        let earlier = jobs::earlier_active_for_source(
            &d.inner.db.conn(),
            job.id,
            &info.source,
            &info.source_id,
        )
        .map_err(db_err)?;
        if earlier.is_none() {
            break;
        }
        if job.stage.as_deref() != Some(stage::WAITING) {
            if let Ok(j) = jobs::set_stage(&d.inner.db.conn(), job.id, stage::WAITING) {
                d.publish(j);
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    // The archive: one track per (source, source_id), whatever the URL looked
    // like. A streaming-only entry (added from search) is downloaded and gets
    // its file in place.
    let source_url = info
        .webpage_url
        .as_deref()
        .and_then(|u| crate::url::clean(u).ok())
        .map(|c| c.url)
        .unwrap_or_else(|| job.url.clone());
    let existing = tracks::find_song(
        &d.inner.db.conn(),
        &info.source,
        Some(&info.source_id),
        Some(&source_url),
    )
    .map_err(db_err)?;
    let streaming_entry = match existing {
        Some(t) if t.file_path.is_some() && !t.file_missing => {
            tracing::info!(job = job.id, track = t.id, "already in the library");
            return jobs::finish(&d.inner.db.conn(), job.id, t.id, true).map_err(db_err);
        }
        other => other,
    };

    let library = &d.inner.cfg.library_dir;
    tokio::fs::create_dir_all(library).await.map_err(|e| {
        format!(
            "The library folder {} can't be created: {e}",
            library.display()
        )
    })?;
    let info_file = info_path(d, job.id);
    tokio::fs::write(&info_file, info_value.to_string())
        .await
        .map_err(|e| format!("could not save the song's metadata: {e}"))?;

    // Step 2: the download itself, into Murmur's work folder, then a copy
    // into the library under a name no other file has (core `files`).
    let staging = staging_path(d, job.id);
    // What an earlier try left may be cut off (the power went), and yt-dlp
    // would take it for finished. Only Murmur's own work folder is emptied.
    let _ = tokio::fs::remove_dir_all(&staging).await;
    tokio::fs::create_dir_all(&staging)
        .await
        .map_err(|e| format!("Murmur's work folder can't be created: {e}"))?;
    let staged = download(d, &tools, job.id, &info_file, &staging).await?;
    let file = {
        let (db, staged, dir) = (d.inner.db.clone(), staged.clone(), library.clone());
        tokio::task::spawn_blocking(move || files::place_new(&db.conn(), &staged, &dir))
            .await
            .map_err(|e| format!("moving the song into the library failed: {e}"))?
            .map_err(|e| format!("The song couldn't be saved in {}: {e}", library.display()))?
    };
    // The work copy goes before the job is marked done (only Murmur's own folder).
    let _ = tokio::fs::remove_dir_all(&staging).await;

    let format = file
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    // Clean the names: into the file's tags here, into the
    // database below. A streaming entry's "before" is what the user saw.
    let before = cleanup::Shown {
        title: Some(
            streaming_entry
                .as_ref()
                .map(|t| t.title.clone())
                .unwrap_or_else(|| info.title.clone()),
        ),
        artist: match &streaming_entry {
            Some(t) => t.artist.clone(),
            None => info.artist.clone(),
        },
    };
    // A song downloaded again after its file was deleted takes the site's
    // names afresh, cleaned by today's rules: getting fresh names is why
    // people download again. What they saw before is still recorded as the
    // "before" of the job's name changes, so it can be put back. A
    // streaming-only entry keeps the names it was added under.
    let redownload = streaming_entry
        .as_ref()
        .is_some_and(|t| t.file_path.is_some());
    let shown =
        streaming_entry
            .as_ref()
            .filter(|_| !redownload)
            .map(|t| murmur_core::names::SourceNames {
                title: t.title.clone(),
                track: None,
                artists: t.artist.clone().into_iter().collect(),
                uploader: info.names.uploader.clone(),
            });
    let (names, changes) = {
        let (file, src, db) = (file.clone(), info.names.clone(), d.inner.db.clone());
        tokio::task::spawn_blocking(move || {
            cleanup::on_download(&db.conn(), &file, &src, shown.as_ref(), before)
        })
        .await
        .map_err(|e| format!("cleaning the song's names failed: {e}"))?
    };

    let conn = d.inner.db.conn();
    let new = NewTrack {
        source: info.source.clone(),
        source_id: Some(info.source_id.clone()),
        source_url: Some(source_url),
        title: names.title.clone(),
        artist: names.artist(),
        file_path: Some(file.display().to_string()),
        format,
        raw_metadata: Some(ytdlp::raw_metadata(&info_value)),
        album: info.album.clone(),
        duration: info.duration,
        // The site's picture is kept with the song too, not only inside the
        // file, so the song still has it if the file is ever deleted.
        cover_url: info_value
            .get("thumbnail")
            .and_then(|v| v.as_str())
            .filter(|u| u.starts_with("https://"))
            .map(str::to_string),
    };
    let attach = if redownload {
        tracks::replace_file
    } else {
        tracks::attach_file
    };
    let track = match streaming_entry {
        Some(entry) => match attach(&conn, entry.id, &new) {
            // The streaming entry was removed while it downloaded: the file
            // is in the library now, so it becomes a song of its own.
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                tracks::insert_or_get(&conn, &new).map(|(t, _)| t)
            }
            r => r.and_then(|t| {
                tracks::rename(&conn, t.id, &new.title, new.artist.as_deref())
                    .map(|r| r.unwrap_or(t))
            }),
        },
        None => tracks::insert_or_get(&conn, &new).map(|(t, _)| t),
    }
    .map_err(db_err)?;
    tracks::file_downloaded(&conn, track.id).map_err(db_err)?;
    if changes.is_some() {
        jobs::set_names(&conn, job.id, changes.as_ref()).map_err(db_err)?;
    }
    tracing::info!(job = job.id, track = track.id, file = %file.display(), "downloaded");
    jobs::finish(&conn, job.id, track.id, false).map_err(db_err)
}

/// An age-restricted song's audio, from another exact copy of it. It's still
/// saved as the song asked for: its link, its id and its names.
async fn from_copy(
    d: &Downloads,
    tools: &ToolPaths,
    url: &str,
) -> Result<(Value, ytdlp::Info, &'static str), String> {
    let copies = d.copies();
    let none = || other_copy::NO_COPY.to_string();
    let id = crate::url::clean(url)
        .ok()
        .and_then(|c| c.source_id)
        .ok_or_else(none)?;
    let candidates = copies.candidates(url, &tools.yt_dlp).await.map_err(|e| {
        tracing::warn!("couldn't look for another copy: {e:#}");
        "This song is age-restricted on YouTube, and another copy couldn't be looked for just now."
            .to_string()
    })?;
    for c in candidates.into_iter().take(3) {
        let found = match fetch_info(tools, &c.url).await {
            Ok(v) => ytdlp::parse_info(&v).map(|i| (v, i)),
            Err(e) => Err(e),
        };
        let (value, mut info) = match found {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!(copy = %c.url, "that copy didn't open: {e}");
                continue;
            }
        };
        info.source = "youtube".into();
        info.source_id = id.clone();
        info.webpage_url = Some(url.to_string());
        let wanted = c.wanted;
        info.title = wanted.title.clone();
        info.artist = Some(wanted.artists.join(ARTIST_JOIN));
        info.names = SourceNames {
            title: wanted.title.clone(),
            track: None,
            artists: wanted.artists.clone(),
            uploader: None,
        };
        copies.remember(url, &c.url);
        return Ok((value, info, other_copy::place(&c.url)));
    }
    copies.nothing_for(url);
    Err(none())
}

fn command(tools: &ToolPaths, args: Vec<std::ffi::OsString>) -> Command {
    let mut cmd = Command::new(&tools.yt_dlp);
    cmd.args(args)
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    hide_window(&mut cmd);
    cmd
}

async fn fetch_info(tools: &ToolPaths, url: &str) -> Result<Value, String> {
    let child = command(tools, ytdlp::info_args(tools, url))
        .spawn()
        .map_err(|e| format!("yt-dlp could not be started: {e}"))?;
    let out = tokio::time::timeout(INFO_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| "yt-dlp took too long to read the song's details".to_string())?
        .map_err(|e| format!("yt-dlp failed: {e}"))?;
    if !out.status.success() {
        let lines: Vec<String> = String::from_utf8_lossy(&out.stderr)
            .lines()
            .map(str::to_string)
            .collect();
        return Err(ytdlp::error_message(&lines, out.status.code()));
    }
    serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("yt-dlp printed metadata that isn't valid JSON: {e}"))
}

enum Output {
    Stdout(String),
    Stderr(String),
}

fn pump(
    reader: impl AsyncRead + Unpin + Send + 'static,
    tx: tokio::sync::mpsc::Sender<Output>,
    is_err: bool,
) {
    tokio::spawn(async move {
        let mut r = BufReader::new(reader);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match r.read_until(b'\n', &mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&buf)
                        .trim_end_matches(['\r', '\n'])
                        .to_string();
                    let msg = if is_err {
                        Output::Stderr(line)
                    } else {
                        Output::Stdout(line)
                    };
                    if tx.send(msg).await.is_err() {
                        break;
                    }
                }
            }
        }
    });
}

async fn download(
    d: &Downloads,
    tools: &ToolPaths,
    id: i64,
    info_file: &Path,
    library: &Path,
) -> Result<PathBuf, String> {
    let mut child = command(tools, ytdlp::download_args(tools, info_file, library))
        .spawn()
        .map_err(|e| format!("yt-dlp could not be started: {e}"))?;
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    pump(child.stdout.take().expect("piped"), tx.clone(), false);
    pump(child.stderr.take().expect("piped"), tx, true);

    let mut file = None;
    let mut stderr: Vec<String> = Vec::new();
    let mut last_write = Instant::now() - PROGRESS_EVERY;
    let mut processing = false;
    let mut unsaved: Option<jobs::Progress> = None;
    loop {
        let msg = match tokio::time::timeout(IDLE_TIMEOUT, rx.recv()).await {
            Ok(Some(m)) => m,
            Ok(None) => break, // both pipes closed: yt-dlp is exiting
            Err(_) => {
                let _ = child.kill().await;
                return Err(format!(
                    "yt-dlp printed nothing for {} minutes and was stopped",
                    IDLE_TIMEOUT.as_secs() / 60
                ));
            }
        };
        let (line, from_stderr) = match msg {
            Output::Stdout(l) => (l, false),
            Output::Stderr(l) => (l, true),
        };
        match ytdlp::parse_line(&line) {
            Line::Progress(p) => {
                if last_write.elapsed() >= PROGRESS_EVERY {
                    last_write = Instant::now();
                    unsaved = None;
                    if let Ok(j) = jobs::set_progress(&d.inner.db.conn(), id, &p) {
                        d.publish(j);
                    }
                } else {
                    unsaved = Some(p);
                }
            }
            Line::PostProcessing => {
                if !processing {
                    processing = true;
                    // The download part is over: save its last progress line,
                    // which the throttle may have skipped.
                    if let Some(p) = unsaved.take() {
                        let _ = jobs::set_progress(&d.inner.db.conn(), id, &p);
                    }
                    if let Ok(j) = jobs::set_stage(&d.inner.db.conn(), id, stage::PROCESSING) {
                        d.publish(j);
                    }
                }
            }
            Line::File(path) => file = Some(path),
            Line::Other if from_stderr && !line.trim().is_empty() => {
                stderr.push(line);
                if stderr.len() > 200 {
                    stderr.remove(0);
                }
            }
            Line::Other => {}
        }
    }
    if let Some(p) = unsaved {
        let _ = jobs::set_progress(&d.inner.db.conn(), id, &p);
    }
    let status = child
        .wait()
        .await
        .map_err(|e| format!("yt-dlp failed: {e}"))?;
    if !status.success() {
        return Err(ytdlp::error_message(&stderr, status.code()));
    }
    let file = file.ok_or("yt-dlp finished but didn't say where it saved the file")?;
    // Relative paths are relative to the library folder.
    Ok(if file.is_absolute() {
        file
    } else {
        library.join(file)
    })
}
