//! Gold, from the official rates of an ounce and of a dollar in hryvnias.

use std::collections::BTreeMap;

use domain::collected::Gold;
use domain::indicators::round2;
use jiff::ToSpan;
use jiff::civil::Date;
use reqwest::Client;
use serde::Deserialize;

use crate::{SourceError, answer};

const URL: &str = "https://bank.gov.ua/NBU_Exchange/exchange_site";
/// Two prices fit in any stretch of holidays.
const DAYS: i64 = 14;
/// A rate is in force the day after it is set, three days after on a Friday.
const DAYS_AHEAD: i64 = 5;

#[derive(Debug, Deserialize)]
pub struct Rate {
    /// `22.12.2026`, the day it is in force.
    exchangedate: String,
    /// The day it was set.
    calcdate: Option<String>,
    rate: f64,
}

/// Rates by the day they were set. A weekend repeats the one of the Friday.
fn by_day(rates: &[Rate]) -> BTreeMap<Date, f64> {
    rates
        .iter()
        .filter(|rate| rate.rate > 0.0)
        .filter_map(|rate| {
            let day = rate.calcdate.as_ref().unwrap_or(&rate.exchangedate);
            Some((Date::strptime("%d.%m.%Y", day).ok()?, rate.rate))
        })
        .collect()
}

pub fn gold(ounce: &[Rate], dollar: &[Rate]) -> Result<Gold, SourceError> {
    let dollars = by_day(dollar);
    let prices: Vec<(Date, f64)> = by_day(ounce)
        .into_iter()
        .filter_map(|(day, ounce)| Some((day, ounce / dollars.get(&day)?)))
        .collect();
    let Some((day, price)) = prices.last() else {
        return Err(SourceError::Unusable("no day with both rates"));
    };
    let before = prices.iter().rev().nth(1);
    Ok(Gold {
        date: day.to_string(),
        price_usd_oz: round2(*price),
        change_pct_1d: before.map(|(_, before)| round2((price - before) / before * 100.0)),
        source: "national_bank_of_ukraine",
    })
}

async fn fetch_rates(
    client: &Client,
    currency: &str,
    today: Date,
) -> Result<Vec<Rate>, SourceError> {
    let day = |day: Date| day.strftime("%Y%m%d").to_string();
    let request = client.get(URL).query(&[
        ("start", day(today.saturating_sub(DAYS.days())).as_str()),
        ("end", day(today.saturating_add(DAYS_AHEAD.days())).as_str()),
        ("valcode", currency),
        ("json", ""),
    ]);
    answer(request).await
}

pub async fn fetch(client: &Client, today: Date) -> Result<Gold, SourceError> {
    let (ounce, dollar) = tokio::try_join!(
        fetch_rates(client, "xau", today),
        fetch_rates(client, "usd", today),
    )?;
    gold(&ounce, &dollar)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rates(rows: &[(&str, &str, f64)]) -> Vec<Rate> {
        rows.iter()
            .map(|(exchangedate, calcdate, rate)| Rate {
                exchangedate: (*exchangedate).to_owned(),
                calcdate: Some((*calcdate).to_owned()),
                rate: *rate,
            })
            .collect()
    }

    #[test]
    fn the_change_is_from_the_previous_price_and_not_from_a_repeated_one() {
        let ounce = [
            ("21.12.2026", "18.12.2026", 165_000.0),
            ("20.12.2026", "17.12.2026", 160_000.0),
            ("19.12.2026", "17.12.2026", 160_000.0),
        ];
        let dollar = ounce.map(|(in_force, set, _)| (in_force, set, 50.0));
        let reading = gold(&rates(&ounce), &rates(&dollar)).unwrap();
        assert_eq!(reading.date, "2026-12-18");
        assert_eq!(reading.price_usd_oz, 3_300.0);
        assert_eq!(reading.change_pct_1d, Some(3.13));

        let reading = gold(&rates(&ounce[1..]), &rates(&dollar)).unwrap();
        assert_eq!(reading.change_pct_1d, None);
        assert!(gold(&rates(&ounce), &[]).is_err());
    }
}
