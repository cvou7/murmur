//! The app's key, for tests that aren't about it.

use axum::extract::Request;
use axum::http::HeaderValue;
use murmur_core::{http::KEY_HEADER, AppKey};

pub fn key() -> AppKey {
    AppKey::parse(&"0123456789abcdef".repeat(4)).unwrap()
}

/// The server as the desktop app sees it: every request carries the key.
pub fn as_app(router: axum::Router) -> axum::Router {
    axum::Router::new()
        .fallback_service(router)
        .layer(axum::middleware::map_request(|mut r: Request| async move {
            let key = HeaderValue::from_str(key().whole()).unwrap();
            r.headers_mut().insert(KEY_HEADER, key);
            r
        }))
}
