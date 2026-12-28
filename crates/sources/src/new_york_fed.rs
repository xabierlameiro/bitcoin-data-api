//! The effective federal funds rate and the overnight reverse repo. No key.

use std::collections::BTreeMap;

use domain::collected::FedFunds;
use jiff::ToSpan;
use jiff::civil::Date;
use reqwest::Client;
use serde::Deserialize;

use crate::{SourceError, answer};

const BASE_URL: &str = "https://markets.newyorkfed.org/api";
/// Reaches the week before the last release of the balance sheet, holidays
/// included.
const REPO_DAYS: i64 = 28;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rates {
    ref_rates: Vec<Rate>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rate {
    effective_date: Date,
    percent_rate: f64,
    target_rate_from: f64,
    target_rate_to: f64,
}

/// The range is the one in force on the day of the rate, so it changes a day
/// after the committee does.
pub fn fed_funds(rates: &Rates) -> Result<FedFunds, SourceError> {
    let rate = rates
        .ref_rates
        .iter()
        .max_by_key(|rate| rate.effective_date)
        .ok_or(SourceError::Unusable("no rate"))?;
    if rate.target_rate_from < 0.0 || rate.target_rate_to < rate.target_rate_from {
        return Err(SourceError::Unusable("the target range is not a range"));
    }
    Ok(FedFunds {
        date: rate.effective_date.to_string(),
        target_rate_lower: rate.target_rate_from,
        target_rate_upper: rate.target_rate_to,
        effective_rate: rate.percent_rate,
        source: "new_york_fed",
    })
}

#[derive(Debug, Deserialize)]
pub struct Operations {
    repo: OperationList,
}

#[derive(Debug, Deserialize)]
struct OperationList {
    operations: Vec<Operation>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Operation {
    operation_date: Date,
    /// Dollars.
    total_amt_accepted: f64,
}

/// Billions by day, oldest first. A few days also have a test operation of a
/// small amount, so the largest of the day is taken.
pub fn reverse_repo(operations: &Operations) -> Vec<(Date, f64)> {
    let mut days: BTreeMap<Date, f64> = BTreeMap::new();
    for operation in &operations.repo.operations {
        let largest = days.entry(operation.operation_date).or_default();
        *largest = largest.max(operation.total_amt_accepted / 1e9);
    }
    days.into_iter().collect()
}

pub async fn fetch_fed_funds(client: &Client) -> Result<FedFunds, SourceError> {
    let url = format!("{BASE_URL}/rates/unsecured/effr/last/1.json");
    fed_funds(&answer(client.get(url)).await?)
}

pub async fn fetch_reverse_repo(
    client: &Client,
    today: Date,
) -> Result<Vec<(Date, f64)>, SourceError> {
    let since = today.saturating_sub(REPO_DAYS.days());
    let request = client
        .get(format!(
            "{BASE_URL}/rp/reverserepo/propositions/search.json"
        ))
        .query(&[("startDate", since.to_string())]);
    Ok(reverse_repo(&answer(request).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_operation_does_not_replace_the_real_one() {
        let operations = serde_json::from_str(
            r#"{"repo": {"operations": [
                {"operationDate": "2026-05-13", "totalAmtAccepted": 2500000000},
                {"operationDate": "2026-05-13", "totalAmtAccepted": 47000000},
                {"operationDate": "2026-05-12", "totalAmtAccepted": 0}]}}"#,
        )
        .unwrap();
        let days: Vec<_> = reverse_repo(&operations)
            .into_iter()
            .map(|(date, billions)| (date.to_string(), billions))
            .collect();
        assert_eq!(
            days,
            [("2026-05-12".into(), 0.0), ("2026-05-13".into(), 2.5)]
        );
    }

    #[test]
    fn no_rate_or_no_range_is_refused() {
        let read = |json| fed_funds(&serde_json::from_str(json).unwrap());
        assert!(read(r#"{"refRates": []}"#).is_err());
        assert!(
            read(
                r#"{"refRates": [{"effectiveDate": "2026-12-21", "percentRate": 4.1,
                    "targetRateFrom": 4.25, "targetRateTo": 4.0}]}"#
            )
            .is_err()
        );
    }
}
