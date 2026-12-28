//! HTTP routes, mounted under `/api/layout`.

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, State as Shared};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use murmur_core::http::error;
use serde_json::json;

use crate::{Layout, State};

/// Far more than hundreds of saved layouts take.
const MAX_BYTES: usize = 512 * 1024;

pub fn router(l: Layout) -> Router {
    Router::new()
        .route("/", get(read).put(keep))
        .layer(DefaultBodyLimit::max(MAX_BYTES))
        .with_state(l)
}

/// `GET /api/layout`: `{"layout": {"current": {}, "saved": []}}`, or null when
/// none was kept yet.
async fn read(Shared(l): Shared<Layout>) -> Response {
    match l.state() {
        Ok(s) => Json(json!({ "layout": s })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `PUT /api/layout {"current": {}, "saved": []}`: takes the place of what was kept.
async fn keep(Shared(l): Shared<Layout>, b: Result<Json<State>, JsonRejection>) -> Response {
    let Json(b) = match b {
        Ok(b) => b,
        Err(e) => {
            return error(
                e.status(),
                format!("expected {{\"current\": {{}}, \"saved\": []}}: {e}"),
            )
        }
    };
    match l.keep(&b) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::Request;
    use murmur_core::Database;
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;

    async fn read_all(app: &Router) -> Value {
        let got = app
            .clone()
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(got.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(got.into_body(), 4096).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    async fn write(app: &Router, body: String) -> StatusCode {
        let req = Request::put("/")
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap();
        app.clone().oneshot(req).await.unwrap().status()
    }

    #[tokio::test]
    async fn keeps_what_it_is_given_and_refuses_the_rest() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let app = router(Layout::start_with(db));
        assert_eq!(read_all(&app).await, json!({ "layout": null }));

        let state = json!({
            "current": { "zones": { "columns": ["panel.page"] }, "hidden": [] },
            "saved": [{ "id": 1, "name": "Evening" }],
        });
        assert_eq!(write(&app, state.to_string()).await, StatusCode::NO_CONTENT);
        for bad in ["[]", "{}", r#"{"current":{},"saved":[1]}"#, "nope"] {
            assert!(write(&app, bad.into()).await.is_client_error(), "{bad}");
        }
        let huge = json!({ "current": { "x": "a".repeat(MAX_BYTES) }, "saved": [] });
        assert_eq!(
            write(&app, huge.to_string()).await,
            StatusCode::PAYLOAD_TOO_LARGE
        );
        assert_eq!(read_all(&app).await, json!({ "layout": state }));
    }
}
