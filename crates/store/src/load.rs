//! Which items the document needs. A table that fails costs its own section and
//! nothing else, and is logged by name.

use domain::headlines::outlets;
use domain::history::{FundingRow, MacroRow, OnchainRow};
use domain::snapshot::{Background, Inputs, Loaded, newest_first};
use domain::stored::{Headline, Options, PredictionTargets};
use futures_util::future::join_all;
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::Store;
use crate::query::{Query, Range, Table};

/// How long the collectors keep hourly snapshots.
const SNAPSHOT_DAYS: i64 = 90;
const PREDICTION_DAYS: i64 = 365;
const SESSIONS: usize = 70;
/// Enough for the 200-day EMA to forget where it started.
const DAILY_BARS: usize = 1000;
const HEADLINES_PER_PUBLISHER: usize = 10;

#[derive(Deserialize)]
struct MacroFields {
    snapshot_at: String,
    fed_net_liquidity: Option<LiquidityFields>,
    m2: Option<GrowthFields>,
}

#[derive(Deserialize)]
struct LiquidityFields {
    net_liquidity_bil: f64,
}

#[derive(Deserialize)]
struct GrowthFields {
    yoy_change_pct: f64,
}

#[derive(Deserialize)]
struct OnchainFields {
    timestamp: String,
    coinmetrics_as_of: Option<String>,
    mvrv: Option<f64>,
    exchange_netflow_24h_btc: Option<f64>,
    exchange_reserve_btc: Option<f64>,
    exchange_flow_status: Option<String>,
}

#[derive(Deserialize)]
struct FundingFields {
    timestamp: String,
    funding_rate_pct: f64,
}

/// Before December 2026 they were Deribit's, so the newest of the two is the one
/// in use.
fn newer(binance: Loaded<Options>, deribit: Loaded<Options>) -> Loaded<Options> {
    match (binance, deribit) {
        (Loaded::Found(binance), Loaded::Found(deribit)) => {
            Loaded::Found(if deribit.timestamp > binance.timestamp {
                deribit
            } else {
                binance
            })
        }
        (Loaded::Empty, deribit) => deribit,
        (binance, _) => binance,
    }
}

impl Store {
    /// The current readings.
    pub async fn inputs(&self) -> Inputs {
        let latest = |table, partition| self.newest(table, partition);
        let (
            price,
            bars,
            economy,
            onchain,
            etf_sessions,
            funding,
            options,
            deribit,
            headlines,
            prediction,
        ) = tokio::join!(
            latest(Table::Prices, "BTCUSD"),
            self.list_up_to_now(Query {
                table: Table::DailyBars,
                partition: "BTCUSD",
                range: Range::Newest(DAILY_BARS),
                fields: &["date", "high", "low", "close"],
            }),
            self.newest(Table::Macro, "COMPOSITE"),
            self.newest(Table::Onchain, "MEMPOOL"),
            self.list_up_to_now(Query {
                table: Table::Institutional,
                partition: "ETF_AGGREGATE",
                range: Range::Newest(SESSIONS),
                fields: &[],
            }),
            self.newest(Table::Options, "binance"),
            self.newest(Table::Options, "binance_options"),
            self.newest(Table::Options, "deribit"),
            self.headlines(),
            self.newest(Table::Predictions, "PREDICTION"),
        );
        Inputs {
            price,
            bars,
            economy,
            onchain,
            etf_sessions,
            funding,
            options: newer(options, deribit),
            headlines,
            prediction,
        }
    }

