//! Reads the upstreams of one domain and writes what it could read.

pub mod bedrock;
pub mod classifier;
pub mod economy;
pub mod institutional;
pub mod keys;
pub mod news;
pub mod onchain;
pub mod options;
pub mod prediction;
pub mod price;

use std::fmt::Display;

use domain::freshness;
use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use store::{Dynamo, Table, WriteError};

/// How long a snapshot is kept.
const SNAPSHOT_DAYS: i64 = 90;

/// `{"domain": "price"}`, as the schedules send it. Any other value is refused:
/// guessing "everything" would spend the quota of every source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Domain {
    Price,
    Onchain,
    Options,
    Macro,
    News,
    Institutional,
    Prediction,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Request {
    pub domain: Domain,
}

/// An item ready to be stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub table: Table,
    pub body: Value,
    /// Epoch seconds. None is kept for ever.
    pub expires: Option<i64>,
}

impl Item {
    /// Leaves out the fields with no figure.
    pub fn new(
        table: Table,
        fields: &impl Serialize,
        expires: Option<i64>,
    ) -> Result<Self, serde_json::Error> {
        let mut item = Self::with_nulls(table, fields, expires)?;
        drop_nulls(&mut item.body);
        Ok(item)
    }

    /// Writes a null where there is no figure, for the items whose readers expect
    /// every field.
    pub fn with_nulls(
        table: Table,
        fields: &impl Serialize,
        expires: Option<i64>,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            table,
            body: serde_json::to_value(fields)?,
            expires,
        })
    }
}

/// Inside the readings of a snapshot too: their readers refuse a null.
fn drop_nulls(value: &mut Value) {
    if let Some(fields) = value.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
        fields.values_mut().for_each(drop_nulls);
    }
}

/// What a run did, by source. The names go to the log and to the caller.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub written: Vec<&'static str>,
    pub failed: Vec<&'static str>,
}

impl Report {
    /// A run that stored nothing because of a failure. A quiet one has no failure.
    pub fn is_lost(&self) -> bool {
        self.written.is_empty() && !self.failed.is_empty()
    }

    /// The value, or a line in the log and the source's name among the failed.
    pub fn kept<T, E: Display>(&mut self, name: &'static str, result: Result<T, E>) -> Option<T> {
        result
            .inspect_err(|error| {
                tracing::error!(source = name, %error, "not collected");
                self.failed.push(name);
            })
            .ok()
    }

    /// One after the other, and each source once in the report. One that fails
    /// ends those of its source: a hole in the middle would not be filled by the
    /// next run.
    pub async fn write_all(&mut self, store: &Dynamo, items: &[(&'static str, Item)]) {
        for of_a_source in items.chunk_by(|one, other| one.0 == other.0) {
            let name = of_a_source.first().map_or("", |(name, _)| name);
            let mut result = Ok(());
            for (_, item) in of_a_source {
                result = store.put(item.table, &item.body, item.expires).await;
                if result.is_err() {
                    break;
                }
            }
            if self.kept(name, result).is_some() {
                self.written.push(name);
            }
        }
    }

    pub async fn write(&mut self, store: &Dynamo, name: &'static str, item: &Item) {
        let result: Result<(), WriteError> = store.put(item.table, &item.body, item.expires).await;
        match result {
            Ok(()) => self.written.push(name),
            Err(error) => {
                tracing::error!(source = name, %error, "not written");
                self.failed.push(name);
            }
        }
    }
}

/// None of the closes, which come oldest first, once the newest is too old: what
/// is worked out from them would pass for a figure of today.
fn recent(closes: &[(Date, f64)], now: Timestamp) -> &[(Date, f64)] {
    match closes.last() {
        Some((day, _)) if freshness::DAY_BEFORE.allows(&day.to_string(), now) => closes,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_figure_is_left_out_at_any_depth() {
        let fields = serde_json::json!({"gold": {"price": 1, "change": null}, "cpi": null});
        let body = |item: Result<Item, _>| item.unwrap().body;
        assert_eq!(
            body(Item::new(Table::Macro, &fields, None)),
            serde_json::json!({"gold": {"price": 1}})
        );
        assert_eq!(body(Item::with_nulls(Table::Macro, &fields, None)), fields);
    }

    #[test]
    fn a_run_is_lost_when_nothing_is_stored_and_something_fails() {
        let is_lost = |written: &[&'static str], failed: &[&'static str]| {
            Report {
                written: written.to_vec(),
                failed: failed.to_vec(),
            }
            .is_lost()
        };
        assert!(is_lost(&[], &["coingecko"]));
        assert!(!is_lost(&["binance_spot"], &["coingecko"]));
        assert!(!is_lost(&[], &[]));
    }

    #[test]
    fn closes_that_stopped_are_not_used() {
        let closes = [("2026-12-18".parse().unwrap(), 1.0)];
        let on = |now: &str| recent(&closes, now.parse().unwrap()).len();
        assert_eq!(on("2026-12-21T23:00:00Z"), 1);
        assert_eq!(on("2026-12-22T00:00:00Z"), 0);
    }

    #[test]
    fn only_a_known_domain_is_collected() {
        let read = serde_json::from_str::<Request>;
        assert_eq!(
            read(r#"{"domain": "price"}"#).unwrap().domain,
            Domain::Price
        );
        assert!(read(r#"{"domain": "everything"}"#).is_err());
        assert!(read("{}").is_err());
    }
}
