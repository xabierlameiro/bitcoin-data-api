//! Asks a model once a day where the price is going, with the figures on the page.

use std::time::{Duration, Instant};

use domain::claims::check_forecast;
use domain::collected::{FORECASTS, stamp};
use domain::prediction::{Context, Forecast, PROMPT_VERSION, SYSTEM};
use jiff::Timestamp;
use serde::Serialize;
use store::{Dynamo, Store, Table, WriteError};
use thiserror::Error;
use uuid::Uuid;

use crate::bedrock::{Answer, AskError, Model, Question, without_fence};
use crate::{Item, Report};

/// It takes about ten seconds.
const TIMEOUT: Duration = Duration::from_secs(80);
/// Unless `PREDICTION_MODEL_ID` says another: its id starts with the region.
pub const MODEL_ID: &str = "eu.anthropic.claude-sonnet-4-5-20250929-v1:0";
const MODEL_NAME: &str = "Claude Sonnet 4.5";
const MAX_TOKENS: i32 = 4096;
const TEMPERATURE: f64 = 0.3;

#[derive(Debug, Error)]
pub enum PredictError {
    #[error("there is no price")]
    NoPrice,
    #[error(transparent)]
    Ask(#[from] AskError),
    #[error("the answer is not a forecast: {0}")]
    Answer(#[from] serde_json::Error),
    #[error("the answer has a target, a reason or a risk that cannot be")]
    Invalid,
    #[error(transparent)]
    Write(#[from] WriteError),
}

#[derive(Serialize)]
struct Prediction<'a> {
    pk: &'static str,
    id: String,
    model: ModelUse<'a>,
    prompt_version: &'static str,
    #[serde(flatten)]
    forecast: Forecast,
    data_snapshot_at: &'a str,
    created_at: String,
    baseline_price_usd: f64,
    raw_response: &'a str,
    input_snapshot: &'a Context,
}

#[derive(Serialize)]
struct ModelUse<'a> {
    model_id: &'a str,
    provider: &'static str,
    model_name: &'a str,
    max_tokens: i32,
    temperature: f64,
    input_tokens_used: Option<i32>,
    output_tokens_used: Option<i32>,
    latency_ms: u64,
}

pub fn question(context: &Context) -> Question {
    Question {
        system: SYSTEM,
        prompt: context.prompt(),
        max_tokens: MAX_TOKENS,
        temperature: TEMPERATURE as f32,
    }
}

/// The item to store. What the model says against its own figures is left out of
/// the lists and stays in `raw_response`.
pub fn item(
    model_id: &str,
    context: &Context,
    answer: &Answer,
    latency: Duration,
    now: Timestamp,
) -> Result<Item, PredictError> {
    let mut forecast: Forecast = serde_json::from_str(without_fence(&answer.text))?;
    if !forecast.is_valid(context.price_usd) {
        return Err(PredictError::Invalid);
    }
    for claim in check_forecast(&mut forecast, context) {
        tracing::warn!(?claim, "the model contradicts its figures");
    }
    let created_at = stamp(now);
    let prediction = Prediction {
        pk: FORECASTS,
        id: Uuid::new_v5(
            &Uuid::NAMESPACE_URL,
            format!("PREDICTION {created_at}").as_bytes(),
        )
        .to_string(),
        model: ModelUse {
            model_id,
            provider: "anthropic",
            model_name: if model_id == MODEL_ID {
                MODEL_NAME
            } else {
                model_id
            },
            max_tokens: MAX_TOKENS,
            temperature: TEMPERATURE,
            input_tokens_used: answer.input_tokens,
            output_tokens_used: answer.output_tokens,
            latency_ms: u64::try_from(latency.as_millis()).unwrap_or(u64::MAX),
        },
        prompt_version: PROMPT_VERSION,
        forecast,
        data_snapshot_at: &context.snapshot_at,
        created_at,
        baseline_price_usd: context.price_usd,
        raw_response: &answer.text,
        input_snapshot: context,
    };
    // Kept for ever: it is settled when its time comes.
    Ok(Item::new(Table::Predictions, &prediction, None)?)
}

/// `snapshots` are the real tables in a shadow run too, so that both sides are
/// given the same figures.
pub async fn context(snapshots: &Dynamo) -> Result<Context, PredictError> {
    let inputs = Store::Dynamo(snapshots.clone()).inputs().await;
    Context::new(&inputs, Timestamp::now()).ok_or(PredictError::NoPrice)
}

pub fn model(config: &aws_config::SdkConfig, id: Option<String>) -> Model {
    Model::new(config, id.unwrap_or_else(|| MODEL_ID.to_owned()), TIMEOUT)
}

/// A failure is an error and not a line in the report: there is one run a day,
/// and Lambda tries again the ones that end in error.
pub async fn run(
    model: &Model,
    store: &Dynamo,
    snapshots: &Dynamo,
) -> Result<Report, PredictError> {
    let context = context(snapshots).await?;
    let asked_at = Instant::now();
    let answer = model.ask(question(&context)).await?;
    let item = item(
        &model.id,
        &context,
        &answer,
        asked_at.elapsed(),
        Timestamp::now(),
    )?;
    store.put(item.table, &item.body, item.expires).await?;
    Ok(Report {
        written: vec!["prediction"],
        failed: Vec::new(),
    })
}
