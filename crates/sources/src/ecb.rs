//! The reference rates of the European Central Bank, set every business day at
//! 14:15 in Frankfurt, and the dollar index made from them.

use std::collections::BTreeMap;

use domain::collected::{DatedValue, DollarIndex};
use domain::dollar;
use domain::indicators::round2;
use jiff::civil::Date;
use reqwest::Client;

use crate::{SourceError, page};

/// About 64 business days. The data API takes over ten seconds for the same.
const URL: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-hist-90d.xml";

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let (_, after) = tag.split_once(&format!(" {name}=\""))?;
    after.split_once('"').map(|(value, _)| value)
}

/// The index by day, oldest first. A day without one of the currencies is left
/// out.
pub fn levels(file: &str) -> Vec<(Date, f64)> {
    let mut days: BTreeMap<Date, BTreeMap<&str, f64>> = BTreeMap::new();
    let mut day = None;
    for tag in file.split("<Cube").skip(1) {
        if let Some(time) = attribute(tag, "time") {
            day = time.parse().ok();
        }
        if let (Some(day), Some(currency), Some(rate)) =
            (day, attribute(tag, "currency"), attribute(tag, "rate"))
            && let Ok(rate) = rate.parse()
        {
            days.entry(day).or_default().insert(currency, rate);
        }
    }
    days.into_iter()
        .filter_map(|(day, rates)| {
            let level = dollar::index(|currency| rates.get(currency).copied())?;
            Some((day, level))
        })
        .collect()
}

pub fn dollar_index(levels: &[(Date, f64)]) -> Result<DollarIndex, SourceError> {
    let [.., (_, before), (day, level)] = levels else {
        return Err(SourceError::Unusable("fewer than two days"));
    };
    Ok(DollarIndex {
        date: day.to_string(),
        value: *level,
        change_1d: round2(level - before),
        change_pct_1d: round2((level - before) / before * 100.0),
        source: "ecb_rates_fed_weights",
        history: levels
            .iter()
            .map(|(day, level)| DatedValue {
                date: day.to_string(),
                value: round2(*level),
            })
            .collect(),
    })
}

pub async fn fetch(client: &Client) -> Result<Vec<(Date, f64)>, SourceError> {
    let levels = levels(&page(client.get(URL)).await?);
    if levels.is_empty() {
        return Err(SourceError::Unusable("no day with every currency"));
    }
    Ok(levels)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = r#"<Cube currency="USD" rate="1.1721"/><Cube currency="JPY" rate="183.94"/>
        <Cube currency="GBP" rate="0.8719"/><Cube currency="CAD" rate="1.6097"/>
        <Cube currency="CHF" rate="0.9296"/><Cube currency="AUD" rate="1.7508"/>"#;

    #[test]
    fn the_index_is_made_for_each_day_with_every_currency() {
        let krona = r#"<Cube currency="SEK" rate="10.8085"/>"#;
        let dearer = BASE.replace("1.1721", "1.1604950495");
        let file = format!(
            r#"<Cube><Cube time="2026-12-22">{dearer}{krona}</Cube>
               <Cube time="2026-12-21">{BASE}</Cube>
               <Cube time="2026-12-18">{BASE}{krona}</Cube></Cube>"#
        );
        let reading = dollar_index(&levels(&file)).unwrap();
        assert_eq!(reading.date, "2026-12-22");
        assert_eq!(reading.change_pct_1d, 1.0);
        let history: Vec<_> = reading
            .history
            .iter()
            .map(|day| (day.date.as_str(), day.value))
            .collect();
        assert_eq!(history, [("2026-12-18", 100.0), ("2026-12-22", 101.0)]);
    }

    #[test]
    fn one_day_is_not_enough() {
        assert!(dollar_index(&levels("<html></html>")).is_err());
    }
}
