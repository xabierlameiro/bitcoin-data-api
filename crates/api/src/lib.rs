//! `GET /v1/snapshot` and `GET /v1/health`.

pub mod fear_and_greed;
pub mod service;

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use subtle::ConstantTimeEq;

use crate::service::Service;

/// The contract, as committed in `schema/`.
pub fn snapshot_schema() -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(
        &schemars::generate::SchemaSettings::draft2020_12()
            .for_serialize()
            .into_generator()
            .into_root_schema_for::<domain::snapshot::Snapshot>(),
    )
}

const MIN_TOKEN_LENGTH: usize = 32;

/// The token callers must send. Too short a one cannot be built.
pub struct Token(String);

impl Token {
    pub fn new(token: String) -> Option<Self> {
        (token.len() >= MIN_TOKEN_LENGTH).then_some(Self(token))
    }

    fn is_sent_in(&self, headers: &HeaderMap) -> bool {
        headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.as_bytes().strip_prefix(b"Bearer "))
            .is_some_and(|sent| sent.ct_eq(self.0.as_bytes()).into())
    }
}

struct App {
    service: Service,
    token: Token,
}

pub fn router(service: Service, token: Token) -> Router {
    Router::new()
        .route("/v1/snapshot", get(snapshot))
        .route("/v1/health", get(|| async { StatusCode::NO_CONTENT }))
        .with_state(Arc::new(App { service, token }))
}

async fn snapshot(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    if !app.token.is_sent_in(&headers) {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
        )
            .into_response();
    }
    match app.service.snapshot().await {
        Some(body) => (
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "private, max-age=30"),
            ],
            body,
        )
            .into_response(),
        None => (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::CACHE_CONTROL, "no-store")],
        )
            .into_response(),
    }
}
