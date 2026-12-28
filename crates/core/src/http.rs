//! Request guard for the local server.
//!
//! The server listens on 127.0.0.1 only, but a web page open in the user's
//! browser can still send requests to localhost. This guard stops that:
//! - the `Host` header must name this server (blocks DNS rebinding);
//! - a request that carries an `Origin` header must come from an allowed origin
//!   (blocks cross-site requests from any website);
//! - every request must carry the key the app and the backend share
//!   ([`AppKey`]). A browser extension can fake the two above, not this;
//! - the one exception is Murmur's own browser extension, which never gets that
//!   key. A request from an extension's origin, or with [`EXTENSION_KEY`], goes
//!   to the [`Gate`], which lets through the few things a connected extension
//!   may do. With no gate it's refused.
//!
//! The app's key comes in one of three ways, and is taken off the request here, so
//! no route, log line or saved address ever has it:
//! - the [`KEY_HEADER`] header, with the whole key: any request;
//! - [`KEY_PARAM`] in the address, with the half that may only read: a GET, for
//!   pictures, video and event streams, which can't send a header;
//! - for a WebSocket, which can't either and whose messages change things, the
//!   whole key among the protocols it asks for ([`KEY_PROTOCOL`]).
//!
//! The desktop app's own origins are always allowed. For an allowed origin
//! the guard also answers CORS preflights and adds the CORS headers, so the
//! app's web view can read responses and the event stream.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::app_key::{same, AppKey};

/// The header that carries the whole key.
pub const KEY_HEADER: &str = "x-murmur-key";
/// The part of an address that carries the half that may only read.
pub const KEY_PARAM: &str = "murmur_key";
/// A WebSocket asks for the protocols `murmur` and `murmur-key.<whole key>`;
/// the answer names only the first.
pub const PROTOCOL: &str = "murmur";
pub const KEY_PROTOCOL: &str = "murmur-key.";
/// The `code` of an answer to a request with no key or a wrong one, so the app
/// can tell that it has to read the key again.
pub const NO_KEY: &str = "app_key";

/// The header a connected browser extension sends its own key in. Never the
/// app's: this one only opens what the [`Gate`] allows.
pub const EXTENSION_KEY: &str = "x-murmur-extension";

/// Whether an origin is a browser extension's.
pub fn is_extension_origin(origin: &str) -> bool {
    origin.starts_with("chrome-extension://")
}

/// Decides what a browser extension may do (the extension module).
pub trait Gate: Send + Sync {
    /// Whether this request may go through. `origin` is missing on GETs.
    fn admit(
        &self,
        origin: Option<&str>,
        key: Option<&str>,
        method: &Method,
        path: &str,
    ) -> Result<(), &'static str>;

    /// A request it let through, other than a GET, has succeeded.
    fn done(&self, path: &str);
}

/// Origins of the Murmur desktop app's web view: `http://tauri.localhost` on
/// Windows, `tauri://localhost` on macOS and Linux. Always allowed.
pub const APP_ORIGINS: &[&str] = &[
    "http://tauri.localhost",
    "https://tauri.localhost",
    "tauri://localhost",
];

#[derive(Clone)]
pub struct Guard {
    hosts: Arc<Vec<String>>,
    origins: Arc<Vec<String>>,
    key: AppKey,
    gate: Option<Arc<dyn Gate>>,
}

impl Guard {
    pub fn new(port: u16, allowed_origins: &[String], key: AppKey) -> Guard {
        Guard {
            key,
            gate: None,
            hosts: Arc::new(vec![
                format!("127.0.0.1:{port}"),
                format!("localhost:{port}"),
            ]),
            origins: Arc::new(
                APP_ORIGINS
                    .iter()
                    .map(|o| o.to_string())
                    .chain(
                        allowed_origins
                            .iter()
                            .map(|o| o.trim_end_matches('/').to_ascii_lowercase()),
                    )
                    .collect(),
            ),
        }
    }

    pub fn with_gate(mut self, gate: Option<Arc<dyn Gate>>) -> Guard {
        self.gate = gate;
        self
    }

