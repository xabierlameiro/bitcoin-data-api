#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use axum::http::StatusCode;
use common::{TOKEN, get, router, snapshot};
use serde_json::{Value, json};
use store::Fixture;

const COMMITTED_SCHEMA: &str = include_str!("../../../schema/snapshot.v1.json");

#[test]
fn the_committed_schema_is_the_current_one() {
    assert_eq!(
        COMMITTED_SCHEMA.trim_end(),
        api::snapshot_schema().unwrap(),
        "run: cargo run --example schema > schema/snapshot.v1.json"
    );
}

#[tokio::test]
async fn documents_follow_the_schema() {
    let schema: Value = serde_json::from_str(COMMITTED_SCHEMA).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for name in ["full.json", "gaps.json"] {
        let document = snapshot(name).await;
        let errors: Vec<_> = validator
            .iter_errors(&document)
            .map(|error| format!("{}: {error}", error.instance_path()))
            .collect();
        assert!(errors.is_empty(), "{name}: {errors:#?}");
    }
}

#[tokio::test]
async fn only_the_right_token_gets_in() {
    let router = router(Fixture::parse("{}").unwrap());
    let shorter = format!("Bearer {}", &TOKEN[1..]);
    let bare = TOKEN.to_owned();
    for sent in ["", "Bearer ", "Bearer wrong", &shorter, &bare] {
        let (status, body) = get(&router, "/v1/snapshot", sent).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{sent}");
        assert!(body.is_empty());
    }
    let (status, _) = get(&router, "/v1/health", "").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[test]
fn a_short_token_is_refused() {
    assert!(api::Token::new(String::new()).is_none());
    assert!(api::Token::new("short".to_owned()).is_none());
}

/// One table unreadable: the rest of the document is still served.
#[tokio::test]
async fn a_failed_domain_does_not_take_the_others_down() {
    let text = std::fs::read_to_string(common::fixture("full.json")).unwrap();
    let mut tables: Value = serde_json::from_str(&text).unwrap();
    tables["onchain-snapshots"] =
        json!([{"metric": "MEMPOOL", "timestamp": "2026-12-22T15:00:00Z"}]);
    let router = router(Fixture::parse(&tables.to_string()).unwrap());
    let (status, body) = get(&router, "/v1/snapshot", &format!("Bearer {TOKEN}")).await;
    let document: Value = serde_json::from_slice(&body).unwrap();

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        document["onchain"]["mvrv"],
        json!({"status": "unavailable", "reason": "read_failed", "source": "coinmetrics"})
    );
    assert_eq!(document["trend"]["reason"], "read_failed");
    assert_eq!(document["price"]["spot"]["status"], "measured");
}

#[tokio::test]
async fn nothing_readable_is_an_error_and_not_an_empty_document() {
    let broken = json!({
        "price-snapshots": [{"symbol": "BTCUSD", "timestamp": "x"}],
        "daily-ohlcv": [{"symbol": "BTCUSD", "date": "x"}],
        "macro-snapshots": [{"indicator": "COMPOSITE", "snapshot_at": "x"}],
        "onchain-snapshots": [{"metric": "MEMPOOL", "timestamp": "x"}],
        "institutional-snapshots": [{"entity": "ETF_AGGREGATE", "date": "x"}],
        "options-snapshots": [
            {"exchange": "binance", "timestamp": "x"},
            {"exchange": "binance_options"}
        ],
        "news-items": [{"source_name": "CNBC", "published_at": "x"}],
        "predictions": [{"pk": "PREDICTION", "created_at": "x"}]
    });
    let router = router(Fixture::parse(&broken.to_string()).unwrap());
    let (status, body) = get(&router, "/v1/snapshot", &format!("Bearer {TOKEN}")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body.is_empty());
}

#[tokio::test]
async fn gaps_say_why() {
    let document = snapshot("gaps.json").await;
    let reason = |pointer: &str| document.pointer(pointer).unwrap()["reason"].clone();
    assert_eq!(reason("/onchain/exchange_netflow_1d"), "implausible_source");
    assert_eq!(reason("/institutional/net_flow"), "source_unavailable");
    assert_eq!(reason("/technical/ema_200d"), "insufficient_history");
    assert_eq!(reason("/onchain/puell_multiple"), "not_collected");
    assert_eq!(reason("/macro/dollar_index"), "source_unavailable");
    let full = snapshot("full.json").await;
    assert_eq!(full["institutional"]["session"], "2026-12-18");
    assert_eq!(
        full["institutional"]["liquidations_long"]["observed_at"],
        "2026-12-21"
    );

    // The day before: a figure that cannot be true is an empty point.
    let flows = document["history"]["exchange_netflow"].as_array().unwrap();
    assert!(flows.iter().any(|point| point[1].is_null()));
}

#[tokio::test]
async fn histories_hold_one_value_a_day_in_order() {
    let document = snapshot("full.json").await;
    assert_eq!(document["history"]["price"].as_array().unwrap().len(), 366);
    for (name, series) in document["history"].as_object().unwrap() {
        let days: Vec<_> = series
            .as_array()
            .unwrap()
            .iter()
            .map(|point| point[0].as_str())
            .collect();
        assert!(days.is_sorted_by(|left, right| left < right), "{name}");
    }
}
