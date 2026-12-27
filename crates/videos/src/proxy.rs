//! Passes a video's bytes on to the web view.
//!
//! The addresses yt-dlp finds only answer the connection they were found on,
//! and the backend is the program that found them, so it fetches them (the
//! web view may go out another way, through a VPN). It asks for a piece at a
//! time, as downloads do, since YouTube slows one long request down.

use axum::body::Body;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use murmur_core::http::error;

use crate::resolve::Stream;

const PIECE: u64 = 4 * 1024 * 1024;

/// A piece the server has started to send.
struct Piece {
    res: reqwest::Response,
    total: u64,
    kind: Option<header::HeaderValue>,
}

async fn piece(http: &reqwest::Client, s: &Stream, from: u64, to: u64) -> anyhow::Result<Piece> {
    let mut req = http.get(&s.url);
    for (k, v) in &s.headers {
        if !k.eq_ignore_ascii_case("range") {
            req = req.header(k, v);
        }
    }
    let res = req
        .header(header::RANGE, format!("bytes={from}-{to}"))
        .send()
        .await?;
    if res.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        anyhow::bail!("the video server answered {}", res.status());
    }
    let total = res
        .headers()
        .get(header::CONTENT_RANGE)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.rsplit_once('/'))
        .and_then(|(_, t)| t.parse().ok())
        .ok_or_else(|| anyhow::anyhow!("the video server didn't say how long the file is"))?;
    let kind = res.headers().get(header::CONTENT_TYPE).cloned();
    Ok(Piece { res, total, kind })
}

/// Whether YouTube refused the address, so that asking it again is no use.
pub fn refused(e: &anyhow::Error) -> bool {
    format!("{e:#}").contains("answered 403")
}

/// What's called when an address is refused.
pub type OnRefused = std::sync::Arc<dyn Fn() + Send + Sync>;

/// Whether the address answers. Not every new one does.
pub async fn opens(http: &reqwest::Client, s: &Stream) -> bool {
    piece(http, s, 0, 1).await.is_ok()
}

/// `bytes=a-` or `bytes=a-b`, which is what media elements ask for.
pub fn range(h: &str) -> Option<(u64, Option<u64>)> {
    let (a, b) = h.strip_prefix("bytes=")?.split_once('-')?;
    let from = a.parse().ok()?;
    let to = match b {
        "" => None,
        b => Some(b.parse().ok().filter(|t| *t >= from)?),
    };
    Some((from, to))
}

pub async fn serve(
    http: reqwest::Client,
    s: Stream,
    headers: &HeaderMap,
    on_refused: OnRefused,
) -> Response {
    let asked = match headers.get(header::RANGE) {
        None => None,
        Some(h) => match h.to_str().ok().and_then(range) {
            Some(r) => Some(r),
            None => return StatusCode::RANGE_NOT_SATISFIABLE.into_response(),
        },
    };
    let (from, to) = asked.unwrap_or((0, None));
    let last = to.unwrap_or(u64::MAX).min(from.saturating_add(PIECE - 1));
    let first = match piece(&http, &s, from, last).await {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("videos: {e:#}");
            if refused(&e) {
                on_refused();
            }
            return error(StatusCode::BAD_GATEWAY, "couldn't get the video");
        }
    };
    let total = first.total;
    let end = to.unwrap_or(u64::MAX).min(total.saturating_sub(1));
    if from > end {
        return StatusCode::RANGE_NOT_SATISFIABLE.into_response();
    }
    let kind = first
        .kind
        .clone()
        .unwrap_or_else(|| header::HeaderValue::from_static("video/mp4"));
    // Passed on as it arrives: the player starts on the first of a piece, not
    // after the last.
    let body = futures_util::stream::try_unfold(
        (Some(first.res), from, from, http, s),
        move |(mut open, mut began, mut at, http, s)| {
            let on_refused = on_refused.clone();
            async move {
                loop {
                    if let Some(mut res) = open.take() {
                        if let Some(b) = res.chunk().await.map_err(std::io::Error::other)? {
                            at += b.len() as u64;
                            return Ok::<_, std::io::Error>(Some((
                                b,
                                (Some(res), began, at, http, s),
                            )));
                        }
                        if at == began {
                            return Err(std::io::Error::other("the video server sent nothing"));
                        }
                    }
                    if at > end {
                        return Ok(None);
                    }
                    began = at;
                    let next = piece(&http, &s, at, end.min(at + PIECE - 1))
                        .await
                        .map_err(|e| {
                            if refused(&e) {
                                on_refused();
                            }
                            std::io::Error::other(e)
                        })?;
                    open = Some(next.res);
                }
            }
        },
    );
    let mut res = Response::new(Body::from_stream(body));
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, kind);
    h.insert(
        header::ACCEPT_RANGES,
        header::HeaderValue::from_static("bytes"),
    );
    h.insert(header::CONTENT_LENGTH, (end - from + 1).into());
    if asked.is_some() {
        if let Ok(v) = format!("bytes {from}-{end}/{total}").parse() {
            h.insert(header::CONTENT_RANGE, v);
        }
        *res.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    res
}

/// Saves a whole stream to a file, a piece at a time.
pub async fn save(
    http: &reqwest::Client,
    s: &Stream,
    to: &std::path::Path,
    most: u64,
) -> anyhow::Result<()> {
    use tokio::io::AsyncWriteExt;
    // A new file only: nothing that's already there is written over.
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .await?;
    let (mut at, mut total) = (0, 1);
    while at < total {
        let p = piece(http, s, at, at + PIECE - 1).await?;
        total = p.total;
        let bytes = p.res.bytes().await?;
        if total > most || bytes.is_empty() {
            anyhow::bail!("the file is too big, or came out empty");
        }
        at += bytes.len() as u64;
        file.write_all(&bytes).await?;
    }
    file.flush().await?;
    Ok(())
}