    /// Three months of snapshots and a year of predictions. `fear_and_greed` is
    /// not in the store, so it is left as failed for the caller to fill.
    pub async fn background(&self, now: Timestamp) -> Background {
        let since = |days| Range::Since((now - SignedDuration::from_hours(24 * days)).to_string());
        let (economy, onchain, funding, predictions) = tokio::join!(
            self.list::<MacroFields>(Query {
                table: Table::Macro,
                partition: "COMPOSITE",
                range: since(SNAPSHOT_DAYS),
                fields: &[
                    "snapshot_at",
                    "fed_net_liquidity.net_liquidity_bil",
                    "m2.yoy_change_pct",
                ],
            }),
            self.list::<OnchainFields>(Query {
                table: Table::Onchain,
                partition: "MEMPOOL",
                range: since(SNAPSHOT_DAYS),
                fields: &[
                    "timestamp",
                    "coinmetrics_as_of",
                    "mvrv",
                    "exchange_netflow_24h_btc",
                    "exchange_reserve_btc",
                    "exchange_flow_status",
                ],
            }),
            self.list::<FundingFields>(Query {
                table: Table::Options,
                partition: "binance",
                range: since(SNAPSHOT_DAYS),
                fields: &["timestamp", "funding_rate_pct"],
            }),
            self.list::<PredictionTargets>(Query {
                table: Table::Predictions,
                partition: "PREDICTION",
                range: since(PREDICTION_DAYS),
                fields: &["created_at", "baseline_price_usd", "price_targets"],
            }),
        );
        Background {
            economy: map(economy, |row| MacroRow {
                snapshot_at: row.snapshot_at,
                net_liquidity_bil: row.fed_net_liquidity.map(|fed| fed.net_liquidity_bil),
                m2_yoy_pct: row.m2.map(|m2| m2.yoy_change_pct),
            }),
            onchain: map(onchain, |row| OnchainRow {
                is_flow_withheld: row.exchange_flow_status.as_deref() == Some("withheld"),
                timestamp: row.timestamp,
                coinmetrics_as_of: row.coinmetrics_as_of,
                mvrv: row.mvrv,
                exchange_netflow_24h_btc: row.exchange_netflow_24h_btc,
                exchange_reserve_btc: row.exchange_reserve_btc,
            }),
            funding: map(funding, |row| FundingRow {
                timestamp: row.timestamp,
                funding_rate_pct: row.funding_rate_pct,
            }),
            predictions,
            fear_and_greed: Loaded::Failed,
        }
    }

    /// The newest item. One that does not parse is a failure, not an absence:
    /// falling back to an older one would hide it.
    async fn newest<T: DeserializeOwned>(
        &self,
        table: Table,
        partition: &'static str,
    ) -> Loaded<T> {
        let query = Query {
            table,
            partition,
            range: Range::Newest(1),
            fields: &[],
        };
        match self.items(&query).await {
            Ok(items) => match items.into_iter().next().map(serde_json::from_value) {
                Some(Ok(item)) => Loaded::Found(item),
                Some(Err(error)) => failed(&query, &error),
                None => empty(&query),
            },
            Err(error) => failed(&query, &error),
        }
    }

    /// A list skips the items that do not parse: one bad row from months ago
    /// must not blank the rest.
    async fn list<T: DeserializeOwned>(&self, query: Query) -> Loaded<Vec<T>> {
        match self.items(&query).await {
            Ok(items) => parse_list(&query, items),
            Err(error) => failed(&query, &error),
        }
    }

    /// A list whose last item is the current reading. If that one does not parse
    /// the table has failed: the one before it would pass for today's.
    async fn list_up_to_now<T: DeserializeOwned>(&self, query: Query) -> Loaded<Vec<T>> {
        let items = match self.items(&query).await {
            Ok(items) => items,
            Err(error) => return failed(&query, &error),
        };
        match items.last().cloned().map(serde_json::from_value::<T>) {
            Some(Err(error)) => failed(&query, &error),
            Some(Ok(_)) | None => parse_list(&query, items),
        }
    }

    async fn headlines(&self) -> Loaded<Vec<Headline>> {
        let of = |partition| {
            self.list::<Headline>(Query {
                table: Table::News,
                partition,
                range: Range::Newest(HEADLINES_PER_PUBLISHER),
                fields: &[],
            })
        };
        let pages = join_all(outlets().into_iter().map(of)).await;
        let has_failed = pages.iter().any(Loaded::has_failed);
        let mut headlines: Vec<Headline> = pages
            .iter()
            .filter_map(Loaded::get)
            .flatten()
            .cloned()
            .collect();
        newest_first(&mut headlines);
        match (headlines.is_empty(), has_failed) {
            (false, _) => Loaded::Found(headlines),
            (true, true) => Loaded::Failed,
            (true, false) => {
                tracing::warn!(table = ?Table::News, "nothing stored");
                Loaded::Empty
            }
        }
    }
}

fn parse<T: DeserializeOwned>(item: Value) -> Option<T> {
    serde_json::from_value(item).ok()
}

