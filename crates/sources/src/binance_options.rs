//! The option chain, as marked by the exchange. No key.

use domain::collected::{OptionsSnapshot, stamp};
use domain::options::{Contract, Side, skew_30_days, volatility_30_days};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use reqwest::Client;
use serde::Deserialize;

use crate::{SourceError, answer};

const MARKS_URL: &str = "https://eapi.binance.com/eapi/v1/mark";

/// Figures arrive as text.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    symbol: String,
    mark_price: String,
    #[serde(rename = "markIV")]
    volatility: String,
}

/// `261225`. Contracts expire at 08:00 UTC.
fn expiry(text: &str) -> Option<Timestamp> {
    if text.len() != 6 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let part = |from: usize| text.get(from..from + 2)?.parse::<i8>().ok();
    let day = Date::new(2000 + i16::from(part(0)?), part(2)?, part(4)?).ok()?;
    let expires = day.at(8, 0, 0, 0).to_zoned(TimeZone::UTC).ok()?;
    Some(expires.timestamp())
}

/// `BTC-261225-85000-C`. None for the options of another currency and for a
/// contract with no volatility.
fn contract(mark: &Mark) -> Option<Contract> {
    let parts: Vec<&str> = mark.symbol.split('-').collect();
    let ["BTC", expires, strike, side] = parts.as_slice() else {
        return None;
    };
    let figure = |text: &str| text.parse().ok().filter(|figure: &f64| figure.is_finite());
    Some(Contract {
        expiry: expiry(expires)?,
        strike: figure(strike)?,
        side: match *side {
            "C" => Side::Call,
            "P" => Side::Put,
            _ => return None,
        },
        // A fraction there: 0.6 is 60%.
        volatility: figure(&mark.volatility).filter(|volatility| *volatility > 0.0)? * 100.0,
        price: figure(&mark.mark_price).filter(|price| *price > 0.0)?,
    })
}

pub fn snapshot(marks: &[Mark], now: Timestamp) -> Result<OptionsSnapshot, SourceError> {
    let chain: Vec<Contract> = marks.iter().filter_map(contract).collect();
    if chain.is_empty() {
        return Err(SourceError::Unusable("no bitcoin options"));
    }
    Ok(OptionsSnapshot {
        exchange: "binance_options",
        timestamp: stamp(now),
        implied_volatility_30d: volatility_30_days(&chain, now),
        skew_25d_1m_pct: skew_30_days(&chain, now),
        source: "binance",
    })
}

pub async fn fetch_marks(client: &Client) -> Result<Vec<Mark>, SourceError> {
    answer(client.get(MARKS_URL)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two of them at one strike would pass for the forward.
    #[test]
    fn a_contract_without_a_price_is_left_out() {
        let mark = Mark {
            symbol: "BTC-261225-85000-C".to_owned(),
            mark_price: "0".to_owned(),
            volatility: "0.5".to_owned(),
        };
        assert!(contract(&mark).is_none());
    }

    fn read(symbol: &str, volatility: &str) -> Option<Contract> {
        contract(&Mark {
            symbol: symbol.to_owned(),
            mark_price: "114.32".to_owned(),
            volatility: volatility.to_owned(),
        })
    }

    #[test]
    fn the_name_of_a_contract_is_read() {
        let contract = read("BTC-261225-85000-C", "0.5").unwrap();
        assert_eq!(stamp(contract.expiry), "2026-12-25T08:00:00.000Z");
        assert_eq!(contract.strike, 85_000.0);
        assert_eq!(contract.side, Side::Call);
        assert_eq!(contract.volatility, 50.0);
    }

    #[test]
    fn what_is_not_a_quoted_bitcoin_option_is_left_out() {
        assert!(read("ETH-261225-4000-C", "0.5").is_none());
        assert!(read("BTC-261325-85000-C", "0.5").is_none());
        assert!(read("BTC-2612é-85000-C", "0.5").is_none());
        assert!(read("BTC-261225-85000-X", "0.5").is_none());
        for volatility in ["0", "-1", "NaN", ""] {
            assert!(read("BTC-261225-85000-C", volatility).is_none());
        }
    }

    #[test]
    fn an_answer_without_bitcoin_is_a_failure() {
        assert!(snapshot(&[], Timestamp::UNIX_EPOCH).is_err());
    }
}
