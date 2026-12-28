use domain::collected::{BITCOIN, PriceSnapshot, stamp};
use domain::indicators::round2;
use jiff::Timestamp;
use reqwest::{Client, RequestBuilder};
use serde::Deserialize;

use crate::{SourceError, answer};

const COIN_URL: &str = "https://api.coingecko.com/api/v3/coins/bitcoin";
const PRICES_URL: &str = "https://api.coingecko.com/api/v3/simple/price";

#[derive(Debug, Deserialize)]
pub struct Coin {
    market_data: MarketData,
}

#[derive(Debug, Deserialize)]
struct MarketData {
    current_price: Usd,
    market_cap: Usd,
    total_volume: Usd,
    price_change_percentage_24h: f64,
    price_change_percentage_7d: f64,
    price_change_percentage_30d: f64,
}

#[derive(Debug, Deserialize)]
struct Usd {
    usd: f64,
}

const COIN_QUERY: [(&str, &str); 5] = [
    ("localization", "false"),
    ("tickers", "false"),
    ("market_data", "true"),
    ("community_data", "false"),
    ("developer_data", "false"),
];
const STABLECOINS_QUERY: [(&str, &str); 3] = [
    ("ids", "tether,usd-coin,bitcoin"),
    ("vs_currencies", "usd"),
    ("include_market_cap", "true"),
];

/// Works without a key, at a lower rate shared by everyone on the same address.
fn request(
    client: &Client,
    url: &str,
    query: &[(&str, &str)],
    key: Option<&str>,
) -> RequestBuilder {
    let request = client.get(url).query(query);
    match key {
        Some(key) => request.header("x-cg-demo-api-key", key),
        None => request,
    }
}

/// The snapshot without its volume delta, which comes from another source.
pub fn snapshot(coin: &Coin, now: Timestamp) -> Result<PriceSnapshot, SourceError> {
    let data = &coin.market_data;
    if data.current_price.usd <= 0.0 || data.market_cap.usd <= 0.0 {
        return Err(SourceError::Unusable("price or market cap not positive"));
    }
    if data.total_volume.usd < 0.0 {
        return Err(SourceError::Unusable("negative volume"));
    }
    Ok(PriceSnapshot {
        symbol: BITCOIN,
        timestamp: stamp(now),
        price_usd: data.current_price.usd,
        market_cap_usd: data.market_cap.usd,
        volume_24h_usd: data.total_volume.usd,
        price_change_24h_pct: data.price_change_percentage_24h,
        price_change_7d_pct: data.price_change_percentage_7d,
        price_change_30d_pct: data.price_change_percentage_30d,
        source: "coingecko",
        cvd_24h_btc: None,
    })
}

pub async fn fetch(client: &Client, key: Option<&str>) -> Result<PriceSnapshot, SourceError> {
    let coin = answer(request(client, COIN_URL, &COIN_QUERY, key)).await?;
    snapshot(&coin, Timestamp::now())
}

#[derive(Debug, Deserialize)]
pub struct MarketCaps {
    tether: MarketCap,
    #[serde(rename = "usd-coin")]
    usd_coin: MarketCap,
    bitcoin: Option<MarketCap>,
}

#[derive(Debug, Deserialize)]
struct MarketCap {
    usd_market_cap: Option<f64>,
}

#[derive(Debug, PartialEq)]
pub struct Stablecoins {
    pub usdt_market_cap_usd: f64,
    pub usdc_market_cap_usd: f64,
    /// Bitcoin's market cap over the two together.
    pub supply_ratio: Option<f64>,
}

pub fn stablecoins(caps: &MarketCaps) -> Result<Stablecoins, SourceError> {
    let (Some(usdt), Some(usdc)) = (caps.tether.usd_market_cap, caps.usd_coin.usd_market_cap)
    else {
        return Err(SourceError::Unusable("a stablecoin has no market cap"));
    };
    if usdt < 0.0 || usdc < 0.0 {
        return Err(SourceError::Unusable("negative market cap"));
    }
    let total = usdt + usdc;
    let supply_ratio = caps
        .bitcoin
        .as_ref()
        .and_then(|bitcoin| bitcoin.usd_market_cap)
        .filter(|_| total > 0.0)
        .map(|bitcoin| round2(bitcoin / total))
        .filter(|ratio| *ratio > 0.0);
    Ok(Stablecoins {
        usdt_market_cap_usd: usdt,
        usdc_market_cap_usd: usdc,
        supply_ratio,
    })
}

pub async fn fetch_stablecoins(
    client: &Client,
    key: Option<&str>,
) -> Result<Stablecoins, SourceError> {
    stablecoins(&answer(request(client, PRICES_URL, &STABLECOINS_QUERY, key)).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(price: &str, week: &str) -> Option<Result<PriceSnapshot, SourceError>> {
        let coin = serde_json::from_str(&format!(
            r#"{{"market_data": {{"current_price": {{"usd": {price}}},
                "market_cap": {{"usd": 1280000000000}}, "total_volume": {{"usd": 0}},
                "price_change_percentage_24h": 1.42, {week}
                "price_change_percentage_30d": -2.15}}}}"#
        ));
        coin.ok()
            .map(|coin| snapshot(&coin, "2026-12-22T15:04:35.507Z".parse().unwrap()))
    }

    const WEEK: &str = r#""price_change_percentage_7d": 3.78,"#;

    #[test]
    fn a_quiet_day_is_a_real_zero() {
        let snapshot = read("65000", WEEK).unwrap().unwrap();
        assert_eq!(snapshot.volume_24h_usd, 0.0);
        assert_eq!(snapshot.timestamp, "2026-12-22T15:04:35.507Z");
    }

    #[test]
    fn a_price_of_zero_is_not_a_price() {
        assert!(read("0", WEEK).unwrap().is_err());
    }

    #[test]
    fn a_missing_change_is_not_filled_in() {
        assert!(read("65000", "").is_none());
        assert!(read("65000", r#""price_change_percentage_7d": null,"#).is_none());
    }

    #[test]
    fn the_ratio_needs_both_stablecoins_and_not_bitcoin() {
        let read = |json| stablecoins(&serde_json::from_str(json).unwrap());
        let full = r#"{"tether": {"usd_market_cap": 150}, "usd-coin": {"usd_market_cap": 50},
            "bitcoin": {"usd_market_cap": 900}}"#;
        assert_eq!(read(full).unwrap().supply_ratio, Some(4.5));
        let alone = r#"{"tether": {"usd_market_cap": 150}, "usd-coin": {"usd_market_cap": 50}}"#;
        assert_eq!(read(alone).unwrap().supply_ratio, None);
        assert!(read(r#"{"tether": {"usd_market_cap": 150}, "usd-coin": {}}"#).is_err());
    }

    #[test]
    fn the_key_travels_in_its_header_only_when_there_is_one() {
        let client = Client::new();
        let header = |key| {
            let request = request(&client, COIN_URL, &COIN_QUERY, key)
                .build()
                .unwrap();
            assert!(!request.url().as_str().contains("some-key"));
            request.headers().get("x-cg-demo-api-key").cloned()
        };
        assert_eq!(header(Some("some-key")).unwrap(), "some-key");
        assert!(header(None).is_none());
    }
}
