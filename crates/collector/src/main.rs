//! Runs on Lambda, or once on this machine with `collector price`, `onchain`,
//! `options`, `macro`, `news` or `institutional`, which prints the items and
//! stores nothing. `collector prediction` prints what the model would be asked.

use std::collections::HashMap;
use std::sync::Arc;

use collector::bedrock::Model;
use collector::classifier::Classifier;
use collector::keys::Keys;
use collector::prediction::PredictError;
use collector::{
    Domain, Item, Report, Request, economy, institutional, news, onchain, options, prediction,
    price,
};
use domain::collected::LastKnown;
use jiff::Timestamp;
use lambda_runtime::{
    Error, LambdaEvent, service_fn,
    tracing::{init_default_subscriber, init_default_subscriber_with_writer},
};
use store::Dynamo;
use thiserror::Error as ThisError;

#[derive(Debug, ThisError)]
enum StartError {
    #[error("{0} is not set")]
    MissingVariable(&'static str),
    #[error("usage: collector price|onchain|options|macro|news|institutional|prediction")]
    Usage,
}

struct Collector {
    client: reqwest::Client,
    keys: Keys,
    store: Dynamo,
    /// Where the closes, the last ETF balances and what the prediction needs are
    /// read. The same tables, unless a new version is being tried on others.
    history: Dynamo,
    classifier: Classifier,
    predictor: Model,
}

impl Collector {
    async fn run(&self, domain: Domain) -> Result<Report, Error> {
        let report = match domain {
            Domain::Price => price::run(&self.client, &self.keys, &self.store).await?,
            Domain::Onchain => {
                onchain::run(&self.client, &self.keys, &self.store, &self.history).await?
            }
            Domain::Options => options::run(&self.client, &self.store).await?,
            Domain::Macro => {
                economy::run(&self.client, &self.keys, &self.store, &self.history).await?
            }
            Domain::News => news::run(&self.client, &self.classifier, &self.store).await?,
            Domain::Institutional => {
                institutional::run(&self.client, &self.keys, &self.store, &self.history).await?
            }
            Domain::Prediction => {
                prediction::run(&self.predictor, &self.store, &self.history).await?
            }
        };
        tracing::info!(?domain, ?report, "run complete");
        Ok(report)
    }
}

fn variable(name: &'static str) -> Result<String, StartError> {
    std::env::var(name).map_err(|_| StartError::MissingVariable(name))
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    if std::env::var_os("AWS_LAMBDA_RUNTIME_API").is_none() {
        // The items go to the standard output, so the log cannot.
        init_default_subscriber_with_writer(std::io::stderr);
        let client = sources::client()?;
        return match print_once(&client).await {
            Err(error) if error.is::<StartError>() || error.is::<PredictError>() => {
                eprintln!("{error}");
                std::process::exit(1);
            }
            result => result,
        };
    }
    init_default_subscriber();
    let client = sources::client()?;

    let config = aws_config::load_from_env().await;
    let tables = variable("DYNAMODB_TABLE_PREFIX")?;
    let history = std::env::var("HISTORY_TABLE_PREFIX").unwrap_or_else(|_| tables.clone());
    let collector = Arc::new(Collector {
        client,
        keys: Keys::load(&config, &variable("API_KEYS_SECRET_ID")?).await?,
        store: Dynamo::new(&config, tables),
        history: Dynamo::new(&config, history),
        classifier: Classifier::new(&config, variable("NEWS_MODEL_ID")?),
        predictor: prediction::model(&config, std::env::var("PREDICTION_MODEL_ID").ok()),
    });
    lambda_runtime::run(service_fn(move |event: LambdaEvent<Request>| {
        let collector = Arc::clone(&collector);
        async move { collector.run(event.payload.domain).await }
    }))
    .await
}

/// Without keys, which these sources do not need, and without the closes in the
/// store, so the figures that come from them are left out. The headlines are not
/// classified.
async fn print_once(client: &reqwest::Client) -> Result<(), Error> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let (keys, now, mut report) = (Keys::default(), Timestamp::now(), Report::default());
    let items: Vec<Item> = match arguments.as_slice() {
        [domain] if domain == "price" => {
            let collected = price::fetch(client, &keys, 1).await;
            let items = price::items(collected, now, &mut report)?;
            items.into_iter().map(|(_, item)| item).collect()
        }
        [domain] if domain == "onchain" => {
            let collected = onchain::fetch(client, &keys).await;
            let item = onchain::item(collected, &[], now, &mut report)?;
            item.into_iter().collect()
        }
        [domain] if domain == "options" => {
            let items = options::items(options::fetch(client).await, now, &mut report)?;
            items.into_iter().map(|(_, item)| item).collect()
        }
        [domain] if domain == "macro" => {
            let collected = economy::fetch(client, &keys, now).await;
            let item = economy::item(collected, &[], LastKnown::default(), now, &mut report)?;
            item.into_iter().collect()
        }
        [domain] if domain == "news" => {
            let fetched = sources::gdelt::fetch(client).await;
            let articles = report.kept("gdelt", fetched).unwrap_or_default();
            news::items(news::drafts(articles, &[], now), HashMap::new(), "", now)?
        }
        [domain] if domain == "institutional" => {
            let collected = institutional::fetch(client, &keys, now).await;
            let item = institutional::item(collected, Some(None), now, &mut report)?;
            item.into_iter().collect()
        }
        [domain] if domain == "prediction" => {
            let config = aws_config::load_from_env().await;
            let snapshots = Dynamo::new(&config, variable("DYNAMODB_TABLE_PREFIX")?);
            let context = prediction::context(&snapshots).await;
            println!("{}", context?.prompt());
            return Ok(());
        }
        _ => return Err(StartError::Usage.into()),
    };
    for item in items {
        println!("{}", serde_json::to_string_pretty(&item.body)?);
    }
    Ok(())
}
