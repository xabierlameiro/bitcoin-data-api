//! Funding of the perpetual and the option chain, every hour.

use domain::collected::FundingRate;
use jiff::Timestamp;
use reqwest::Client;
use sources::binance_options::{self, Mark};
use sources::{SourceError, binance};
use store::{Dynamo, Table, expires_in_days};

use crate::{Item, Report, SNAPSHOT_DAYS};

pub struct Collected {
    pub funding: Result<FundingRate, SourceError>,
    pub marks: Result<Vec<Mark>, SourceError>,
}

pub async fn fetch(client: &Client) -> Collected {
    let (funding, marks) = tokio::join!(
        binance::fetch_funding(client),
        binance_options::fetch_marks(client),
    );
    Collected { funding, marks }
}

/// The items to store, by source. What failed goes to the report.
pub fn items(
    collected: Collected,
    now: Timestamp,
    report: &mut Report,
) -> Result<Vec<(&'static str, Item)>, serde_json::Error> {
    let expires = Some(expires_in_days(now, SNAPSHOT_DAYS));
    let mut items = Vec::new();
    if let Some(funding) = report.kept("binance_funding", collected.funding) {
        let item = Item::new(Table::Options, &funding, expires)?;
        items.push(("binance_funding", item));
    }
    let snapshot = collected
        .marks
        .and_then(|marks| binance_options::snapshot(&marks, now));
    if let Some(snapshot) = report.kept("binance_options", snapshot) {
        for (figure, value) in [
            ("implied_volatility", snapshot.implied_volatility_30d),
            ("skew", snapshot.skew_25d_1m_pct),
        ] {
            if value.is_none() {
                tracing::error!(figure, "the chain does not reach 30 days");
                report.failed.push(figure);
            }
        }
        let item = Item::with_nulls(Table::Options, &snapshot, expires)?;
        items.push(("binance_options", item));
    }
    Ok(items)
}

pub async fn run(client: &Client, store: &Dynamo) -> Result<Report, serde_json::Error> {
    let mut report = Report::default();
    let collected = fetch(client).await;
    for (name, item) in items(collected, Timestamp::now(), &mut report)? {
        report.write(store, name, &item).await;
    }
    Ok(report)
}
