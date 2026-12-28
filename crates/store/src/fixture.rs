use std::collections::HashMap;
use std::path::Path;

use domain::stored::FearAndGreed;
use jiff::Timestamp;
use serde_json::Value;
use thiserror::Error;

use crate::query::{Query, Range, Table};

#[derive(Debug, Error)]
pub enum FixtureError {
    #[error("the fixture could not be read: {0}")]
    Read(#[from] std::io::Error),
    #[error("the fixture is not a map of table to items: {0}")]
    Parse(#[from] serde_json::Error),
}

/// Items by table name, as they are stored, in a JSON file.
pub struct Fixture {
    tables: HashMap<String, Vec<Value>>,
}

impl Fixture {
    pub fn open(path: &Path) -> Result<Self, FixtureError> {
        Self::parse(&std::fs::read_to_string(path)?)
    }

    pub fn parse(json: &str) -> Result<Self, FixtureError> {
        Ok(Self {
            tables: serde_json::from_str(json)?,
        })
    }

    /// The moment of its newest price. Its figures are only recent then.
    pub fn moment(&self) -> Option<Timestamp> {
        let prices = self.tables.get(Table::Prices.layout().0)?;
        prices
            .iter()
            .filter_map(|item| item["timestamp"].as_str()?.parse().ok())
            .max()
    }

    /// Not a table: the API reads it from its site.
    pub fn fear_and_greed(&self) -> Option<FearAndGreed> {
        let index = self.tables.get("fear-and-greed")?.first()?;
        serde_json::from_value(index.clone()).ok()
    }

    pub(crate) fn items(&self, query: &Query) -> Vec<Value> {
        let (table, partition_key, sort_key) = query.table.layout();
        let sort_value = |item: &Value| item[sort_key].as_str().unwrap_or_default().to_owned();
        let mut items: Vec<Value> = self
            .tables
            .get(table)
            .into_iter()
            .flatten()
            .filter(|item| item[partition_key] == query.partition)
            .filter(|item| match &query.range {
                Range::Since(since) => sort_value(item) >= *since,
                Range::Newest(_) => true,
            })
            .cloned()
            .collect();
        items.sort_by_key(sort_value);
        if let Range::Newest(count) = query.range {
            items.drain(..items.len().saturating_sub(count));
        }
        items
    }
}
