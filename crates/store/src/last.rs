//! What a collector needs of what is already stored.

use std::collections::HashSet;

use domain::calendar::parse_day;
use domain::collected::{BITCOIN, ECONOMY, FUNDS, LastKnown, NETWORK};
use domain::stored::LastSession;
use jiff::civil::Date;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::Store;
use crate::query::{Query, Range, ReadError, Table};

impl Store {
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
    pub async fn headlines_since(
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

    /// The newest session. None only when there is none: one that cannot be
    /// understood is an error, not an empty table.
    pub async fn last_session(&self) -> Result<Option<LastSession>, ReadError> {
        let query = Query {
            table: Table::Institutional,
            partition: FUNDS,
            range: Range::Newest(1),
            fields: &[
                "date",
                "collected_on",
                "flows",
                "total_net_flow_btc",
                "total_net_flow_usd",
                "flow_source_status",
                "liquidations_long_24h_usd",
                "liquidations_short_24h_usd",
            ],
        };
        last_session(self.items(&query).await?)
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

    /// The days with a Coin Metrics figure among the snapshots from a moment on.
    pub async fn valued_days(&self, since: String) -> Result<HashSet<Date>, ReadError> {
        let query = Query {
            table: Table::Onchain,
            partition: NETWORK,
            range: Range::Since(since),
            fields: &["coinmetrics_as_of"],
        };
        let snapshots = self.items(&query).await?;
        Ok(snapshots
            .iter()
            .filter_map(|item| parse_day(item.get("coinmetrics_as_of")?.as_str()?))
            .collect())
    }
}

fn last_session(mut sessions: Vec<Value>) -> Result<Option<LastSession>, ReadError> {
    sessions
        .pop()
        .map(|session| serde_json::from_value(session).map_err(|_| ReadError::Shape("funds")))
        .transpose()
}

/// From items that come oldest first.
fn newest<T: DeserializeOwned>(items: &[Value], field: &str) -> Option<T> {
    items
        .iter()
        .rev()
        .find_map(|item| serde_json::from_value(item.get(field)?.clone()).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn funds_that_cannot_be_read_are_not_an_empty_table() {
        let read = |flows| {
            last_session(vec![serde_json::json!({
                "date": "x", "flows": flows, "total_net_flow_btc": 0, "total_net_flow_usd": 0
            })])
        };
        assert!(last_session(Vec::new()).unwrap().is_none());
        assert!(read(serde_json::json!([])).unwrap().is_some());
        assert!(read(serde_json::json!([{"fund": "IBIT"}])).is_err());
        assert!(read(Value::Null).is_err());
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
