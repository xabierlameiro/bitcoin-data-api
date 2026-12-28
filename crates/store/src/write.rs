use aws_sdk_dynamodb::error::DisplayErrorContext;
use aws_sdk_dynamodb::types::AttributeValue;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;
use thiserror::Error;

use crate::{Dynamo, Table};

/// The attribute the tables expire on, in epoch seconds. DynamoDB ignores any
/// other type without a word and the item stays for ever.
const EXPIRY: &str = "ttl";

#[derive(Debug, Error)]
pub enum WriteError {
    #[error("the write failed: {0}")]
    Put(String),
    #[error("the item could not be encoded: {0}")]
    Encode(#[from] serde_dynamo::Error),
    #[error("the item has no {0}")]
    Key(&'static str),
    #[error("a fixture is not written")]
    ReadOnly,
}

pub fn expires_in_days(now: Timestamp, days: i64) -> i64 {
    now.as_second() + SignedDuration::from_hours(days * 24).as_secs()
}

impl Dynamo {
    pub(crate) async fn put(
        &self,
        table: Table,
        item: &Value,
        expires: Option<i64>,
    ) -> Result<(), WriteError> {
        let mut item: std::collections::HashMap<String, AttributeValue> =
            serde_dynamo::to_item(item)?;
        if let Some(expires) = expires {
            item.insert(EXPIRY.to_owned(), AttributeValue::N(expires.to_string()));
        }
        self.client
            .put_item()
            .table_name(self.table_name(table))
            .set_item(Some(item))
            .send()
            .await
            .map_err(|error| WriteError::Put(DisplayErrorContext(&error).to_string()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde::Serialize;

    use super::*;

    #[test]
    fn numbers_are_written_in_full_and_absent_fields_not_at_all() {
        #[derive(Serialize)]
        struct Item {
            large: f64,
            small: f64,
            whole: f64,
            #[serde(skip_serializing_if = "Option::is_none")]
            absent: Option<f64>,
        }
        let item: std::collections::HashMap<String, AttributeValue> = serde_dynamo::to_item(Item {
            large: 911_270_942_698.0,
            small: 0.000_000_1,
            whole: 45_264.0,
            absent: None,
        })
        .unwrap();
        let number = |name: &str| item[name].as_n().unwrap().as_str();
        assert_eq!(number("large"), "911270942698");
        assert_eq!(number("small"), "0.0000001");
        assert_eq!(number("whole"), "45264");
        assert!(!item.contains_key("absent"));
    }

    #[test]
    fn expiry_is_in_seconds() {
        let now = "2026-12-22T19:04:35.523Z".parse().unwrap();
        assert_eq!(expires_in_days(now, 90), 1_805_742_275);
    }
}
