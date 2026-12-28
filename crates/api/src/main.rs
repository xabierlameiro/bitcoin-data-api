//! Runs on Lambda, or on this machine:
//!
//! - `api` serves DynamoDB with your AWS credentials, and asks for the token in
//!   `API_TOKEN`.
//! - `api --database FILE` serves the SQLite file of a collector, with that token.
//! - `api --fixture FILE` serves a file. No AWS account needed.

use std::path::PathBuf;

use api::service::Service;
use api::{Token, fear_and_greed, router};
use lambda_http::tracing::init_default_subscriber;
use store::{Dynamo, Fixture, Sqlite, Store};
use thiserror::Error;

const LOCAL_ADDRESS: &str = "127.0.0.1:8787";
/// Only for a fixture.
const LOCAL_TOKEN: &str = "local-development-token-not-a-secret";

#[derive(Debug, Error)]
enum StartError {
    #[error("{0} is not set")]
    MissingVariable(&'static str),
    #[error("the API token could not be read from Secrets Manager")]
    Secret,
    #[error("the API token is shorter than 32 characters")]
    WeakToken,
    #[error("{LOCAL_ADDRESS} is not free: {0}")]
    Address(std::io::Error),
    #[error("the fixture has no price")]
    NoMoment,
    #[error("usage: api [--database FILE | --fixture FILE]")]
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

enum Origin {
    Tables,
    Database(PathBuf),
    Fixture(PathBuf),
}

fn origin() -> Result<Origin, StartError> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.as_slice() {
        [] => Ok(Origin::Tables),
        [flag, path] if flag == "--database" => Ok(Origin::Database(path.into())),
        [flag, path] if flag == "--fixture" => Ok(Origin::Fixture(path.into())),
        _ => Err(StartError::Usage),
    }
}

#[tokio::main]
async fn main() -> Result<(), lambda_http::Error> {
    init_default_subscriber();
    run().await.inspect_err(|error| {
        if error.is::<StartError>() {
            eprintln!("{error}");
            std::process::exit(1);
        }
    })
}

async fn run() -> Result<(), lambda_http::Error> {
    match origin()? {
        Origin::Tables => serve_tables().await,
        Origin::Database(path) => {
            let token = variable("API_TOKEN")?;
            let store = Store::Sqlite(Sqlite::open(&path)?);
            serve_locally(Service::new(store, fear_and_greed::client()?), token).await
        }
        Origin::Fixture(path) => {
            let fixture = Fixture::open(&path)?;
            let moment = fixture.moment().ok_or(StartError::NoMoment)?;
            serve_locally(Service::at(fixture, moment), LOCAL_TOKEN.to_owned()).await
        }
    }
}

async fn serve_tables() -> Result<(), lambda_http::Error> {
    let is_local = std::env::var_os("AWS_LAMBDA_RUNTIME_API").is_none();
    // Before anything is read.
    let local_token = is_local.then(|| variable("API_TOKEN")).transpose()?;
    let config = aws_config::load_from_env().await;
    let store = Store::Dynamo(Dynamo::new(&config, variable("DYNAMODB_TABLE_PREFIX")?));
    let service = Service::new(store, fear_and_greed::client()?);
    if let Some(token) = local_token {
        return serve_locally(service, token).await;
    }
    let token = token_from_secret(&config).await?;
    lambda_http::run(router(service, token)).await
}

async fn serve_locally(service: Service, token: String) -> Result<(), lambda_http::Error> {
    let token = Token::new(token).ok_or(StartError::WeakToken)?;
    let listener = tokio::net::TcpListener::bind(LOCAL_ADDRESS)
        .await
        .map_err(StartError::Address)?;
    tracing::info!("listening on http://{LOCAL_ADDRESS}");
    axum::serve(listener, router(service, token)).await?;
    Ok(())
}
