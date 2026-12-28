//! Liquidations of the last whole day, over every bitcoin perpetual listed. The
//! key allows a number of requests a minute.

use std::time::Duration;

use domain::collected::Liquidations;
use jiff::Timestamp;
use reqwest::Client;
use serde::Deserialize;

use crate::{SourceError, answer};

const MARKETS: &str = "https://api.coinalyze.net/v1/future-markets";
const HISTORY: &str = "https://api.coinalyze.net/v1/liquidation-history";
const DAY: i64 = 86_400;
/// Markets in a request, at most.
pub const BATCH: usize = 20;
const PAUSE: Duration = Duration::from_secs(1);

#[derive(Debug, Deserialize)]
pub struct Market {
    symbol: String,
    base_asset: String,
    is_perpetual: bool,
}

pub fn bitcoin_perpetuals(markets: Vec<Market>) -> Vec<String> {
    markets
        .into_iter()
        .filter(|market| market.base_asset == "BTC" && market.is_perpetual)
        .map(|market| market.symbol)
        .collect()
}

#[derive(Debug, Deserialize)]
pub struct History {
    history: Vec<Candle>,
}

/// Dollars closed by force, and the midnight the day opened at.
#[derive(Debug, Deserialize)]
struct Candle {
    t: i64,
    l: Option<f64>,
    s: Option<f64>,
}

/// The midnight the last whole day opened at.
fn yesterday(now: Timestamp) -> i64 {
    now.as_second().div_euclid(DAY) * DAY - DAY
}

/// The answers can have the day in progress too.
pub fn total(markets: &[History], now: Timestamp) -> Result<Liquidations, SourceError> {
    let day = yesterday(now);
    let (mut long, mut short) = (0.0, 0.0);
    for candle in markets.iter().flat_map(|market| &market.history) {
        if candle.t == day {
            long += candle.l.unwrap_or(0.0);
            short += candle.s.unwrap_or(0.0);
        }
    }
    if long == 0.0 && short == 0.0 {
        return Err(SourceError::Unusable("no liquidations"));
    }
    if long < 0.0 || short < 0.0 {
        return Err(SourceError::Unusable("negative liquidations"));
    }
    Ok(Liquidations { long, short })
}

/// One failed batch fails the whole: a total without some markets would look like
/// a quiet day.
pub async fn fetch(
    client: &Client,
    key: Option<&str>,
    now: Timestamp,
) -> Result<Liquidations, SourceError> {
    let key = key.ok_or(SourceError::Unusable("there is no key for it"))?;
    let symbols = bitcoin_perpetuals(answer(client.get(MARKETS).header("api_key", key)).await?);
    let day = yesterday(now);
    let mut markets: Vec<History> = Vec::new();
    for batch in symbols.chunks(BATCH) {
        tokio::time::sleep(PAUSE).await;
        let request = client.get(HISTORY).header("api_key", key).query(&[
            ("symbols", batch.join(",").as_str()),
            ("interval", "daily"),
            ("from", &day.to_string()),
            ("to", &(day + DAY).to_string()),
            ("convert_to_usd", "true"),
        ]);
        markets.extend(answer::<Vec<History>>(request).await?);
    }
    total(&markets, now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(history: &str) -> Result<Liquidations, SourceError> {
        let markets: Vec<History> = serde_json::from_str(history).unwrap();
        // 2026-12-22, so the day is the one that opened at 1797811200.
        total(&markets, "2026-12-22T00:00:00Z".parse().unwrap())
    }

    #[test]
    fn only_the_last_whole_day_counts() {
        let markets = r#"[{"history": [{"t": 1797811200, "l": 5, "s": 2}, {"t": 1797897600, "l": 9}]},
            {"history": [{"t": 1797811200, "s": 1.5}]}, {"history": []}]"#;
        let read = read(markets).unwrap();
        assert_eq!((read.long, read.short), (5.0, 3.5));
    }

    #[test]
    fn a_day_with_none_is_no_answer() {
        assert!(read(r#"[{"history": [{"t": 1797897600, "l": 9, "s": 9}]}]"#).is_err());
        assert!(read("[]").is_err());
        assert!(read(r#"[{"history": [{"t": 1797811200, "l": -5, "s": 2}]}]"#).is_err());
    }

    #[test]
    fn only_bitcoin_perpetuals_are_asked_for() {
        let markets = r#"[{"symbol": "A", "base_asset": "BTC", "is_perpetual": true, "x": 1},
            {"symbol": "B", "base_asset": "BTC", "is_perpetual": false},
            {"symbol": "C", "base_asset": "ETH", "is_perpetual": true}]"#;
        assert_eq!(
            bitcoin_perpetuals(serde_json::from_str(markets).unwrap()),
            ["A"]
        );
    }
}
