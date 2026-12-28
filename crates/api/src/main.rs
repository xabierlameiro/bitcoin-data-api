//! Runs on Lambda, or on this machine:
//!
//! - `api` serves DynamoDB with your AWS credentials.
//! - `api --fixture FILE` serves a file. No AWS account needed.

use std::path::PathBuf;

use api::service::Service;
use api::{Token, router};
use lambda_http::tracing::init_default_subscriber;
use store::{Dynamo, Fixture, Store};
use thiserror::Error;

const LOCAL_ADDRESS: &str = "127.0.0.1:8787";
const LOCAL_TOKEN: &str = "local-development-token-not-a-secret";

#[derive(Debug, Error)]
enum StartError {
    #[error("{0} is not set")]
    MissingVariable(&'static str),
    #[error("the API token could not be read from Secrets Manager")]
    Secret,
    #[error("the API token is shorter than 32 characters")]
    WeakToken,
    #[error("usage: api [--fixture FILE]")]
    Usage,
}

fn variable(name: &'static str) -> Result<String, StartError> {
    std::env::var(name).map_err(|_| StartError::MissingVariable(name))
}

/// The secret holds the token and nothing else.
async fn token_from_secret(config: &aws_config::SdkConfig) -> Result<Token, StartError> {
    let secret = aws_sdk_secretsmanager::Client::new(config)
        .get_secret_value()
        .secret_id(variable("API_TOKEN_SECRET_ID")?)
        .send()
        .await
        .map_err(|error| {
            tracing::error!(code = ?error.as_service_error().map(|error| error.meta().code()), "secret not read");
            StartError::Secret
        })?;
    let token = secret.secret_string.ok_or(StartError::Secret)?;
    Token::new(token).ok_or(StartError::WeakToken)
}

fn fixture_argument() -> Result<Option<PathBuf>, StartError> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.as_slice() {
        [] => Ok(None),
        [flag, path] if flag == "--fixture" => Ok(Some(path.into())),
        _ => Err(StartError::Usage),
    }
}

#[tokio::main]
async fn main() -> Result<(), lambda_http::Error> {
    init_default_subscriber();
    if let Some(path) = fixture_argument()? {
        let store = Store::Fixture(Fixture::open(&path)?);
        return serve_locally(Service::new(store, None)).await;
    }

    let config = aws_config::load_from_env().await;
    let store = Store::Dynamo(Dynamo::new(&config, variable("DYNAMODB_TABLE_PREFIX")?));
    let service = Service::new(store, Some(reqwest::Client::new()));
    if std::env::var_os("AWS_LAMBDA_RUNTIME_API").is_none() {
        return serve_locally(service).await;
    }
    let token = token_from_secret(&config).await?;
    lambda_http::run(router(service, token)).await
}

async fn serve_locally(service: Service) -> Result<(), lambda_http::Error> {
    let token = std::env::var("API_TOKEN").unwrap_or_else(|_| LOCAL_TOKEN.to_owned());
    let token = Token::new(token).ok_or(StartError::WeakToken)?;
    let listener = tokio::net::TcpListener::bind(LOCAL_ADDRESS).await?;
    tracing::info!("listening on http://{LOCAL_ADDRESS}");
    axum::serve(listener, router(service, token)).await?;
    Ok(())
}
