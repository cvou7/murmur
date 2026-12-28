//! A second way to run SoundCloud's list requests when yt-dlp can't look up
//! names itself.
//!
//! yt-dlp makes those requests with curl (SoundCloud refuses them unless
//! they look like a browser's), and curl does its own DNS lookups. Behind a
//! VPN that leaves yt-dlp out of the tunnel (ProtonVPN's split tunneling)
//! the lookups time out, while the system's own resolver keeps answering. So
//! the backend lends yt-dlp a proxy on 127.0.0.1 that does the lookup the
//! system's way. It only tunnels to SoundCloud on port 443, the encryption
//! stays between yt-dlp and SoundCloud, and it lasts as long as the one run.

use std::ffi::OsString;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

/// Shorter than yt-dlp's own 20 seconds, so a blocked lookup gives way
/// sooner. A lookup that works takes milliseconds.
const DIRECT_SOCKET_TIMEOUT: &str = "10";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HEAD: usize = 8 * 1024;

/// Runs a SoundCloud listing: directly, or through the proxy once curl has
/// failed to look a name up. `proxy_first` remembers which one worked, so
/// the wait for the lookup to fail happens once per run of the app.
pub async fn run<F, Fut>(
    args: Vec<OsString>,
    proxy_first: &AtomicBool,
    yt_dlp: F,
) -> anyhow::Result<Value>
where
    F: Fn(Vec<OsString>) -> Fut,
    Fut: Future<Output = anyhow::Result<Value>>,
{
    let direct = with_options(&args, ["--socket-timeout", DIRECT_SOCKET_TIMEOUT]);
    if proxy_first.load(Ordering::Relaxed) {
        let proxied = match through_proxy(&args, &yt_dlp).await {
            Ok(v) => return Ok(v),
            Err(e) => e,
        };
        // The VPN may have changed since; the usual way gets a turn.
        tracing::warn!("SoundCloud listing through the lookup proxy failed: {proxied:#}");
        let v = yt_dlp(direct).await?;
        proxy_first.store(false, Ordering::Relaxed);
        return Ok(v);
    }
    match yt_dlp(direct).await {
        Err(e) if lookup_failed(&format!("{e:#}")) => {
            tracing::warn!("yt-dlp couldn't look SoundCloud up, trying through the backend: {e:#}");
            let v = through_proxy(&args, &yt_dlp).await?;
            proxy_first.store(true, Ordering::Relaxed);
            Ok(v)
        }
        other => other,
    }
}

/// curl's words for a name it couldn't look up.
fn lookup_failed(error: &str) -> bool {
    error.contains("Resolving timed out") || error.contains("Could not resolve host")
}

/// `args` with an option and its value put first, ahead of the `--`.
fn with_options(args: &[OsString], option: [&str; 2]) -> Vec<OsString> {
    option
        .into_iter()
        .map(OsString::from)
        .chain(args.iter().cloned())
        .collect()
}

async fn through_proxy<F, Fut>(args: &[OsString], yt_dlp: &F) -> anyhow::Result<Value>
where
    F: Fn(Vec<OsString>) -> Fut,
    Fut: Future<Output = anyhow::Result<Value>>,
{
    let proxy = Proxy::start().await?;
    yt_dlp(with_options(args, ["--proxy", &proxy.url])).await
}

/// Stops listening, and drops its tunnels, when dropped.
struct Proxy {
    url: String,
    task: JoinHandle<()>,
}

