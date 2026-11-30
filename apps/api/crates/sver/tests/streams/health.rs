//! Readiness follows the database; liveness never touches it.
use super::{Env, chat::call};
use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::postgres::PgPoolOptions;
use std::{net::SocketAddr, time::Duration};
use sver::App;
use tower::ServiceExt;
/// `call` always goes through the healthy app; this sends the same kind of request to another.
async fn probe(app: &App, path: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("GET")
        .uri(path)
        .header("origin", &app.config.origin)
        .extension(ConnectInfo(
            "127.0.0.1:12345".parse::<SocketAddr>().unwrap(),
        ))
        .body(Body::empty())
        .unwrap();
    let router = sver::router(app.clone());
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}
pub async fn exercise(e: &Env) {
    let (status, body) = call(e, "GET", "/api/ready", None, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ready");
    // A lazy pool builds without connecting, and nothing listens on port 1: every query fails.
    let mut down = e.app.clone();
    down.db = PgPoolOptions::new()
        .acquire_timeout(Duration::from_secs(1))
        .connect_lazy("postgres://sver@127.0.0.1:1/none")
        .unwrap();
    let (status, body) = probe(&down, "/api/ready").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["status"], "unavailable");
    // Exactly one key: no error text and no database details reach the caller.
    assert_eq!(body.as_object().unwrap().len(), 1);
    // Liveness answers even with the database gone.
    let (status, body) = probe(&down, "/api/health").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
}
