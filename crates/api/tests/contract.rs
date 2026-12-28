#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use axum::http::StatusCode;
use common::{TOKEN, get, router, snapshot, snapshot_at};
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
    assert_eq!(document["trend"]["status"], "available");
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

/// The collectors stop and the tables stay as they were.
#[tokio::test]
async fn figures_that_nobody_renews_stop_being_current() {
    let reason = |document: &Value, pointer: &str| {
        document.pointer(pointer).unwrap()["reason"]
            .as_str()
            .map(str::to_owned)
    };
    let stale = Some("stale".to_owned());

    let hours_later = snapshot_at("full.json", "2026-12-22T22:00:00Z").await;
    for gone in [
        "/price/spot",
        "/onchain/hash_rate",
        "/derivatives/funding_rate",
    ] {
        assert_eq!(reason(&hours_later, gone), stale, "{gone}");
    }
    for kept in ["/onchain/mvrv", "/macro/m2", "/technical/sma_111d"] {
        assert_eq!(reason(&hours_later, kept), None, "{kept}");
    }

    let months_later = snapshot_at("full.json", "2027-06-01T00:00:00Z").await;
    assert_eq!(months_later["confluence"]["informed"], 0);
    assert!(months_later["confluence"]["direction"].is_null());
    assert_eq!(months_later["trend"]["reason"], "stale");
    assert_eq!(months_later["prediction"]["latest"]["reason"], "stale");
    assert_eq!(months_later["news"]["headlines"], json!([]));
    let current = months_later.to_string().matches("\"measured\"").count();
    assert_eq!(current, 0);
}

#[tokio::test]
async fn only_the_sources_in_use_are_credited() {
    let credited = |document: &Value| -> Vec<String> {
        let sources = document["sources"].as_array().unwrap().iter();
        sources
            .map(|source| source["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let all = credited(&snapshot("full.json").await);
    // The dollar index is worked out from it, and names no source.
    assert!(all.contains(&"ecb".to_owned()));
    // A week later there is no headline to show.
    let without_headlines = credited(&snapshot_at("full.json", "2026-12-29T00:00:00Z").await);
    let left: Vec<_> = all.iter().filter(|id| *id != "gdelt").collect();
    assert_eq!(without_headlines.iter().collect::<Vec<_>>(), left);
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
