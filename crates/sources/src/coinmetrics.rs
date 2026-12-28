//! Exchange flows and valuation, one row a day. The free tier needs no key.

use domain::indicators::round2;
use domain::onchain::deviation;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use reqwest::Client;
use serde::Deserialize;

use crate::{SourceError, answer};

const URL: &str = "https://community-api.coinmetrics.io/v4/timeseries/asset-metrics";
/// Ninety days: the week of flows and enough valuation to measure a deviation.
const QUERY: [(&str, &str); 4] = [
    ("assets", "btc"),
    ("metrics", "FlowInExNtv,FlowOutExNtv,CapMVRVCur,SplyExNtv"),
    ("frequency", "1d"),
    ("page_size", "90"),
];
const DAY: SignedDuration = SignedDuration::from_hours(24);
const WEEK: usize = 7;
/// Counted from the day's 00:00. A day is usually out 26 hours after it opens;
/// the slowest of ninety took 66.
const MAX_AGE: SignedDuration = SignedDuration::from_hours(72);
/// Largest daily flow taken at face value, as a share of the reserve. On
/// 2026-12-21 ten days were filled in at once with flows of up to 98,000 BTC,
/// when no day of the previous months had passed 28,000, 1% of the reserve.
const MAX_FLOW_SHARE: f64 = 0.02;

#[derive(Debug, Deserialize)]
pub struct Series {
    data: Vec<Row>,
}

/// Figures arrive as text, and not all at once.
#[derive(Debug, Deserialize)]
struct Row {
    time: String,
    #[serde(rename = "FlowInExNtv")]
    flow_in: Option<String>,
    #[serde(rename = "FlowOutExNtv")]
    flow_out: Option<String>,
    #[serde(rename = "CapMVRVCur")]
    mvrv: Option<String>,
    #[serde(rename = "SplyExNtv")]
    reserve: Option<String>,
}

struct ClosedDay {
    date: Date,
    opened: Timestamp,
    netflow: f64,
    reserve: f64,
    mvrv: f64,
}

/// What a chart needs of a day that has every figure.
#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    pub date: Date,
    pub mvrv: f64,
    /// None if it moved more than an exchange flow can.
    pub netflow: Option<f64>,
    pub reserve: f64,
}

/// Figures of the newest day that has them all.
#[derive(Debug, PartialEq)]
pub struct Metrics {
    pub as_of: String,
    pub mvrv: f64,
    pub mvrv_deviation: Option<f64>,
    pub netflow_1d: Option<f64>,
    pub netflow_7d: Option<f64>,
    pub reserve: Option<f64>,
    /// A day of the last week moved more than an exchange flow can.
    pub is_flow_withheld: bool,
    /// Oldest first, with the newest.
    pub days: Vec<Day>,
}

fn figure(text: Option<&str>) -> Option<f64> {
    text?.parse().ok().filter(|figure: &f64| figure.is_finite())
}

impl Row {
    fn mvrv(&self) -> Option<f64> {
        figure(self.mvrv.as_deref())
    }

    /// None while any figure is missing: a flow not published is not zero.
    fn closed(&self) -> Option<ClosedDay> {
        let date: Date = self.time.get(..10)?.parse().ok()?;
        Some(ClosedDay {
            date,
            opened: date.to_zoned(TimeZone::UTC).ok()?.timestamp(),
            netflow: figure(self.flow_in.as_deref())? - figure(self.flow_out.as_deref())?,
            reserve: figure(self.reserve.as_deref())?,
            mvrv: self.mvrv()?,
        })
    }
}

impl ClosedDay {
    fn is_plausible(&self) -> bool {
        self.netflow.abs() <= self.reserve * MAX_FLOW_SHARE
    }

    fn plausible_netflow(&self) -> Option<f64> {
        self.is_plausible().then(|| round2(self.netflow))
    }
}

