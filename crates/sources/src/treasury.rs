//! The 10-year yield, from the daily par yield curve. A file for each year.

use domain::collected::TenYearYield;
use domain::indicators::round2;
use jiff::civil::Date;
use reqwest::{Client, StatusCode};

use crate::{SourceError, page};

const BASE_URL: &str = "https://home.treasury.gov/resource-center/data-chart-center/interest-rates/daily-treasury-rates.csv";
const COLUMN: &str = "10 Yr";

/// Day and percent, in the order of the file.
pub fn yields(file: &str) -> Result<Vec<(Date, f64)>, SourceError> {
    let mut lines = file.lines();
    let column = lines
        .next()
        .and_then(|names| {
            names
                .split(',')
                .position(|name| name.trim_matches('"') == COLUMN)
        })
        .ok_or(SourceError::Unusable("no 10-year column"))?;
    Ok(lines
        .filter_map(|line| {
            let cells: Vec<&str> = line.split(',').collect();
            let day = Date::strptime("%m/%d/%Y", cells.first()?).ok()?;
            let percent: f64 = cells.get(column)?.trim().parse().ok()?;
            percent.is_finite().then_some((day, percent))
        })
        .collect())
}

pub fn ten_year(mut days: Vec<(Date, f64)>) -> Result<TenYearYield, SourceError> {
    days.sort_by_key(|(day, _)| *day);
    let [.., (_, before), (day, percent)] = days.as_slice() else {
        return Err(SourceError::Unusable("fewer than two days"));
    };
    if *percent < 0.0 {
        return Err(SourceError::Unusable("negative yield"));
    }
    Ok(TenYearYield {
        date: day.to_string(),
        yield_pct: *percent,
        change_1d: round2(percent - before),
        series_id: "treasury_par_10y",
    })
}

async fn fetch_year(client: &Client, year: i16) -> Result<Vec<(Date, f64)>, SourceError> {
    let request = client.get(format!("{BASE_URL}/{year}/all")).query(&[
        ("type", "daily_treasury_yield_curve"),
        ("field_tdr_date_value", &year.to_string()),
        ("_format", "csv"),
    ]);
    yields(&page(request).await?)
}

/// A year has no file until its first day is published.
fn or_no_file(
    year: Result<Vec<(Date, f64)>, SourceError>,
) -> Result<Vec<(Date, f64)>, SourceError> {
    match year {
        Err(SourceError::Request(error)) if error.status() == Some(StatusCode::NOT_FOUND) => {
            Ok(Vec::new())
        }
        other => other,
    }
}

/// The first two days of January need the last ones of the year before.
pub async fn fetch(client: &Client, today: Date) -> Result<TenYearYield, SourceError> {
    let mut days = fetch_year(client, today.year()).await;
    if today.month() == 1 {
        days = or_no_file(days);
    }
    let mut days = days?;
    if today.month() == 1 && days.len() < 2 {
        days.extend(fetch_year(client, today.year() - 1).await?);
    }
    ten_year(days)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_column_is_found_by_name() {
        let file = "Date,\"1 Mo\",\"10 Yr\",\"20 Yr\"\n12/22/2026,4.3,5.02,5.4\n\
                    12/21/2026,4.3,,5.4\n12/18/2026,4.3,4.98,5.4\n";
        let reading = ten_year(yields(file).unwrap()).unwrap();
        assert_eq!(reading.date, "2026-12-22");
        assert_eq!((reading.yield_pct, reading.change_1d), (5.02, 0.04));
        assert!(yields("<!doctype html>").is_err());
        assert!(ten_year(yields("Date,\"10 Yr\"\n12/22/2026,5.02\n").unwrap()).is_err());
    }

    #[test]
    fn only_a_missing_file_is_an_empty_year() {
        let answered = |status| {
            let answer =
                reqwest::Response::from(http::Response::builder().status(status).body("").unwrap());
            or_no_file(Err(answer.error_for_status().unwrap_err().into()))
        };
        assert_eq!(answered(404).unwrap(), []);
        assert!(answered(503).is_err());
    }
}
