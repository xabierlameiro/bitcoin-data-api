use std::collections::HashMap;

use aws_sdk_dynamodb::Client;
use aws_sdk_dynamodb::error::DisplayErrorContext;
use aws_sdk_dynamodb::types::AttributeValue;
use domain::calendar::parse_day;
use domain::collected::{BITCOIN, ECONOMY, FUNDS, LastKnown};
use domain::stored::EtfFund;
use jiff::civil::Date;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::query::{Query, Range, ReadError, Table};

#[derive(Clone)]
pub struct Dynamo {
    pub(crate) client: Client,
    table_prefix: String,
}

impl Dynamo {
    pub fn new(config: &aws_config::SdkConfig, table_prefix: String) -> Self {
        Self {
            client: Client::new(config),
            table_prefix,
        }
    }

    pub(crate) fn table_name(&self, table: Table) -> String {
        format!("{}-{}", self.table_prefix, table.layout().0)
    }

    pub(crate) async fn items(&self, query: &Query) -> Result<Vec<Value>, ReadError> {
        let (_, partition_key, sort_key) = query.table.layout();
        let mut condition = "#pk = :pk".to_owned();
        // Every name goes through an alias: several are reserved words.
        let mut names = HashMap::from([("#pk".to_owned(), partition_key.to_owned())]);
        let mut values = HashMap::from([(
            ":pk".to_owned(),
            AttributeValue::S(query.partition.to_owned()),
        )]);
        if let Range::Since(since) = &query.range {
            condition.push_str(" AND #sk >= :since");
            names.insert("#sk".to_owned(), sort_key.to_owned());
            values.insert(":since".to_owned(), AttributeValue::S(since.clone()));
        }
        let wanted = match query.range {
            Range::Newest(count) => Some(count),
            Range::Since(_) => None,
        };

        let mut request = self
            .client
            .query()
            .table_name(self.table_name(query.table))
            .key_condition_expression(condition)
            .scan_index_forward(wanted.is_none())
            .set_limit(wanted.and_then(|count| i32::try_from(count).ok()))
            .set_expression_attribute_values(Some(values));
        if !query.fields.is_empty() {
            let (projection, aliases) = projection(query.fields);
            names.extend(aliases);
            request = request.projection_expression(projection);
        }

        // A query stops at 1 MB, long before the end of three months of hourly
        // items, and says nothing about it except by handing over a key.
        let mut pages = request
            .set_expression_attribute_names(Some(names))
            .into_paginator()
            .send();
        let mut items: Vec<Value> = Vec::new();
        while let Some(page) = pages.next().await {
            let page =
                page.map_err(|error| ReadError::Query(DisplayErrorContext(&error).to_string()))?;
            items.extend(serde_dynamo::from_items::<_, Value>(
                page.items.unwrap_or_default(),
            )?);
            if wanted.is_some_and(|count| items.len() >= count) {
                break;
            }
        }
        if let Some(count) = wanted {
            items.truncate(count);
            items.reverse();
        }
        Ok(items)
    }

    /// The newest daily closes, oldest first. A bar without one is skipped.
    pub async fn daily_closes(&self, days: usize) -> Result<Vec<(Date, f64)>, ReadError> {
        let query = Query {
            table: Table::DailyBars,
            partition: BITCOIN,
            range: Range::Newest(days),
            fields: &["date", "close"],
        };
        let bars = self.items(&query).await?;
        Ok(bars
            .iter()
            .filter_map(|bar| Some((parse_day(bar["date"].as_str()?)?, bar["close"].as_f64()?)))
            .collect())
    }

    /// The headlines of a publisher from a moment on.
    pub async fn headlines(
        &self,
        publisher: &'static str,
        since: String,
    ) -> Result<Vec<Value>, ReadError> {
        self.items(&Query {
            table: Table::News,
            partition: publisher,
            range: Range::Since(since),
            fields: &[],
        })
        .await
    }

    /// The funds of the newest session. Empty only when there is no session: one
    /// that cannot be understood is an error, not a table without funds.
    pub async fn last_funds(&self) -> Result<Vec<EtfFund>, ReadError> {
        let query = Query {
            table: Table::Institutional,
            partition: FUNDS,
            range: Range::Newest(1),
            fields: &["flows"],
        };
        let sessions = self.items(&query).await?;
        funds(&sessions)
    }

    /// The newest of each reading, among the snapshots of a day.
    pub async fn last_known(&self) -> Result<LastKnown, ReadError> {
        let query = Query {
            table: Table::Macro,
            partition: ECONOMY,
            range: Range::Newest(24),
            fields: &["m2", "cpi", "fed_net_liquidity"],
        };
        let snapshots = self.items(&query).await?;
        Ok(LastKnown {
            money: newest(&snapshots, "m2"),
            inflation: newest(&snapshots, "cpi"),
            liquidity: newest(&snapshots, "fed_net_liquidity"),
        })
    }
}

fn funds(sessions: &[Value]) -> Result<Vec<EtfFund>, ReadError> {
    if sessions.is_empty() {
        return Ok(Vec::new());
    }
    newest(sessions, "flows").ok_or(ReadError::Shape("funds"))
}

/// From items that come oldest first.
fn newest<T: DeserializeOwned>(items: &[Value], field: &str) -> Option<T> {
    items
        .iter()
        .rev()
        .find_map(|item| serde_json::from_value(item.get(field)?.clone()).ok())
}

fn projection(fields: &[&str]) -> (String, HashMap<String, String>) {
    let mut aliases = HashMap::new();
    let paths: Vec<String> = fields
        .iter()
        .map(|field| {
            let segments: Vec<String> = field
                .split('.')
                .map(|name| {
                    let alias = format!("#{name}");
                    aliases.insert(alias.clone(), name.to_owned());
                    alias
                })
                .collect();
            segments.join(".")
        })
        .collect();
    (paths.join(", "), aliases)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_paths_get_one_alias_per_name() {
        let (expression, aliases) = projection(&["m2.date", "m2.value"]);
        assert_eq!(expression, "#m2.#date, #m2.#value");
        assert_eq!(aliases.len(), 3);
        assert_eq!(aliases["#value"], "value");
    }

    #[test]
    fn funds_that_cannot_be_read_are_not_an_empty_table() {
        assert!(funds(&[]).unwrap().is_empty());
        assert!(funds(&[serde_json::json!({"flows": [{"fund": "IBIT"}]})]).is_err());
        assert!(funds(&[serde_json::json!({})]).is_err());
    }

    #[test]
    fn the_newest_item_with_the_field_is_read() {
        let items = [
            serde_json::json!({"a": 1}),
            serde_json::json!({"a": 2}),
            serde_json::json!({"a": "x"}),
            serde_json::json!({}),
        ];
        assert_eq!(newest::<u8>(&items, "a"), Some(2));
        assert_eq!(newest::<u8>(&items, "b"), None);
    }
}
