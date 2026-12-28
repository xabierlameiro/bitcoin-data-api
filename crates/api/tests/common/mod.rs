// Each test file uses its own part of this.
#![allow(dead_code)]

use std::path::PathBuf;

use api::service::Service;
use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use axum::{body::Body, http::Request};
use http_body_util::BodyExt;
use serde_json::Value;
use store::Fixture;
use tower::ServiceExt;

pub const TOKEN: &str = "a-token-that-is-only-used-in-these-tests";

pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

/// The moment the fixtures are set in.
pub const FIXTURE_NOW: &str = "2026-12-22T15:20:00Z";

pub fn router(store: Fixture) -> axum::Router {
    router_at(store, FIXTURE_NOW)
}

pub fn router_at(store: Fixture, now: &str) -> axum::Router {
    let service = Service::at(store, now.parse().unwrap());
    api::router(service, api::Token::new(TOKEN.to_owned()).unwrap())
}

pub async fn get(router: &axum::Router, path: &str, authorization: &str) -> (StatusCode, Vec<u8>) {
    let request = Request::get(path)
        .header(AUTHORIZATION, authorization)
        .body(Body::empty())
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, body.into())
}

pub async fn snapshot(name: &str) -> Value {
    snapshot_at(name, FIXTURE_NOW).await
}

pub async fn snapshot_at(name: &str, now: &str) -> Value {
    let router = router_at(Fixture::open(&fixture(name)).unwrap(), now);
    let (status, body) = get(&router, "/v1/snapshot", &format!("Bearer {TOKEN}")).await;
    assert_eq!(status, StatusCode::OK);
    serde_json::from_slice(&body).unwrap()
}