impl Proxy {
    async fn start() -> std::io::Result<Proxy> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let url = format!("http://{}", listener.local_addr()?);
        let task = tokio::spawn(async move {
            let mut tunnels = JoinSet::new();
            loop {
                match listener.accept().await {
                    Ok((client, _)) => {
                        tunnels.spawn(async move {
                            if let Err(e) = tunnel(client).await {
                                tracing::debug!("SoundCloud lookup proxy: {e}");
                            }
                        });
                    }
                    Err(e) => {
                        tracing::warn!("SoundCloud lookup proxy stopped: {e}");
                        break;
                    }
                }
            }
        });
        Ok(Proxy { url, task })
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The host a request's first line asks to be tunnelled to, if it's one of
/// SoundCloud's on port 443.
fn allowed_host(head: &str) -> Option<&str> {
    let mut words = head.lines().next()?.split(' ');
    if words.next()? != "CONNECT" {
        return None;
    }
    let host = words.next()?.strip_suffix(":443")?;
    let plain = host
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
    let lower = host.to_ascii_lowercase();
    let theirs = ["soundcloud.com", "sndcdn.com"]
        .iter()
        .any(|d| lower == *d || lower.ends_with(&format!(".{d}")));
    (plain && theirs).then_some(host)
}

async fn tunnel(mut client: TcpStream) -> std::io::Result<()> {
    let mut head = Vec::new();
    let mut buf = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = client.read(&mut buf).await?;
        if n == 0 || head.len() + n > MAX_HEAD {
            return Ok(());
        }
        head.extend_from_slice(&buf[..n]);
    }
    let text = String::from_utf8_lossy(&head);
    let Some(host) = allowed_host(&text) else {
        return client.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n").await;
    };
    let server = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host, 443))).await;
    let Ok(Ok(mut server)) = server else {
        return client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
    };
    client
        .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
        .await?;
    tokio::io::copy_bidirectional(&mut client, &mut server).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const TIMED_OUT: &str = "Failed to perform, curl: (28) Resolving timed out after 10000 ms";

    /// A yt-dlp whose direct runs fail with `direct`, noting each run.
    async fn listing(
        flag: &AtomicBool,
        direct: Option<&'static str>,
        runs: &Mutex<Vec<bool>>,
    ) -> anyhow::Result<Value> {
        let args = vec![OsString::from("--"), OsString::from("url")];
        run(args, flag, |a| {
            let proxied = a[0] == "--proxy";
            runs.lock().unwrap().push(proxied);
            assert_eq!(a[a.len() - 2..], ["--", "url"]);
            async move {
                match direct {
                    Some(e) if !proxied => anyhow::bail!(e),
                    _ => Ok(Value::Null),
                }
            }
        })
        .await
    }

    #[tokio::test]
    async fn a_blocked_lookup_goes_through_the_proxy_and_is_remembered() {
        let (flag, runs) = (AtomicBool::new(false), Mutex::new(Vec::new()));
        listing(&flag, Some(TIMED_OUT), &runs).await.unwrap();
        listing(&flag, Some(TIMED_OUT), &runs).await.unwrap();
        assert_eq!(*runs.lock().unwrap(), [false, true, true]);
    }

    #[tokio::test]
    async fn other_failures_and_working_lookups_stay_direct() {
        let (flag, runs) = (AtomicBool::new(false), Mutex::new(Vec::new()));
        assert!(listing(&flag, Some("HTTP Error 404"), &runs).await.is_err());
        listing(&flag, None, &runs).await.unwrap();
        assert_eq!(*runs.lock().unwrap(), [false, false]);
    }

    #[test]
    fn only_soundcloud_on_443_is_tunnelled() {
        let ask = |line: &str| allowed_host(&format!("{line}\r\n\r\n")).map(str::to_string);
        for host in ["soundcloud.com", "api-v2.soundcloud.com", "a-v2.sndcdn.com"] {
            assert_eq!(ask(&format!("CONNECT {host}:443 HTTP/1.1")).unwrap(), host);
        }
        for line in [
            "CONNECT example.com:443 HTTP/1.1",
            "CONNECT evilsoundcloud.com:443 HTTP/1.1",
            "CONNECT soundcloud.com.example.com:443 HTTP/1.1",
            "CONNECT soundcloud.com:80 HTTP/1.1",
            "CONNECT user@soundcloud.com:443 HTTP/1.1",
            "GET http://soundcloud.com/ HTTP/1.1",
        ] {
            assert_eq!(ask(line), None, "{line}");
        }
    }

    #[tokio::test]
    async fn the_proxy_turns_other_sites_away() {
        let proxy = Proxy::start().await.unwrap();
        let address = proxy.url.trim_start_matches("http://");
        let mut client = TcpStream::connect(address).await.unwrap();
        client
            .write_all(b"CONNECT example.com:443 HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        let mut answer = String::new();
        client.read_to_string(&mut answer).await.unwrap();
        assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    }
}
