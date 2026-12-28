//! The price every five minutes and the last finished day.

use domain::collected::{DailyBar, PriceSnapshot};
use jiff::Timestamp;
use reqwest::Client;
use sources::{SourceError, binance, coingecko};
use store::{Dynamo, Table, expires_in_days};

use crate::keys::Keys;
use crate::{Item, Report, SNAPSHOT_DAYS};

/// What the upstreams answered. The delta is a detail of the snapshot, so a
/// snapshot without it is still written.
pub struct Collected {
    pub snapshot: Result<PriceSnapshot, SourceError>,
    pub volume_delta: Result<f64, SourceError>,
    pub daily_bar: Result<DailyBar, SourceError>,
}

pub async fn fetch(client: &Client, keys: &Keys) -> Collected {
    let (snapshot, volume_delta, daily_bar) = tokio::join!(
        coingecko::fetch(client, keys.get("COINGECKO_API_KEY")),
        binance::fetch_volume_delta(client),
        binance::fetch_daily_bar(client),
    );
    Collected {
        snapshot,
        volume_delta,
        daily_bar,
    }
}

/// The items to store, by source. What failed goes to the report.
pub fn items(
    collected: Collected,
    now: Timestamp,
    report: &mut Report,
) -> Result<Vec<(&'static str, Item)>, serde_json::Error> {
    let volume_delta = report.kept("binance_futures", collected.volume_delta);
    let mut items = Vec::new();
    if let Some(snapshot) = report.kept("coingecko", collected.snapshot) {
        let snapshot = PriceSnapshot {
            cvd_24h_btc: volume_delta,
            ..snapshot
        };
        let expires = expires_in_days(now, SNAPSHOT_DAYS);
        items.push((
            "coingecko",
            Item::new(Table::Prices, &snapshot, Some(expires))?,
        ));
    }
    // Kept for ever: the moving averages reach back 350 days.
    if let Some(bar) = report.kept("binance_spot", collected.daily_bar) {
        items.push(("binance_spot", Item::new(Table::DailyBars, &bar, None)?));
    }
    Ok(items)
}

pub async fn run(
    client: &Client,
    keys: &Keys,
    store: &Dynamo,
) -> Result<Report, serde_json::Error> {
    let mut report = Report::default();
    let collected = fetch(client, keys).await;
    for (name, item) in items(collected, Timestamp::now(), &mut report)? {
        report.write(store, name, &item).await;
    }
    Ok(report)
}