    /// Whether the request is addressed here and comes from somewhere that may
    /// ask at all. `Extension` is only a claim: the gate decides.
    fn check(&self, req: &Request) -> Result<Caller, &'static str> {
        let host = req
            .headers()
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .map(|h| h.to_ascii_lowercase());
        match host {
            Some(h) if self.hosts.contains(&h) => {}
            _ => {
                return Err("this server only answers requests addressed to 127.0.0.1 or localhost")
            }
        }
        match origin_of(req) {
            Some(o) if self.origins.contains(&o) => Ok(Caller::App),
            Some(o) if is_extension_origin(&o) => Ok(Caller::Extension),
            Some(_) => Err("requests from this origin are not allowed"),
            // Chrome leaves the origin off an extension's GETs.
            None if req.headers().contains_key(EXTENSION_KEY) => Ok(Caller::Extension),
            None => Ok(Caller::App),
        }
    }

    /// Runs a browser extension's request, if the gate lets it through. The
    /// answer has no CORS headers: an extension with access to this address
    /// needs none, and nothing else should be able to read it.
    async fn extension(&self, req: Request, next: Next) -> Response {
        let allowed = match &self.gate {
            Some(gate) => {
                let key = req.headers().get(EXTENSION_KEY);
                gate.admit(
                    origin_of(&req).as_deref(),
                    key.map(|k| k.to_str().unwrap_or("")),
                    req.method(),
                    req.uri().path(),
                )
                .map(|()| gate)
            }
            None => Err("browser extensions are not allowed"),
        };
        let gate = match allowed {
            Ok(gate) => gate,
            Err(msg) => return refused(StatusCode::FORBIDDEN, &req, msg, None),
        };
        let changed = (req.method() != Method::GET).then(|| req.uri().path().to_string());
        let res = next.run(req).await;
        if let Some(path) = changed.filter(|_| res.status().is_success()) {
            gate.done(&path);
        }
        res
    }
}

/// Who a request says it comes from.
enum Caller {
    /// The desktop app or a program on this computer: it has to show the key.
    App,
    Extension,
}

fn origin_of(req: &Request) -> Option<String> {
    let origin = req.headers().get(header::ORIGIN)?.to_str().unwrap_or("");
    Some(origin.trim_end_matches('/').to_ascii_lowercase())
}

/// What a request brought to show it's from the app.
struct Shown {
    /// The whole key, from the header or a WebSocket's protocols.
    whole: Option<String>,
    /// The half from the address.
    address: Option<String>,
    websocket: bool,
}

/// Takes every form of the key off the request.
fn take_key(req: &mut Request) -> Shown {
    let websocket = req.headers().contains_key(header::UPGRADE);
    let address = take_from_address(req.uri_mut());
    let headers = req.headers_mut();
    let whole = headers
        .remove(KEY_HEADER)
        .and_then(|v| v.to_str().ok().map(String::from))
        .or_else(|| take_from_protocols(headers));
    Shown {
        whole,
        address,
        websocket,
    }
}

fn take_from_address(uri: &mut Uri) -> Option<String> {
    let query = uri.query()?;
    let mut key = None;
    let rest: Vec<&str> = query
        .split('&')
        .filter(|p| match p.split_once('=') {
            Some((KEY_PARAM, v)) => {
                key = Some(v.to_string());
                false
            }
            _ => true,
        })
        .collect();
    key.as_ref()?;
    let mut clean = uri.path().to_string();
    if !rest.is_empty() {
        clean = format!("{clean}?{}", rest.join("&"));
    }
    let mut parts = std::mem::take(uri).into_parts();
    // Pieces of an address that was fine make one that's fine.
    parts.path_and_query = clean.parse().ok();
    *uri = Uri::from_parts(parts).unwrap_or_default();
    key
}

fn take_from_protocols(headers: &mut HeaderMap) -> Option<String> {
    let asked = headers
        .remove(header::SEC_WEBSOCKET_PROTOCOL)?
        .to_str()
        .ok()?
        .to_string();
    asked
        .split(',')
        .find_map(|p| p.trim().strip_prefix(KEY_PROTOCOL))
        .map(String::from)
}

