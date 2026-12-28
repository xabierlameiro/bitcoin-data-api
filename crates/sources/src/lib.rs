//! One module per upstream. Each has the request it sends and a pure function
//! from the answer to the item, so a recorded answer can be replayed.

pub mod binance;
pub mod binance_options;
pub mod bls;
pub mod coinalyze;
pub mod coingecko;
pub mod coinmetrics;
pub mod cryptoetf;
pub mod ecb;
pub mod federal_reserve;
pub mod gdelt;
mod html;
pub mod mempool_space;
pub mod national_bank_of_ukraine;
pub mod new_york_fed;
pub mod treasury;

use std::time::Duration;

use reqwest::redirect::Policy;
use reqwest::{Client, RequestBuilder};
use serde::de::DeserializeOwned;
use thiserror::Error;

const TIMEOUT: Duration = Duration::from_secs(10);
const USER_AGENT: &str = concat!("bitcoin-data-api/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Error)]
pub enum SourceError {
    /// Without the URL: a source may take its key as a parameter.
    #[error("the request failed: {0}")]
    Request(reqwest::Error),
    #[error("unusable answer: {0}")]
    Unusable(&'static str),
    #[error("not the expected JSON: {0}")]
    Json(#[from] serde_json::Error),
}

impl From<reqwest::Error> for SourceError {
    fn from(error: reqwest::Error) -> Self {
        Self::Request(error.without_url())
    }
}

/// No answer is read past this. The largest is a file of 9 MB.
const LARGEST: usize = 32 * 1024 * 1024;
const REDIRECTS: usize = 3;

pub fn client() -> Result<Client, SourceError> {
    Ok(Client::builder()
        .user_agent(USER_AGENT)
        .https_only(true)
        .redirect(Policy::limited(REDIRECTS))
        .timeout(TIMEOUT)
        .build()?)
}

async fn body(request: RequestBuilder) -> Result<Vec<u8>, SourceError> {
    let mut response = request.send().await?.error_for_status()?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > LARGEST {
            return Err(SourceError::Unusable("the answer is too large"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

async fn answer<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, SourceError> {
    Ok(serde_json::from_slice(&body(request).await?)?)
}

/// An answer that is not JSON.
async fn page(request: RequestBuilder) -> Result<String, SourceError> {
    Ok(String::from_utf8_lossy(&body(request).await?).into_owned())
}
