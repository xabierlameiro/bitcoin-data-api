//! Runs on Lambda, or on this machine:
//!
//! - `collector --database FILE price onchain` stores those domains in a SQLite
//!   file. Only the prediction and the classes of the headlines need AWS.
//! - `collector price` prints the items and stores nothing. `collector prediction`
//!   prints what the model would be asked, from DynamoDB.

use std::collections::HashMap;
use std::path::Path;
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
use store::{Dynamo, Sqlite, Store};
use thiserror::Error as ThisError;

#[derive(Debug, ThisError)]
enum StartError {
    #[error("{0} is not set")]
    MissingVariable(&'static str),
    #[error(
        "usage: collector [--database FILE] price|onchain|options|macro|news|institutional|prediction"
    )]
    Usage,
}

/// An error and not a report, so that Lambda tries again and the alarm counts it.
#[derive(Debug, ThisError)]
#[error("nothing was stored; failed: {}", .0.join(", "))]
struct NothingStored(Vec<&'static str>);

struct Collector {
    client: reqwest::Client,
    keys: Keys,
    store: Store,
    classifier: Option<Classifier>,
    predictor: Option<Model>,
}

impl Collector {
    async fn run(&self, domain: Domain) -> Result<Report, Error> {
        let report = match domain {
            Domain::Price => price::run(&self.client, &self.keys, &self.store).await?,
            Domain::Onchain => onchain::run(&self.client, &self.keys, &self.store).await?,
            Domain::Options => options::run(&self.client, &self.store).await?,
            Domain::Macro => economy::run(&self.client, &self.keys, &self.store).await?,
            Domain::News => news::run(&self.client, self.classifier.as_ref(), &self.store).await?,
            Domain::Institutional => {
                institutional::run(&self.client, &self.keys, &self.store).await?
            }
            Domain::Prediction => {
                let model = self.predictor.as_ref().ok_or(StartError::Usage)?;
                prediction::run(model, &self.store).await?
            }
        };
        if report.is_lost() {
            return Err(NothingStored(report.failed).into());
        }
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
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        let result = match arguments.as_slice() {
            [flag, file, domains @ ..] if flag == "--database" => {
                store_once(client, file.as_ref(), domains).await
            }
            _ => print_once(&client, &arguments).await,
        };
        return match result {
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
    let collector = Arc::new(Collector {
        client,
        keys: Keys::load(&config, &variable("API_KEYS_SECRET_ID")?).await?,
        store: Store::Dynamo(Dynamo::new(&config, tables)),
        classifier: Some(Classifier::new(&config, variable("NEWS_MODEL_ID")?)),
        predictor: Some(predictor(&config)),
    });
    lambda_runtime::run(service_fn(move |event: LambdaEvent<Request>| {
        let collector = Arc::clone(&collector);
        async move { collector.run(event.payload.domain).await }
    }))
    .await
}

fn predictor(config: &aws_config::SdkConfig) -> Model {
    prediction::model(config, std::env::var("PREDICTION_MODEL_ID").ok())
}

/// One domain after the other. One that fails does not stop the rest.
async fn store_once(client: reqwest::Client, file: &Path, domains: &[String]) -> Result<(), Error> {
    let domains = domains
        .iter()
        .map(|domain| serde_json::from_value(domain.as_str().into()))
        .collect::<Result<Vec<Domain>, _>>()
        .map_err(|_| StartError::Usage)?;
    if domains.is_empty() {
        return Err(StartError::Usage.into());
    }
    let news_model = std::env::var("NEWS_MODEL_ID").ok();
    let config = if news_model.is_some() || domains.contains(&Domain::Prediction) {
        Some(aws_config::load_from_env().await)
    } else {
        None
    };
    let collector = Collector {
        client,
        keys: Keys::from_environment(),
        store: Store::Sqlite(Sqlite::open(file)?),
        classifier: config
            .as_ref()
            .zip(news_model)
            .map(|(config, model)| Classifier::new(config, model)),
        predictor: config.as_ref().map(predictor),
    };
    let mut result = Ok(());
    for domain in domains {
        if let Err(error) = collector.run(domain).await {
            tracing::error!(?domain, %error, "run failed");
            result = Err(error);
        }
    }
    result
}

/// Without keys, which these sources do not need, and without the closes in the
/// store, so the figures that come from them are left out. The headlines are not
/// classified.
async fn print_once(client: &reqwest::Client, arguments: &[String]) -> Result<(), Error> {
    let (keys, now, mut report) = (Keys::default(), Timestamp::now(), Report::default());
    let items: Vec<Item> = match arguments {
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
            let tables = variable("DYNAMODB_TABLE_PREFIX")?;
            let store = Store::Dynamo(Dynamo::new(&config, tables));
            let context = prediction::context(&store).await;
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