pub fn metrics(series: &Series, now: Timestamp) -> Result<Metrics, SourceError> {
    let days: Vec<ClosedDay> = series.data.iter().filter_map(Row::closed).collect();
    let latest = days
        .last()
        .ok_or(SourceError::Unusable("no day has every figure"))?;
    if now.duration_since(latest.opened) > MAX_AGE {
        return Err(SourceError::Unusable("the series stopped days ago"));
    }
    if latest.mvrv <= 0.0 {
        return Err(SourceError::Unusable("valuation not positive"));
    }

    // By date, not by position: a day with a figure missing leaves a gap.
    let week: Vec<&ClosedDay> = days
        .iter()
        .filter(|day| latest.opened.duration_since(day.opened) < DAY * 7)
        .collect();
    let is_flow_withheld = !week.iter().all(|day| day.is_plausible());
    let netflow_7d: f64 = week.iter().map(|day| day.netflow).sum();
    let valuations: Vec<f64> = series.data.iter().filter_map(Row::mvrv).collect();
    Ok(Metrics {
        as_of: latest.date.to_string(),
        mvrv: round2(latest.mvrv),
        mvrv_deviation: deviation(&valuations),
        netflow_1d: latest.plausible_netflow(),
        netflow_7d: (!is_flow_withheld && week.len() == WEEK).then(|| round2(netflow_7d)),
        reserve: (!is_flow_withheld).then(|| round2(latest.reserve)),
        is_flow_withheld,
        days: days
            .iter()
            .map(|day| Day {
                date: day.date,
                mvrv: round2(day.mvrv),
                netflow: day.plausible_netflow(),
                reserve: round2(day.reserve),
            })
            .collect(),
    })
}

pub async fn fetch(client: &Client) -> Result<Metrics, SourceError> {
    metrics(
        &answer(client.get(URL).query(&QUERY)).await?,
        Timestamp::now(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-12-22T15:00:00Z";

    /// Ten days to the 21st, with these net flows on the last ones.
    fn series(last_flows: &[f64]) -> Series {
        let data = (12..=21)
            .map(|day| {
                let from_end = 21 - day;
                let flow = last_flows
                    .len()
                    .checked_sub(from_end + 1)
                    .map_or(100.0, |index| last_flows[index]);
                Row {
                    time: format!("2026-12-{day}T00:00:00.000000000Z"),
                    flow_in: Some(format!("{}", 200_000.0 + flow)),
                    flow_out: Some("200000".to_owned()),
                    mvrv: Some("0.9149".to_owned()),
                    reserve: Some("2700000.5".to_owned()),
                }
            })
            .collect();
        Series { data }
    }

    fn read(series: &Series) -> Result<Metrics, SourceError> {
        metrics(series, NOW.parse().unwrap())
    }

    #[test]
    fn figures_are_dated_by_their_day() {
        let metrics = read(&series(&[-50.0])).unwrap();
        assert_eq!(metrics.as_of, "2026-12-21");
        assert_eq!(metrics.mvrv, 0.91);
        assert_eq!(metrics.netflow_1d, Some(-50.0));
        assert_eq!(metrics.netflow_7d, Some(550.0));
        assert_eq!(metrics.reserve, Some(2_700_000.5));
        assert_eq!(metrics.mvrv_deviation, None);
    }

    #[test]
    fn an_impossible_day_withholds_the_week_and_the_reserve() {
        let metrics = read(&series(&[-98_000.0, 20.0])).unwrap();
        assert!(metrics.is_flow_withheld);
        assert_eq!((metrics.netflow_7d, metrics.reserve), (None, None));
        assert_eq!(metrics.netflow_1d, Some(20.0));
        assert_eq!(read(&series(&[-98_000.0])).unwrap().netflow_1d, None);
        // Only that day is left out of the history.
        let flows: Vec<_> = metrics.days.iter().map(|day| day.netflow).collect();
        assert_eq!(flows.len(), 10);
        assert_eq!(flows[7..], [Some(100.0), None, Some(20.0)]);
    }

    #[test]
    fn an_incomplete_day_is_not_the_latest_and_leaves_a_gap() {
        let mut late = series(&[]);
        late.data[9].flow_out = None;
        assert_eq!(read(&late).unwrap().as_of, "2026-12-20");

        let mut gap = series(&[]);
        gap.data[6].reserve = None;
        assert_eq!(read(&gap).unwrap().netflow_7d, None);
    }

    #[test]
    fn a_series_that_stopped_is_not_today() {
        let read_at = |now: &str| metrics(&series(&[]), now.parse().unwrap());
        assert!(read_at("2026-12-24T00:00:00Z").is_ok());
        assert!(read_at("2026-12-24T00:00:01Z").is_err());
        assert!(read(&Series { data: Vec::new() }).is_err());
    }
}
