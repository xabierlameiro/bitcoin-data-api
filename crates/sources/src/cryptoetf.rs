//! Flows and balances of the spot ETFs, from the MCP server of cryptoetf.today.
//! No key. Free for non-commercial use, with a link beside the figures.

use std::collections::BTreeMap;

use domain::etf::{Balances, Holding, Session, TICKERS, current_ticker};
use jiff::civil::Date;
use reqwest::Client;
use reqwest::header::ACCEPT;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::{SourceError, page};

const SERVER: &str = "https://mcp.cryptoetf.today/mcp";
const MILLION: f64 = 1e6;

#[derive(Debug, Deserialize)]
struct Reply {
    result: Option<Outcome>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Outcome {
    #[serde(default)]
    is_error: bool,
    content: Vec<Text>,
}

#[derive(Debug, Deserialize)]
struct Text {
    text: String,
}

/// The answer of a tool: JSON, as text, in a message of an event stream.
pub fn tool_answer<T: DeserializeOwned>(stream: &str) -> Result<T, SourceError> {
    let unusable = |_| SourceError::Unusable("not the expected JSON");
    let message = stream
        .lines()
        .find_map(|line| line.strip_prefix("data:"))
        .ok_or(SourceError::Unusable("no message"))?;
    let reply: Reply = serde_json::from_str(message).map_err(unusable)?;
    let text = reply
        .result
        .filter(|outcome| !outcome.is_error)
        .and_then(|outcome| outcome.content.into_iter().next())
        .ok_or(SourceError::Unusable("the tool failed"))?;
    serde_json::from_str(&text.text).map_err(unusable)
}

async fn call<T: DeserializeOwned>(client: &Client, tool: &str) -> Result<T, SourceError> {
    let request = client
        .post(SERVER)
        .header(ACCEPT, "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": tool, "arguments": { "asset": "btc" } },
        }));
    tool_answer(&page(request).await?)
}

