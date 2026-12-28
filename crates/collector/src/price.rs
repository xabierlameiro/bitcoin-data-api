//! The price every five minutes, and the daily bars that are missing.

use domain::calendar::{days_between, utc_day};
use domain::collected::{DailyBar, PriceSnapshot};
use jiff::Timestamp;
use jiff::civil::Date;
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
    /// Oldest first.
    pub daily_bars: Result<Vec<DailyBar>, SourceError>,
}

/// The finished days since the last one stored: one every day, and all that a new
/// copy needs in its first run. The averages reach back 500 days.
fn missing_days(last: Option<Date>, today: Date) -> usize {
    last.map_or(binance::MOST_DAYS, |last| {
        usize::try_from(days_between(last, today) - 1).unwrap_or(0)
    })
}

pub async fn fetch(client: &Client, keys: &Keys, days: usize) -> Collected {
    let (snapshot, volume_delta, daily_bars) = tokio::join!(
        coingecko::fetch(client, keys.get("COINGECKO_API_KEY")),
        binance::fetch_volume_delta(client),
        binance::fetch_daily_bars(client, days),
    );
    Collected {
        snapshot,
        volume_delta,
        daily_bars,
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
    // Kept for ever, unlike the snapshots.
    for bar in report
        .kept("binance_spot", collected.daily_bars)
        .into_iter()
        .flatten()
    {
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
    let now = Timestamp::now();
    // When it cannot be read none is written: a newer one would hide those missing.
    let days = report
        .kept("daily_closes", store.daily_closes(1).await)
        .map_or(0, |bars| {
            missing_days(bars.last().map(|(day, _)| *day), utc_day(now))
        });
    let collected = fetch(client, keys, days).await;
    let items = items(collected, now, &mut report)?;
    report.write_all(store, &items).await;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_asks_for_the_days_that_are_missing() {
        let today = "2026-12-22".parse().unwrap();
        for (last, days) in [
            (None, 999),
            (Some("2026-12-21"), 0),
            (Some("2026-12-20"), 1),
            (Some("2026-12-01"), 20),
            (Some("2026-12-22"), 0),
        ] {
            let last = last.map(|day| day.parse().unwrap());
            assert_eq!(missing_days(last, today), days, "{last:?}");
        }
    }
}