fn parse_list<T: DeserializeOwned>(query: &Query, items: Vec<Value>) -> Loaded<Vec<T>> {
    if items.is_empty() {
        return empty(query);
    }
    let found = items.len();
    let rows: Vec<T> = items.into_iter().filter_map(parse).collect();
    let skipped = found - rows.len();
    if rows.is_empty() {
        return failed(query, &"no item could be parsed");
    }
    if skipped > 0 {
        tracing::warn!(table = ?query.table, partition = query.partition, skipped, "items skipped");
    }
    Loaded::Found(rows)
}

fn empty<T>(query: &Query) -> Loaded<T> {
    // Most publishers have nothing: `headlines` warns when none of them has.
    if query.table != Table::News {
        tracing::warn!(table = ?query.table, partition = query.partition, "nothing stored");
    }
    Loaded::Empty
}

fn map<T, U>(rows: Loaded<Vec<T>>, convert: impl Fn(T) -> U) -> Loaded<Vec<U>> {
    match rows {
        Loaded::Found(rows) => Loaded::Found(rows.into_iter().map(convert).collect()),
        Loaded::Empty => Loaded::Empty,
        Loaded::Failed => Loaded::Failed,
    }
}

fn failed<T>(query: &Query, error: &dyn std::fmt::Display) -> Loaded<T> {
    tracing::error!(table = ?query.table, partition = query.partition, %error, "read failed");
    Loaded::Failed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Fixture;

    fn store(json: &str) -> Store {
        Store::Fixture(Fixture::parse(json).unwrap())
    }

    #[tokio::test]
    async fn a_broken_item_fails_its_own_table_only() {
        let store = store(
            r#"{
              "price-snapshots": [{"symbol": "BTCUSD", "timestamp": "2026-12-22T15:00:00Z"}],
              "options-snapshots": [{
                "exchange": "binance", "timestamp": "2026-12-22T15:00:00Z",
                "funding_rate_pct": 0.01, "annualized_rate_pct": 10.95,
                "next_funding_at": "2026-12-22T16:00:00Z"
              }]
            }"#,
        );
        let inputs = store.inputs().await;
        assert!(inputs.price.has_failed());
        assert!(inputs.funding.get().is_some());
        assert!(matches!(inputs.options, Loaded::Empty));
    }

    #[tokio::test]
    async fn an_unreadable_newest_row_does_not_give_way_to_the_one_before() {
        let store = store(
            r#"{"daily-ohlcv": [
              {"symbol": "BTCUSD", "date": "2026-12-20", "high": 3, "low": 1, "close": 2.5},
              {"symbol": "BTCUSD", "date": "2026-12-21", "high": 3}
            ]}"#,
        );
        assert!(store.inputs().await.bars.has_failed());
    }

    #[tokio::test]
    async fn a_list_skips_what_it_cannot_parse() {
        let store = store(
            r#"{"daily-ohlcv": [
              {"symbol": "BTCUSD", "date": "2026-12-21", "high": 3, "low": 1, "close": 2.5},
              {"symbol": "BTCUSD", "date": "2026-12-20", "high": 3}
            ]}"#,
        );
        let inputs = store.inputs().await;
        assert_eq!(inputs.bars.get().map(Vec::len), Some(1));
    }

    fn options(exchange: &str, timestamp: &str) -> Loaded<Options> {
        Loaded::Found(Options {
            exchange: exchange.to_owned(),
            timestamp: timestamp.to_owned(),
            implied_volatility_30d: None,
            skew_25d_1m_pct: None,
        })
    }

    #[test]
    fn the_newest_options_are_the_ones_in_use() {
        let chosen = |binance, deribit| newer(binance, deribit).get().map(|i| i.exchange.clone());
        let [early, late] = ["2026-12-23T18:00:00.000Z", "2026-12-23T19:00:00.000Z"];
        let binance = |at| options("binance_options", at);
        let deribit = |at| options("deribit", at);
        assert_eq!(
            chosen(binance(late), deribit(early)).as_deref(),
            Some("binance_options")
        );
        assert_eq!(
            chosen(binance(early), deribit(late)).as_deref(),
            Some("deribit")
        );
        assert_eq!(
            chosen(Loaded::Empty, deribit(early)).as_deref(),
            Some("deribit")
        );
        assert_eq!(
            chosen(binance(early), Loaded::Empty).as_deref(),
            Some("binance_options")
        );
        // An old Deribit item is no stand-in for one that cannot be read.
        assert!(newer(Loaded::Failed, deribit(early)).has_failed());
    }
}