impl Guard {
    fn has_key(&self, shown: &Shown, method: &Method) -> bool {
        if let Some(k) = &shown.whole {
            return same(k, self.key.whole());
        }
        let only_reads = matches!(*method, Method::GET | Method::HEAD) && !shown.websocket;
        only_reads
            && shown
                .address
                .as_ref()
                .is_some_and(|k| same(k, self.key.address()))
    }

    /// An answer that sends the web view on to another address here (a cover
    /// that search has to find) takes the key along: the browser doesn't.
    fn keep_key_on_redirect(&self, res: &mut Response) {
        let to = res
            .headers()
            .get(header::LOCATION)
            .and_then(|l| l.to_str().ok())
            .filter(|l| res.status().is_redirection() && l.starts_with('/') && !l.starts_with("//"))
            .map(|l| {
                let and = if l.contains('?') { '&' } else { '?' };
                format!("{l}{and}{KEY_PARAM}={}", self.key.address())
            });
        if let Some(to) = to.and_then(|t| HeaderValue::from_str(&t).ok()) {
            res.headers_mut().insert(header::LOCATION, to);
        }
    }
}

fn refused(status: StatusCode, req: &Request, msg: &str, code: Option<&str>) -> Response {
    // Only the path: the rest of the address may say more than a log should.
    tracing::warn!(path = req.uri().path(), reason = msg, "rejected request");
    let body = match code {
        Some(c) => serde_json::json!({ "error": msg, "code": c }),
        None => serde_json::json!({ "error": msg }),
    };
    (status, Json(body)).into_response()
}

fn preflight() -> Response {
    let mut r = StatusCode::NO_CONTENT.into_response();
    let h = r.headers_mut();
    h.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE"),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("content-type, x-murmur-key"),
    );
    h.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static("600"),
    );
    r
}

pub async fn guard(State(g): State<Guard>, mut req: Request, next: Next) -> Response {
    let shown = take_key(&mut req);
    match g.check(&req) {
        Err(msg) => return refused(StatusCode::FORBIDDEN, &req, msg, None),
        Ok(Caller::Extension) => return g.extension(req, next).await,
        Ok(Caller::App) => {}
    }
    // Past the check, any Origin present is an allowed one.
    let origin = req.headers().get(header::ORIGIN).cloned();
    let asks_first = origin.is_some()
        && req.method() == Method::OPTIONS
        && req
            .headers()
            .contains_key(header::ACCESS_CONTROL_REQUEST_METHOD);
    let mut res = if asks_first {
        // The browser's question before a request can't carry the key, and the
        // answer says nothing about the library.
        preflight()
    } else if !g.has_key(&shown, req.method()) {
        refused(
            StatusCode::UNAUTHORIZED,
            &req,
            "only the Murmur app can use this server",
            Some(NO_KEY),
        )
    } else {
        let mut res = next.run(req).await;
        if shown.address.is_some() {
            g.keep_key_on_redirect(&mut res);
        }
        // A browser drops a WebSocket that asked for protocols and got none.
        if shown.websocket && res.status() == StatusCode::SWITCHING_PROTOCOLS {
            res.headers_mut().insert(
                header::SEC_WEBSOCKET_PROTOCOL,
                HeaderValue::from_static(PROTOCOL),
            );
        }
        res
    };
    if let Some(origin) = origin {
        let h = res.headers_mut();
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        h.append(header::VARY, HeaderValue::from_static("origin"));
    }
    res
}