#[derive(Debug, Deserialize)]
pub struct FundFlows {
    /// Oldest first.
    days: Vec<Day>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Day {
    date: Date,
    total_usd_m: Option<f64>,
    funds: Vec<FundFlow>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FundFlow {
    ticker: String,
    /// Null until the fund reports.
    net_flow_usd_m: Option<f64>,
}

/// The newest session that every fund has reported: the total of the others adds
/// up only some of them.
pub fn session(flows: &FundFlows) -> Result<Session, SourceError> {
    flows
        .days
        .iter()
        .rev()
        .enumerate()
        .find_map(|(later_days, day)| {
            let funds: BTreeMap<String, f64> = day
                .funds
                .iter()
                .filter_map(|fund| {
                    let dollars = (fund.net_flow_usd_m? * MILLION).round();
                    Some((current_ticker(&fund.ticker), dollars))
                })
                .collect();
            let complete = TICKERS.iter().all(|ticker| funds.contains_key(*ticker));
            if !complete {
                return None;
            }
            Some(Session {
                date: day.date,
                total: (day.total_usd_m? * MILLION).round(),
                funds,
                later_days,
            })
        })
        .ok_or(SourceError::Unusable("no complete session"))
}

pub async fn fetch_session(client: &Client) -> Result<Session, SourceError> {
    session(&call(client, "get_fund_flows").await?)
}

#[derive(Debug, Deserialize)]
pub struct EtfHoldings {
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Asset {
    asset: String,
    coins: f64,
    net_assets_usd: f64,
    funds: Vec<FundCoins>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FundCoins {
    ticker: String,
    coins: Option<f64>,
    coins_basis: Option<String>,
    date: Option<Date>,
}

/// What each fund holds. A balance is an estimate unless it says it was reported.
pub fn balances(holdings: &EtfHoldings) -> Result<Balances, SourceError> {
    let bitcoin = holdings
        .assets
        .iter()
        .find(|asset| asset.asset == "BTC")
        .ok_or(SourceError::Unusable("no bitcoin funds"))?;
    let funds: Vec<Holding> = bitcoin
        .funds
        .iter()
        .filter_map(|fund| {
            Some(Holding {
                fund: current_ticker(&fund.ticker),
                date: fund.date?,
                btc: fund.coins.filter(|coins| *coins > 0.0)?,
                estimated: fund.coins_basis.as_deref() != Some("reported"),
            })
        })
        .collect();
    let price = bitcoin.net_assets_usd / bitcoin.coins;
    if funds.is_empty() || !price.is_finite() || price <= 0.0 {
        return Err(SourceError::Unusable("no balances"));
    }
    Ok(Balances { funds, price })
}

pub async fn fetch_balances(client: &Client) -> Result<Balances, SourceError> {
    balances(&call(client, "get_etf_holdings").await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn flows(days: &Value) -> Result<Session, SourceError> {
        session(&serde_json::from_value(json!({ "days": days })).unwrap())
    }

    fn day(date: &str, total: Option<f64>, last: Option<f64>) -> Value {
        let mut funds: Vec<Value> = TICKERS
            .iter()
            .map(|ticker| json!({ "ticker": ticker, "netFlowUsdM": 1.3 }))
            .collect();
        funds[3] = json!({ "ticker": "ARKB", "netFlowUsdM": last });
        funds.push(json!({ "ticker": "OBTC", "netFlowUsdM": null }));
        json!({ "date": date, "totalUsdM": total, "funds": funds })
    }

    #[test]
    fn a_session_waits_for_every_fund() {
        let complete = day("2026-12-21", Some(-216.7), Some(-30.5));
        let partial = day("2026-12-22", Some(-77.4), None);
        let session = flows(&json!([complete, partial])).unwrap();
        assert_eq!(session.date.to_string(), "2026-12-21");
        assert_eq!(session.later_days, 1);
        assert_eq!(session.total, -216_700_000.0);
        assert_eq!(session.funds["TBIT"], -30_500_000.0);
        assert!(!session.funds.contains_key("OBTC"));
        assert!(flows(&json!([partial])).is_err());
        assert!(flows(&json!([day("2026-12-22", None, Some(0.0))])).is_err());
    }

    #[test]
    fn a_balance_says_whether_it_is_an_estimate() {
        let read = |funds: Value| {
            let asset =
                json!({ "asset": "BTC", "coins": 2.0, "netAssetsUsd": 90_000.0, "funds": funds });
            balances(&serde_json::from_value(json!({ "assets": [asset] })).unwrap())
        };
        let fund = |ticker, coins: Option<f64>, basis| json!({ "ticker": ticker, "coins": coins, "coinsBasis": basis, "date": "2026-12-22" });
        let known = read(json!([
            fund("ARKB", Some(1.0), "reported"),
            fund("FBTC", Some(1.0), "estimated"),
            fund("GBTC", None, "estimated"),
        ]))
        .unwrap();
        assert_eq!(known.price, 45_000.0);
        let read_funds: Vec<_> = known
            .funds
            .iter()
            .map(|fund| (fund.fund.as_str(), fund.estimated))
            .collect();
        assert_eq!(read_funds, [("TBIT", false), ("FBTC", true)]);
        assert!(read(json!([])).is_err());
    }

    #[test]
    fn a_failed_tool_is_not_an_answer() {
        let stream = |body: &str| format!("event: message\ndata: {body}\n\n");
        let good = r#"{"result":{"content":[{"type":"text","text":"[1]"}]}}"#;
        assert_eq!(tool_answer::<Vec<u8>>(&stream(good)).unwrap(), [1]);
        let failed = r#"{"result":{"isError":true,"content":[{"type":"text","text":"[1]"}]}}"#;
        assert!(tool_answer::<Vec<u8>>(&stream(failed)).is_err());
        assert!(tool_answer::<Vec<u8>>(&stream(r#"{"error":{"code":1}}"#)).is_err());
        assert!(tool_answer::<Vec<u8>>("<html>").is_err());
    }
}
