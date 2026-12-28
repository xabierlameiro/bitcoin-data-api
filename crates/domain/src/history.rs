//! Hourly snapshots condensed to one value per day.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::Serialize;

use crate::stored::{Bar, DollarIndex, EtfSession};

/// `[day, value]`, oldest first. A null value is a day the source got wrong.
pub type Series = Vec<(String, Option<f64>)>;

/// Largest share of the reserve that can move in a day. No ordinary day passed
/// 1%; the days this rejects claimed up to 7%.
const MAX_DAILY_NETFLOW_SHARE: f64 = 0.02;

/// A null series could not be read.
#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
pub struct History {
    pub price: Option<Series>,
    pub etf_flow: Option<Series>,
    pub dollar_index: Option<Series>,
    pub mvrv: Option<Series>,
    pub exchange_netflow: Option<Series>,
    /// Published weekly. Each day carries the figure known on that day.
    pub fed_liquidity: Option<Series>,
    /// Published monthly. Each day carries the figure known on that day.
    pub m2_yoy: Option<Series>,
    pub funding_rate: Option<Series>,
}

fn day(timestamp: &str) -> String {
    timestamp.chars().take(10).collect()
}

/// The last value wins when a day has several. Rows come oldest first.
fn by_day(points: impl Iterator<Item = (String, Option<f64>)>) -> Series {
    points.collect::<BTreeMap<_, _>>().into_iter().collect()
}

/// A day keeps its last reading: a later run that did not get the figure does
/// not erase it.
fn last_known<T>(rows: &[T], point: impl Fn(&T) -> Option<(&str, f64)>) -> Series {
    by_day(
        rows.iter()
            .filter_map(point)
            .map(|(timestamp, value)| (day(timestamp), Some(value))),
    )
}

pub fn price(bars: &[Bar], days: usize) -> Series {
    let start = bars.len().saturating_sub(days);
    last_known(&bars[start..], |bar| Some((&bar.date, bar.close)))
}

/// Sessions whose flow was never read are left out: their zero is a placeholder.
pub fn etf_flow(sessions: &[EtfSession]) -> Series {
    last_known(sessions, |session| {
        session
            .has_flow()
            .then_some((session.date.as_str(), session.total_net_flow_btc))
    })
}

/// The few fields the history needs from each stored snapshot.
#[derive(Debug, Clone, Default)]
pub struct MacroRow {
    pub snapshot_at: String,
    pub net_liquidity_bil: Option<f64>,
    pub m2_yoy_pct: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct OnchainRow {
    pub timestamp: String,
    pub coinmetrics_as_of: Option<String>,
    pub mvrv: Option<f64>,
    pub exchange_netflow_24h_btc: Option<f64>,
    pub exchange_reserve_btc: Option<f64>,
    pub is_flow_withheld: bool,
}

#[derive(Debug, Clone, Default)]
pub struct FundingRow {
    pub timestamp: String,
    pub funding_rate_pct: f64,
}

/// From one item, not one value from each: the whole series is worked out again
/// when the weights change.
pub fn dollar_index(index: &DollarIndex) -> Series {
    last_known(&index.history, |day| Some((&day.date, day.value)))
}

pub fn fed_liquidity(rows: &[MacroRow]) -> Series {
    last_known(rows, |row| Some((&row.snapshot_at, row.net_liquidity_bil?)))
}

pub fn m2_yoy(rows: &[MacroRow]) -> Series {
    last_known(rows, |row| Some((&row.snapshot_at, row.m2_yoy_pct?)))
}

pub fn funding_rate(rows: &[FundingRow]) -> Series {
    last_known(rows, |row| Some((&row.timestamp, row.funding_rate_pct)))
}

impl OnchainRow {
    /// Coin Metrics publishes a day late. Without its day, the one of the snapshot.
    fn observed_on(&self) -> &str {
        self.coinmetrics_as_of.as_deref().unwrap_or(&self.timestamp)
    }
}

pub fn mvrv(rows: &[OnchainRow]) -> Series {
    last_known(rows, |row| Some((row.observed_on(), row.mvrv?)))
}

/// Checked again here, so that no impossible day reaches a chart, against the last
/// reserve seen: withheld rows carry none.
pub fn exchange_netflow(rows: &[OnchainRow]) -> Series {
    let mut reserve = None;
    by_day(rows.iter().filter_map(|row| {
        reserve = row.exchange_reserve_btc.or(reserve);
        let observed_on = day(row.observed_on());
        match row.exchange_netflow_24h_btc {
            Some(flow) => {
                let is_plausible =
                    reserve.is_none_or(|held| flow.abs() <= held * MAX_DAILY_NETFLOW_SHARE);
                Some((observed_on, is_plausible.then_some(flow)))
            }
            None => row.is_flow_withheld.then_some((observed_on, None)),
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(as_of: &str, netflow: Option<f64>, reserve: Option<f64>) -> OnchainRow {
        OnchainRow {
            timestamp: "2026-12-22T15:00:00Z".to_owned(),
            coinmetrics_as_of: Some(as_of.to_owned()),
            exchange_netflow_24h_btc: netflow,
            exchange_reserve_btc: reserve,
            is_flow_withheld: reserve.is_none(),
            ..OnchainRow::default()
        }
    }

    fn point(day: &str, value: Option<f64>) -> (String, Option<f64>) {
        (day.to_owned(), value)
    }

    #[test]
    fn an_impossible_day_is_present_and_empty() {
        let rows = [
            flow("2026-12-17", Some(-2_000.0), Some(2_700_000.0)),
            flow("2026-12-18", Some(-98_000.0), Some(2_600_000.0)),
            flow("2026-12-19", None, None),
            flow("2026-12-20", Some(17.5), None),
            flow("2026-12-21", Some(-60_000.0), None),
        ];
        assert_eq!(
            exchange_netflow(&rows),
            [
                point("2026-12-17", Some(-2_000.0)),
                point("2026-12-18", None),
                point("2026-12-19", None),
                point("2026-12-20", Some(17.5)),
                point("2026-12-21", None),
            ]
        );
    }

    #[test]
    fn the_last_reading_of_a_day_stands() {
        let row = |time: &str, rate| FundingRow {
            timestamp: format!("2026-12-2{time}:00:00Z"),
            funding_rate_pct: rate,
        };
        let rows = [row("1T08", 0.01), row("1T16", 0.02), row("2T08", 0.03)];
        assert_eq!(
            funding_rate(&rows),
            [
                point("2026-12-21", Some(0.02)),
                point("2026-12-22", Some(0.03))
            ]
        );
    }

    #[test]
    fn a_run_without_the_figure_does_not_erase_it() {
        let row = |mvrv| OnchainRow {
            timestamp: "2026-12-21T10:00:00Z".to_owned(),
            mvrv,
            ..OnchainRow::default()
        };
        assert_eq!(
            mvrv(&[row(Some(0.9)), row(None)]),
            [point("2026-12-21", Some(0.9))]
        );
    }
}