/// A JSON error body: `{"error": "..."}`.
pub fn error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(serde_json::json!({ "error": msg.into() }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::routing::get;
    use tower::ServiceExt;

    fn key() -> AppKey {
        AppKey::parse(&"0123456789abcdef".repeat(4)).unwrap()
    }

    fn app() -> axum::Router {
        app_with(None)
    }

    fn app_with(gate: Option<Arc<dyn Gate>>) -> axum::Router {
        axum::Router::new()
            .route(
                "/x",
                get(|uri: Uri| async move { uri.to_string() }).post(|| async { "ok" }),
            )
            .route(
                "/moved",
                get(|| async { axum::response::Redirect::temporary("/x?a=1") }),
            )
            .route(
                "/away",
                get(|| async { axum::response::Redirect::temporary("https://i.ytimg.com/x.jpg") }),
            )
            .layer(axum::middleware::from_fn_with_state(
                Guard::new(8643, &["http://localhost:1420/".into()], key()).with_gate(gate),
                guard,
            ))
    }

    fn req(method: Method, origin: Option<&str>) -> Request {
        let mut b = Request::builder()
            .method(method)
            .uri("/x")
            .header("host", "127.0.0.1:8643")
            .header(KEY_HEADER, key().whole());
        if let Some(o) = origin {
            b = b.header("origin", o);
        }
        b.body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn desktop_app_origin_is_allowed_with_cors_headers() {
        for origin in ["http://tauri.localhost", "tauri://localhost"] {
            let r = app().oneshot(req(Method::GET, Some(origin))).await.unwrap();
            assert_eq!(r.status(), StatusCode::OK, "{origin}");
            assert_eq!(r.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], origin);
        }
    }

    #[tokio::test]
    async fn configured_origin_is_allowed() {
        let r = app()
            .oneshot(req(Method::GET, Some("http://localhost:1420")))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn preflight_is_answered_for_allowed_origins_only() {
        let pre = |origin: &str| {
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/x")
                .header("host", "127.0.0.1:8643")
                .header("origin", origin)
                .header("access-control-request-method", "POST")
                .body(Body::empty())
                .unwrap()
        };
        let r = app().oneshot(pre("http://tauri.localhost")).await.unwrap();
        assert_eq!(r.status(), StatusCode::NO_CONTENT);
        assert!(r.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS]
            .to_str()
            .unwrap()
            .contains("content-type"));
        let r = app().oneshot(pre("https://evil.example")).await.unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn other_origins_are_refused_without_cors_headers() {
        let r = app()
            .oneshot(req(Method::GET, Some("https://evil.example")))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN);
        assert!(!r
            .headers()
            .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
    }

    #[tokio::test]
    async fn no_origin_gets_no_cors_headers() {
        let r = app().oneshot(req(Method::GET, None)).await.unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        assert!(!r
            .headers()
            .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
    }

    /// A request with nothing but what's given: no key unless it's in there.
    async fn ask(method: Method, uri: &str, headers: &[(&str, String)]) -> Response {
        let mut b = Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "127.0.0.1:8643");
        for (k, v) in headers {
            b = b.header(*k, v);
        }
        app().oneshot(b.body(Body::empty()).unwrap()).await.unwrap()
    }

    #[tokio::test]
    async fn without_the_key_even_the_apps_own_origin_is_refused() {
        let app_origin = ("origin", "http://tauri.localhost".to_string());
        for method in [Method::GET, Method::POST] {
            for headers in [vec![], vec![app_origin.clone()]] {
                let r = ask(method.clone(), "/x", &headers).await;
                assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
            }
        }
        // The app can read why.
        let r = ask(Method::GET, "/x", &[app_origin]).await;
        assert_eq!(
            r.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
            "http://tauri.localhost"
        );
        let body = axum::body::to_bytes(r.into_body(), 1000).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["code"], NO_KEY);
        let wrong = (KEY_HEADER, "0".repeat(64));
        let r = ask(Method::GET, "/x", &[wrong]).await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    }

    const EXTENSION: &str = "chrome-extension://abcdefghijklmnopabcdefghijklmnop";

    /// Lets a request with the key "mine" read /x and nothing else.
    struct ReadX;
    impl Gate for ReadX {
        fn admit(
            &self,
            _: Option<&str>,
            key: Option<&str>,
            method: &Method,
            path: &str,
        ) -> Result<(), &'static str> {
            let ok = key == Some("mine") && method == Method::GET && path == "/x";
            ok.then_some(()).ok_or("no")
        }
        fn done(&self, _: &str) {}
    }

    #[tokio::test]
    async fn an_extension_is_refused_without_a_gate_even_with_the_key() {
        for method in [Method::GET, Method::POST] {
            let r = app().oneshot(req(method, Some(EXTENSION))).await.unwrap();
            assert_eq!(r.status(), StatusCode::FORBIDDEN);
        }
        let r = ask(Method::GET, "/x", &[(EXTENSION_KEY, "mine".into())]).await;
        assert_eq!(r.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn an_extension_only_gets_what_the_gate_allows() {
        let ask = |method: Method, path: &str, headers: &[(&str, &str)]| {
            let mut b = Request::builder()
                .method(method)
                .uri(path)
                .header("host", "127.0.0.1:8643");
            for (k, v) in headers {
                b = b.header(*k, *v);
            }
            app_with(Some(Arc::new(ReadX))).oneshot(b.body(Body::empty()).unwrap())
        };
        let mine = (EXTENSION_KEY, "mine");
        let from = ("origin", EXTENSION);
        // Its own key is enough: it's never asked for the app's.
        for headers in [vec![mine], vec![mine, from]] {
            let r = ask(Method::GET, "/x", &headers).await.unwrap();
            assert_eq!(r.status(), StatusCode::OK);
            assert!(!r
                .headers()
                .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
        }
        for (method, path, headers) in [
            (Method::POST, "/x", vec![mine, from]),
            (Method::GET, "/moved", vec![mine]),
            (Method::GET, "/x", vec![(EXTENSION_KEY, "other")]),
            (Method::GET, "/x", vec![from]),
        ] {
            let r = ask(method, path, &headers).await.unwrap();
            assert_eq!(r.status(), StatusCode::FORBIDDEN, "{path} {headers:?}");
        }
        // Passing for the app or a program takes the app's key.
        for headers in [vec![], vec![mine, ("origin", "http://tauri.localhost")]] {
            let r = ask(Method::GET, "/x", &headers).await.unwrap();
            assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
        }
    }

    #[tokio::test]
    async fn an_address_can_only_read_and_its_key_goes_no_further() {
        let half = key().address().to_string();
        let uri = format!("/x?a=1&{KEY_PARAM}={half}&b=%20");
        let r = ask(Method::GET, &uri, &[]).await;
        assert_eq!(r.status(), StatusCode::OK);
        let seen = axum::body::to_bytes(r.into_body(), 1000).await.unwrap();
        assert_eq!(seen, "/x?a=1&b=%20");
        let r = ask(Method::POST, &uri, &[]).await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
        // Nor does the half work as the whole, or a wrong half.
        let r = ask(Method::POST, "/x", &[(KEY_HEADER, half)]).await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
        let r = ask(Method::GET, &format!("/x?{KEY_PARAM}="), &[]).await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_redirect_here_keeps_the_key_and_one_elsewhere_never_gets_it() {
        let half = key().address().to_string();
        let to = |r: Response| r.headers()[header::LOCATION].to_str().unwrap().to_string();
        let r = ask(Method::GET, &format!("/moved?{KEY_PARAM}={half}"), &[]).await;
        assert_eq!(to(r), format!("/x?a=1&{KEY_PARAM}={half}"));
        let r = ask(Method::GET, &format!("/away?{KEY_PARAM}={half}"), &[]).await;
        assert_eq!(to(r), "https://i.ytimg.com/x.jpg");
    }

    #[tokio::test]
    async fn a_socket_needs_the_whole_key() {
        let upgrade = ("upgrade", "websocket".to_string());
        let uri = format!("/x?{KEY_PARAM}={}", key().address());
        let r = ask(Method::GET, &uri, std::slice::from_ref(&upgrade)).await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
        let asked = format!("{PROTOCOL}, {KEY_PROTOCOL}{}", key().whole());
        let r = ask(
            Method::GET,
            "/x",
            &[upgrade, ("sec-websocket-protocol", asked)],
        )
        .await;
        assert_eq!(r.status(), StatusCode::OK);
    }
}
