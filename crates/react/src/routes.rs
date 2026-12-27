//! HTTP routes, mounted under `/api/react`.

use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use murmur_core::http::error;

use crate::{Change, React};

pub fn router(r: React) -> Router {
    Router::new()
        .route("/", get(read))
        .route("/settings", put(change))
        .with_state(r)
}

async fn read(State(r): State<React>) -> Response {
    Json(r.settings()).into_response()
}

/// `PUT /api/react/settings {"enabled": true, "strength": "subtle", "rumble": false}`, any of them.
async fn change(State(r): State<React>, b: Result<Json<Change>, JsonRejection>) -> Response {
    let Json(b) = match b {
        Ok(b) => b,
        Err(e) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("expected {{\"enabled\": true, \"strength\": \"subtle|normal|strong\", \"rumble\": false}}: {e}"),
            )
        }
    };
    match r.update(b) {
        Ok(s) => Json(s).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::Request;
    use murmur_core::Database;
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn put_then_get_and_bad_values_refused() {
        let r = React::start_with(Arc::new(Database::open_in_memory().unwrap()));
        let app = router(r);
        let put_req = |body: &str| {
            Request::put("/settings")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap()
        };
        let ok = app
            .clone()
            .oneshot(put_req(r#"{"strength":"strong"}"#))
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        let bad = app
            .clone()
            .oneshot(put_req(r#"{"strength":"loud"}"#))
            .await
            .unwrap();
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
        let got = app
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let bytes = axum::body::to_bytes(got.into_body(), 1024).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["strength"], "strong");
        assert_eq!(v["enabled"], true);
    }
}
