//! Consumer prices, all items. Not seasonally adjusted: it is the series the
//! yearly inflation is quoted from.

use std::collections::BTreeMap;

use domain::collected::Inflation;
use domain::indicators::round2;
use jiff::ToSpan;
use jiff::civil::Date;
use reqwest::{Client, RequestBuilder};
use serde::Deserialize;

use crate::{SourceError, answer};

const BASE_URL: &str = "https://api.bls.gov/publicAPI";
const SERIES: &str = "CUUR0000SA0";

#[derive(Debug, Deserialize)]
pub struct Answer {
    status: String,
    #[serde(rename = "Results")]
    results: Results,
}

#[derive(Debug, Deserialize)]
struct Results {
    #[serde(default)]
    series: Vec<Series>,
}

#[derive(Debug, Deserialize)]
struct Series {
    data: Vec<Row>,
}

#[derive(Debug, Deserialize)]
struct Row {
    year: String,
    /// `M01` to `M12`; `M13` is the mean of the year.
    period: String,
    /// `-` for a month that was never published, such as October 2025.
    value: String,
}

fn month(row: &Row) -> Option<(Date, f64)> {
    let month = row.period.strip_prefix('M')?.parse().ok()?;
    let date = Date::new(row.year.parse().ok()?, month, 1).ok()?;
    let index: f64 = row.value.parse().ok()?;
    (index.is_finite() && index > 0.0).then_some((date, index))
}

/// The newest month that also has the one a year before. The month before it is
/// the last one published.
pub fn inflation(answer: &Answer) -> Result<Inflation, SourceError> {
    if answer.status != "REQUEST_SUCCEEDED" {
        return Err(SourceError::Unusable("the request was not processed"));
    }
    let rows = answer.results.series.iter().flat_map(|series| &series.data);
    let months: BTreeMap<Date, f64> = rows.filter_map(month).collect();
    let change = |now: f64, before: f64| round2((now / before - 1.0) * 100.0);
    months
        .iter()
        .rev()
        .find_map(|(date, index)| {
            let year_ago = months.get(&date.checked_sub(1.year()).ok()?)?;
            let (_, before) = months.range(..date).next_back()?;
            Some(Inflation {
                date: date.to_string(),
                index_value: *index,
                yoy_change_pct: change(*index, *year_ago),
                mom_change_pct: change(*index, *before),
                series_id: SERIES.to_owned(),
            })
        })
        .ok_or(SourceError::Unusable("no month with one a year before"))
}

/// Without a key it is the first version, which refuses the call once others
/// behind the same address have used up the day. That is most of the time.
fn request(client: &Client, key: Option<&str>) -> RequestBuilder {
    match key {
        Some(key) => client
            .get(format!("{BASE_URL}/v2/timeseries/data/{SERIES}"))
            .query(&[("registrationkey", key)]),
        None => client.get(format!("{BASE_URL}/v1/timeseries/data/{SERIES}")),
    }
}

/// Three years, as both versions answer when no years are asked for.
pub async fn fetch(client: &Client, key: Option<&str>) -> Result<Inflation, SourceError> {
    inflation(&answer(request(client, key)).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(rows: &[(&str, &str, &str)]) -> Result<Inflation, SourceError> {
        let rows: Vec<String> = rows
            .iter()
            .map(|(year, period, value)| {
                format!(r#"{{"year": "{year}", "period": "{period}", "value": "{value}"}}"#)
            })
            .collect();
        let json = format!(
            r#"{{"status": "REQUEST_SUCCEEDED", "Results": {{"series": [{{"data": [{}]}}]}}}}"#,
            rows.join(",")
        );
        inflation(&serde_json::from_str(&json).unwrap())
    }

    #[test]
    fn a_month_whose_base_was_never_published_is_passed_over() {
        let rows = [
            ("2026", "M10", "337.476"),
            ("2026", "M09", "330.0"),
            ("2026", "M08", "329.0"),
            ("2025", "M13", "999.0"),
            ("2025", "M10", "-"),
            ("2025", "M09", "320.0"),
        ];
        let reading = read(&rows).unwrap();
        assert_eq!(reading.date, "2026-09-01");
        assert_eq!(
            (reading.yoy_change_pct, reading.mom_change_pct),
            (3.13, 0.3)
        );
        assert!(read(&rows[..5]).is_err());
    }

    #[test]
    fn a_refused_request_is_not_an_empty_one() {
        let refused = r#"{"status": "REQUEST_NOT_PROCESSED", "Results": {}}"#;
        let error = inflation(&serde_json::from_str(refused).unwrap());
        assert_eq!(
            error.unwrap_err().to_string(),
            "unusable answer: the request was not processed"
        );
    }

    #[test]
    fn the_key_decides_the_version() {
        let url = |key| {
            let request = request(&Client::new(), key).build().unwrap();
            (
                request.url().path().to_owned(),
                request.url().query().map(str::to_owned),
            )
        };
        let (path, query) = url(Some("k"));
        assert!(path.contains("/v2/"));
        assert_eq!(query.as_deref(), Some("registrationkey=k"));
        let (path, query) = url(None);
        assert!(path.contains("/v1/"));
        assert_eq!(query, None);
    }
}
