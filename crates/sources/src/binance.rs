use domain::collected::{BITCOIN, DailyBar, FUNDING, FundingRate, stamp};
use jiff::Timestamp;
use reqwest::{Client, RequestBuilder};
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::{SourceError, answer};

const SPOT_URL: &str = "https://api.binance.com/api/v3/klines";
const PRICE_URL: &str = "https://api.binance.com/api/v3/ticker/price";
const FUTURES_URL: &str = "https://fapi.binance.com/fapi/v1/klines";
const FUNDING_URL: &str = "https://fapi.binance.com/fapi/v1/premiumIndex";
/// Five-minute candles in 24 hours. The daily candle would not do: it opens at
/// midnight, so it holds the delta since then.
const DELTA_CANDLES: usize = 288;

/// Open time, open, high, low, close, volume, close time, quote volume, trades,
/// taker buy volume, taker buy quote volume and a field with no use. Figures
/// arrive as text.
#[derive(Debug, Deserialize)]
pub struct Candle(
    i64,
    String,
    String,
    String,
    String,
    String,
    IgnoredAny,
    IgnoredAny,
    IgnoredAny,
    String,
    IgnoredAny,
    IgnoredAny,
);

fn figure(text: &str) -> Result<f64, SourceError> {
    text.parse()
        .ok()
        .filter(|figure: &f64| figure.is_finite())
        .ok_or(SourceError::Unusable("a figure is not a number"))
}

fn positive(price: f64) -> Result<f64, SourceError> {
    if price > 0.0 {
        Ok(price)
    } else {
        Err(SourceError::Unusable("a price out of range"))
    }
}

fn time(milliseconds: i64) -> Result<Timestamp, SourceError> {
    Timestamp::from_millisecond(milliseconds)
        .map_err(|_| SourceError::Unusable("a time out of range"))
}

fn request(client: &Client, url: &str, interval: &str, limit: usize) -> RequestBuilder {
    client.get(url).query(&[
        ("symbol", "BTCUSDT"),
        ("interval", interval),
        ("limit", &limit.to_string()),
    ])
}

/// Taker buys less taker sells, in bitcoin. A shorter window is not a reading
/// of 24 hours.
pub fn volume_delta(candles: &[Candle]) -> Result<f64, SourceError> {
    if candles.len() < DELTA_CANDLES {
        return Err(SourceError::Unusable("fewer candles than 24 hours hold"));
    }
    let mut delta = 0.0;
    for candle in candles {
        delta += 2.0 * figure(&candle.9)? - figure(&candle.5)?;
    }
    Ok(delta)
}

/// The finished days of a list of daily candles, oldest first. The last one is
/// the day in progress.
pub fn daily_bars(candles: &[Candle]) -> Result<Vec<DailyBar>, SourceError> {
    match candles.split_last() {
        Some((_in_progress, finished)) if !finished.is_empty() => {
            finished.iter().map(daily_bar).collect()
        }
        _ => Err(SourceError::Unusable("no finished day")),
    }
}

fn daily_bar(finished: &Candle) -> Result<DailyBar, SourceError> {
    let opened = time(finished.0)?;
    let timestamp = stamp(opened);
    let bar = DailyBar {
        symbol: BITCOIN,
        date: timestamp.chars().take(10).collect(),
        timestamp,
        open: figure(&finished.1)?,
        high: figure(&finished.2)?,
        low: figure(&finished.3)?,
        close: figure(&finished.4)?,
        volume: figure(&finished.5)?,
    };
    if [bar.open, bar.high, bar.low, bar.close]
        .iter()
        .any(|price| *price <= 0.0)
        || bar.volume < 0.0
    {
        return Err(SourceError::Unusable("a price or volume out of range"));
    }
    Ok(bar)
}

pub async fn fetch_volume_delta(client: &Client) -> Result<f64, SourceError> {
    let candles: Vec<Candle> = answer(request(client, FUTURES_URL, "5m", DELTA_CANDLES)).await?;
    volume_delta(&candles)
}

/// The most finished days that one request gives.
pub const MOST_DAYS: usize = 999;

pub async fn fetch_daily_bars(client: &Client, days: usize) -> Result<Vec<DailyBar>, SourceError> {
    let limit = days.clamp(1, MOST_DAYS) + 1;
    let candles: Vec<Candle> = answer(request(client, SPOT_URL, "1d", limit)).await?;
    daily_bars(&candles)
}

