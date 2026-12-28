//! The dollar against seven currencies, and how bitcoin moves with it. Our own
//! index: it is not the DXY and its level cannot be compared with it.

use std::collections::BTreeMap;

use jiff::civil::Date;

pub struct Weight {
    pub currency: &'static str,
    /// Share of the Federal Reserve's broad index, in percent.
    broad_pct: f64,
    /// Units for a euro on the base day.
    base_rate: f64,
}

const fn weight(currency: &'static str, broad_pct: f64, base_rate: f64) -> Weight {
    Weight {
        currency,
        broad_pct,
        base_rate,
    }
}

/// The advanced economies of the Federal Reserve's index, with its trade weights
/// of 2026: <https://www.federalreserve.gov/releases/h10/weights/>. They are
/// revised every February. The base is 2 January 2026 = 100, at the rates of the
/// European Central Bank, and stays when the weights change.
pub const WEIGHTS: [Weight; 7] = [
    weight("EUR", 21.007, 1.0),
    weight("CAD", 12.769, 1.6097),
    weight("GBP", 5.246, 0.8719),
    weight("JPY", 5.182, 183.94),
    weight("CHF", 2.975, 0.9296),
    weight("AUD", 1.436, 1.7508),
    weight("SEK", 0.624, 10.8085),
];
const BASE_USD_RATE: f64 = 1.1721;

/// Paired sessions the correlation spans, and the fewest it is given for.
const CORRELATION_RETURNS: usize = 30;
const FEWEST_RETURNS: usize = 20;
/// Below this a series is flat, and the ratio only measures rounding.
const FLAT: f64 = 1e-9;

/// The geometric mean of the dollar's moves since the base day. `rate` gives the
/// units of a currency for a euro. None when one of them is missing.
pub fn index(rate: impl Fn(&str) -> Option<f64>) -> Option<f64> {
    let positive = |currency| rate(currency).filter(|rate| *rate > 0.0);
    let usd = positive("USD")? / BASE_USD_RATE;
    let mut total = 0.0;
    let mut sum = 0.0;
    for Weight {
        currency,
        broad_pct,
        base_rate,
    } in &WEIGHTS
    {
        let units = if *currency == "EUR" {
            1.0
        } else {
            positive(currency)? / base_rate
        };
        sum += broad_pct * (units / usd).ln();
        total += broad_pct;
    }
    Some(100.0 * (sum / total).exp())
}

fn returns(values: &[f64]) -> Vec<f64> {
    values
        .windows(2)
        .map(|pair| (pair[1] - pair[0]) / pair[0])
        .collect()
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

/// Pearson's coefficient of the daily returns, over the newest 30 days both
/// series have. They are paired by date: bitcoin trades on weekends.
pub fn correlation(bitcoin: &[(Date, f64)], dollar: &[(Date, f64)]) -> Option<f64> {
    let dollar: BTreeMap<Date, f64> = dollar.iter().copied().collect();
    let paired: BTreeMap<Date, (f64, f64)> = bitcoin
        .iter()
        .filter_map(|(date, close)| Some((*date, (*close, *dollar.get(date)?))))
        .filter(|(_, (close, dollar))| *close > 0.0 && *dollar > 0.0)
        .collect();
    let skipped = paired.len().saturating_sub(CORRELATION_RETURNS + 1);
    let (closes, levels): (Vec<f64>, Vec<f64>) = paired.into_values().skip(skipped).unzip();
    let (a, b) = (returns(&closes), returns(&levels));
    if a.len() < FEWEST_RETURNS {
        return None;
    }

    let (mean_a, mean_b) = (mean(&a), mean(&b));
    let (mut both, mut only_a, mut only_b) = (0.0, 0.0, 0.0);
    for (a, b) in a.iter().zip(&b) {
        let (a, b) = (a - mean_a, b - mean_b);
        both += a * b;
        only_a += a * a;
        only_b += b * b;
    }
    let deviation = |squares: f64| (squares / a.len() as f64).sqrt();
    if deviation(only_a) < FLAT || deviation(only_b) < FLAT {
        return None;
    }
    Some((both / (only_a * only_b).sqrt()).clamp(-1.0, 1.0))
}

#[cfg(test)]
mod tests {
    use jiff::ToSpan;
    use jiff::civil::date;

    use super::*;

    fn base(currency: &str) -> Option<f64> {
        if currency == "USD" {
            return Some(BASE_USD_RATE);
        }
        WEIGHTS
            .iter()
            .find(|weight| weight.currency == currency)
            .map(|weight| weight.base_rate)
    }

    #[test]
    fn the_base_day_is_100() {
        assert!((index(base).unwrap() - 100.0).abs() < 1e-9);
    }

    #[test]
    fn a_dearer_dollar_raises_it() {
        // Fewer dollars for a euro, the rest unchanged against the euro.
        let level = index(|currency| match currency {
            "USD" => Some(BASE_USD_RATE / 1.1),
            other => base(other),
        });
        assert!((level.unwrap() - 110.0).abs() < 1e-9);
        // The yen alone moves it by its share, 5.182 of 49.239.
        let level = index(|currency| match currency {
            "JPY" => Some(183.94 * 1.1),
            other => base(other),
        });
        let expected = 100.0 * 1.1_f64.powf(5.182 / 49.239);
        assert!((level.unwrap() - expected).abs() < 1e-9);
    }

    #[test]
    fn a_missing_currency_leaves_no_index() {
        assert_eq!(index(|name| base(name).filter(|_| name != "SEK")), None);
    }

    type Series = Vec<(Date, f64)>;

    /// `days` of a saw-toothed series, and one that does the opposite.
    fn opposites(days: i64) -> (Series, Series) {
        let mut level = (100.0, 100.0);
        (0..days)
            .map(|day| {
                let date = date(2026, 9, 1) + day.days();
                let step = [0.01, -0.02, 0.005][(day % 3) as usize];
                level = (level.0 * (1.0 + step), level.1 * (1.0 - step));
                ((date, level.0), (date, level.1))
            })
            .unzip()
    }

    #[test]
    fn opposite_series_correlate_at_minus_one() {
        let (a, b) = opposites(40);
        assert!((correlation(&a, &b).unwrap() + 1.0).abs() < 1e-9);
        // Days only one of them has are not used.
        let sessions: Vec<_> = b
            .into_iter()
            .filter(|(date, _)| date.day() % 7 != 0)
            .collect();
        assert!(correlation(&a, &sessions).unwrap() < -0.5);
    }

    #[test]
    fn too_few_days_or_a_flat_series_have_none() {
        let (a, b) = opposites(20);
        assert_eq!(correlation(&a, &b), None);
        let (a, _) = opposites(40);
        let flat: Vec<_> = a.iter().map(|(date, _)| (*date, 100.0)).collect();
        assert_eq!(correlation(&a, &flat), None);
    }
}