/// The price at a moment, from the minute that starts then.
pub fn price_at(candles: &[Candle], moment: Timestamp) -> Result<f64, SourceError> {
    let minute = candles
        .first()
        .filter(|candle| candle.0 == moment.as_millisecond())
        .ok_or(SourceError::Unusable("no candle for that minute"))?;
    figure(&minute.1).and_then(positive)
}

pub async fn fetch_price_at(client: &Client, moment: Timestamp) -> Result<f64, SourceError> {
    let request = request(client, SPOT_URL, "1m", 1)
        .query(&[("startTime", &moment.as_millisecond().to_string())]);
    let candles: Vec<Candle> = answer(request).await?;
    price_at(&candles, moment)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PremiumIndex {
    symbol: String,
    last_funding_rate: String,
    next_funding_time: i64,
    time: i64,
}

pub fn funding(index: &PremiumIndex) -> Result<FundingRate, SourceError> {
    let rate = figure(&index.last_funding_rate)?;
    Ok(FundingRate {
        exchange: FUNDING,
        symbol: index.symbol.clone(),
        funding_rate: rate,
        funding_rate_pct: rate * 100.0,
        // Three payments a day.
        annualized_rate_pct: rate * 3.0 * 365.0 * 100.0,
        next_funding_at: stamp(time(index.next_funding_time)?),
        timestamp: stamp(time(index.time)?),
        source: "binance",
    })
}

pub async fn fetch_funding(client: &Client) -> Result<FundingRate, SourceError> {
    let request = client.get(FUNDING_URL).query(&[("symbol", "BTCUSDT")]);
    funding(&answer(request).await?)
}

#[derive(Debug, Deserialize)]
pub struct Ticker {
    price: String,
}

pub fn price(ticker: &Ticker) -> Result<f64, SourceError> {
    figure(&ticker.price).and_then(positive)
}

pub async fn fetch_price(client: &Client) -> Result<f64, SourceError> {
    let request = client.get(PRICE_URL).query(&[("symbol", "BTCUSDT")]);
    price(&answer(request).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candles(count: usize, open: &str, taker_buys: &str) -> Vec<Candle> {
        let candle = format!(
            r#"[1797811200000, "{open}", "51000", "49000", "50500", "100",
                1797897599999, "5000000", 180, "{taker_buys}", "3100000", "0"]"#
        );
        let list = vec![candle; count].join(",");
        serde_json::from_str(&format!("[{list}]")).unwrap()
    }

    #[test]
    fn the_delta_adds_up_a_full_day() {
        assert_eq!(volume_delta(&candles(288, "1", "60")).unwrap(), 5_760.0);
    }

    #[test]
    fn a_short_window_or_a_bad_figure_is_no_delta() {
        assert!(volume_delta(&candles(287, "1", "60")).is_err());
        assert!(volume_delta(&candles(288, "1", "NaN")).is_err());
        assert!(volume_delta(&candles(288, "1", "")).is_err());
    }

    #[test]
    fn the_delta_asks_for_24_hours_of_five_minute_candles() {
        let request = request(&Client::new(), FUTURES_URL, "5m", DELTA_CANDLES);
        assert_eq!(
            request.build().unwrap().url().query(),
            Some("symbol=BTCUSDT&interval=5m&limit=288")
        );
    }

    #[test]
    fn the_bar_is_dated_by_its_open() {
        let bars = daily_bars(&candles(3, "50000", "60")).unwrap();
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].date, "2026-12-21");
        assert_eq!(bars[0].timestamp, "2026-12-21T00:00:00.000Z");
    }

    #[test]
    fn a_day_in_progress_is_never_taken_for_a_finished_one() {
        assert!(daily_bars(&candles(1, "50000", "60")).is_err());
        assert!(daily_bars(&[]).is_err());
    }

    #[test]
    fn a_bar_without_a_price_is_refused() {
        assert!(daily_bars(&candles(2, "0", "60")).is_err());
    }

    #[test]
    fn funding_is_dated_by_the_exchange() {
        let read = |rate: &str| {
            let index = format!(
                r#"{{"symbol": "BTCUSDT", "lastFundingRate": "{rate}",
                    "nextFundingTime": 1797984000000, "time": 1797969605000}}"#
            );
            funding(&serde_json::from_str(&index).unwrap())
        };
        let funding = read("-0.0001").unwrap();
        assert_eq!(funding.funding_rate_pct, -0.01);
        assert_eq!(funding.timestamp, "2026-12-22T20:00:05.000Z");
        assert_eq!(funding.next_funding_at, "2026-12-23T00:00:00.000Z");
        assert!(read("N/A").is_err());
    }
}
