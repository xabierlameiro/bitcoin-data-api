//! Holds the document to what the first version of this project, in TypeScript,
//! showed for the same items. The `.dashboard.json` files are what it printed.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use serde_json::Value;

/// Rows with nothing to compare: fixed text, or a figure read from elsewhere.
const NOT_COMPARED: [&str; 5] = [
    "4th Halving",
    "Next FOMC",
    "Next Funding",
    "Exchange",
    "F&G (alt.me)",
];
const RATIO: f64 = 1e-9;

/// Where each row lives in the document, and what to multiply it by to get the
/// unit the dashboard prints.
const ROWS: [(&str, &str, f64); 50] = [
    ("Fed Funds Target", "/macro/fed_target_low", 1.0),
    ("Effective Rate", "/macro/fed_effective", 1.0),
    ("US M2 Supply", "/macro/m2", 1e9),
    ("M2 YoY", "/macro/m2_yoy", 1.0),
    ("Net Liquidity", "/macro/net_liquidity", 1e9),
    ("7d Change", "/macro/net_liquidity_change_7d", 1e9),
    ("Dollar Index", "/macro/dollar_index", 1.0),
    ("Gold (oz)", "/macro/gold", 1.0),
    ("10Y Yield", "/macro/ten_year_yield", 1.0),
    ("CPI YoY", "/macro/cpi_yoy", 1.0),
    ("Dollar/BTC Corr", "/macro/dollar_btc_correlation", 1.0),
    ("Pending Txs", "/onchain/pending_transactions", 1.0),
    ("Mempool Size", "/onchain/mempool_size", 1.0),
    ("Total Fees", "/onchain/mempool_fees", 1.0),
    ("Minimum", "/onchain/fee_minimum", 1.0),
    ("Economy", "/onchain/fee_economy", 1.0),
    ("1 hour", "/onchain/fee_one_hour", 1.0),
    ("30 min", "/onchain/fee_half_hour", 1.0),
    ("Next block", "/onchain/fee_next_block", 1.0),
    ("Hash Rate", "/onchain/hash_rate", 1.0),
    ("Difficulty", "/onchain/difficulty", 1.0),
    ("Next Adj.", "/onchain/next_difficulty_change", 1.0),
    ("Hash Ribbon", "/onchain/hash_rate_ema_30d", 1.0),
    ("Puell Multiple", "/onchain/puell_multiple", 1.0),
    ("MVRV", "/onchain/mvrv", 1.0),
    ("NUPL", "/onchain/nupl", 1.0),
    ("MVRV 90d z", "/onchain/mvrv_deviation", 1.0),
    ("Reserve", "/onchain/exchange_reserve", 1.0),
    ("Netflow 1d", "/onchain/exchange_netflow_1d", 1.0),
    ("Netflow 7d", "/onchain/exchange_netflow_7d", 1.0),
    ("SSR", "/onchain/stablecoin_supply_ratio", 1.0),
    ("USDT Supply", "/onchain/usdt_market_cap", 1.0),
    ("USDC Supply", "/onchain/usdc_market_cap", 1.0),
    ("90d Mean", "/onchain/mean_price_90d", 1.0),
    ("365d Mean", "/onchain/mean_price_365d", 1.0),
    ("Total Holdings", "/institutional/holdings", 1.0),
    ("Total Net Flow", "/institutional/net_flow", 1.0),
    ("Other funds", "/institutional/other_funds_flow", 1.0),
    ("Long Liq", "/institutional/liquidations_long", 1.0),
    ("Short Liq", "/institutional/liquidations_short", 1.0),
    ("Total Liq", "/institutional/liquidations_total", 1.0),
    ("Funding Rate", "/derivatives/funding_rate", 1.0),
    ("Annualised", "/derivatives/funding_annualised", 1.0),
    (
        "Implied Vol 30d",
        "/derivatives/implied_volatility_30d",
        1.0,
    ),
    ("25Δ Skew 1M", "/derivatives/skew_25d_1m", 1.0),
    ("SMA 111d", "/technical/sma_111d", 1.0),
    ("EMA 200d", "/technical/ema_200d", 1.0),
    ("SMA 350d", "/technical/sma_350d", 1.0),
    ("SMA 350d × 2", "/technical/pi_cycle_level", 1.0),
    ("Cycle Low Return", "/cycle/rise_from_low", 1.0),
];
const MOMENTUM_ROWS: [(&str, &str, f64); 5] = [
    ("MACD Line", "/technical/macd_line", 1.0),
    ("Signal Line", "/technical/macd_signal", 1.0),
    ("Histogram", "/technical/macd_histogram", 1.0),
    ("RSI 14", "/technical/rsi_14d", 1.0),
    ("CVD 24h", "/technical/volume_delta_24h", 1.0),
];

/// The first number in a printed value, and how far off rounding can put it.
fn printed(text: &str) -> Option<(f64, f64)> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let is_negative = text[..start].contains(['-', '−']);
    let digits: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
        .filter(|c| *c != ',')
        .collect();
    let length = text[start..]
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .unwrap_or(text.len() - start);
    let scale = match text[start + length..].trim() {
        "K" | "K BTC" => 1e3,
        "M" => 1e6,
        "B" => 1e9,
        "T" => 1e12,
        _ => 1.0,
    };
    let decimals = digits
        .split_once('.')
        .map_or(0, |(_, decimals)| decimals.len());
    let value: f64 = digits.parse().ok()?;
    let sign = if is_negative { -1.0 } else { 1.0 };
    let rounding = 0.5 * 10_f64.powi(-i32::try_from(decimals).ok()?) * scale;
    Some((sign * value * scale, rounding))
}

fn compare(row: &Value, reading: &Value, multiplier: f64) {
    let (label, text, signal) = (&row[0], row[1].as_str().unwrap(), &row[2]);
    if matches!(text, "no data" | "Unavailable") {
        assert_eq!(
            reading["status"], "unavailable",
            "{label} should be missing"
        );
        return;
    }
    // One label is a word; its verdict is all there is to check.
    if let Some((shown, rounding)) = printed(text) {
        let value = reading["value"]
            .as_f64()
            .unwrap_or_else(|| panic!("{label} is missing"));
        let distance = (value * multiplier - shown).abs();
        assert!(
            distance <= rounding * 1.000_001,
            "{label}: {value} is not {text}"
        );
    }
    let verdict = reading["verdict"].as_str().map(str::to_uppercase);
    assert_eq!(verdict.as_deref(), signal.as_str(), "verdict of {label}");
}

fn compare_rows(shown: &Value, document: &Value) {
    let mut are_flows = false;
    for zone in [
        "macro",
        "onchain",
        "institutional",
        "derivatives",
        "technical",
        "cycle",
    ] {
        for row in shown[zone].as_array().unwrap() {
            let label = row[0].as_str().unwrap();
            are_flows |= label == "Total Net Flow";
            let known = ROWS.iter().chain(&MOMENTUM_ROWS).find(|(name, _, _)| {
                *name == label || (name.ends_with('(') && label.starts_with(name))
            });
            if let Some((_, pointer, multiplier)) = known {
                compare(row, document.pointer(pointer).unwrap(), *multiplier);
            } else if zone == "institutional" {
                let funds = document["institutional"]["funds"].as_array().unwrap();
                let fund = funds.iter().find(|fund| fund["ticker"] == label).unwrap();
                compare(row, &fund[if are_flows { "flow" } else { "holdings" }], 1.0);
            } else if let Some(field) = match label {
                "Days Since Halving" => Some("days_since_halving"),
                "Days to 5th Halving" => Some("days_to_halving"),
                _ => None,
            } {
                assert_eq!(
                    row[1].as_str().unwrap(),
                    document["cycle"][field].to_string()
                );
            } else if label == "Cycle Progress" {
                let progress = document["cycle"]["progress_pct"].as_f64().unwrap();
                assert_eq!(row[1], format!("{}%", progress.round()));
            } else {
                assert!(NOT_COMPARED.contains(&label), "nothing checks {label}");
            }
        }
    }
}

fn compare_confluence(shown: &Value, document: &Value) {
    let signals = shown["signals"].as_array().unwrap();
    for (theirs, ours) in signals.iter().zip(document["signals"].as_array().unwrap()) {
        let label = &theirs["label"];
        assert_eq!(
            theirs["isAvailable"],
            ours["status"] == "measured",
            "{label}"
        );
        if theirs["isAvailable"] == true {
            compare(
                &serde_json::json!([label, theirs["value"], theirs["signal"]]),
                ours,
                1.0,
            );
        }
        let weight = theirs["weight"].as_f64().unwrap() * 100.0;
        assert_eq!(
            weight.round(),
            ours["weight_pct"].as_f64().unwrap(),
            "{label}"
        );
    }
    let direction = document["direction"].as_str().unwrap().to_uppercase();
    assert_eq!(shown["direction"], direction);
    let conviction = document["conviction_pct"].as_f64().unwrap().round();
    assert_eq!(shown["scoreDisplay"], format!("{conviction}%"));
    assert_eq!(shown["isHighConfluence"], document["is_high"]);
    // Under a neutral verdict the dashboard counts bearish signals, and never
    // prints it. The API counts neutral ones.
    if direction != "NEUTRAL" {
        assert_eq!(shown["confluenceCount"], document["agreeing"]);
    }
    assert_eq!(shown["informedCount"], document["informed"]);
}

fn compare_trend(shown: &Value, document: &Value) {
    assert_eq!(shown["score"].as_f64(), document["score"].as_f64());
    let tier = shown["tier"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .replace(' ', "_");
    assert_eq!(document["tier"], tier);
    let components = shown["components"].as_array().unwrap();
    for (theirs, ours) in components
        .iter()
        .zip(document["components"].as_array().unwrap())
    {
        let is_available = theirs["isAvailable"] == true;
        let score = theirs["score"].as_f64().filter(|_| is_available);
        assert_eq!(score, ours["score"].as_f64(), "{}", theirs["name"]);
    }
}

fn close(left: f64, right: f64, what: &str) {
    assert!(
        (left - right).abs() <= RATIO,
        "{what}: {left} is not {right}"
    );
}

fn compare_record(shown: &Value, document: &Value) {
    let horizons = document["horizons"].as_array().unwrap();
    for (theirs, ours) in shown.as_array().unwrap().iter().zip(horizons) {
        let count = |name: &str| theirs[name].as_f64().unwrap();
        assert_eq!(theirs["timeframeDays"], ours["days"]);
        assert_eq!(theirs["predictions"], ours["predictions"]);
        assert_eq!(theirs["settled"], ours["settled"]);

        let (calls, settled) = (count("directionCalls"), count("settled"));
        assert_eq!(calls == 0.0, ours["direction"].is_null());
        if calls > 0.0 {
            let direction = &ours["direction"];
            let ours = |name: &str| direction[name].as_f64().unwrap() / 100.0;
            close(count("directionHits") / calls, ours("right_pct"), "right");
            close(
                count("constantCallHits") / calls,
                ours("baseline_pct"),
                "baseline",
            );
            assert_eq!(theirs["constantCall"], direction["baseline_call"]);
        }
        assert_eq!(settled == 0.0, ours["range"].is_null());
        if settled > 0.0 {
            let ours = |name: &str| ours["range"][name].as_f64().unwrap() / 100.0;
            close(count("inRange") / settled, ours("in_range_pct"), "in range");
            close(
                count("meanStatedConfidence"),
                ours("stated_confidence_pct"),
                "confidence",
            );
            close(count("meanBandWidthRatio"), ours("band_width_pct"), "band");
            close(
                count("meanTargetErrorRatio"),
                ours("target_miss_pct"),
                "miss",
            );
            close(
                count("meanNoChangeErrorRatio"),
                ours("no_change_miss_pct"),
                "no change",
            );
        }
    }
}

async fn compare_all(name: &str) {
    let path = common::fixture(&format!("{name}.dashboard.json"));
    let shown: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let document = common::snapshot(&format!("{name}.json")).await;

    compare_rows(&shown, &document);
    compare_confluence(&shown["confluence"], &document["confluence"]);
    compare_trend(&shown["trend"], &document["trend"]);
    compare_record(&shown["horizons"], &document["prediction"]["record"]);

    let latest = &document["prediction"]["latest"];
    assert_eq!(shown["prediction"]["isOvertaken"], latest["is_overtaken"]);
    assert_eq!(
        shown["prediction"]["contradictsConfluence"],
        latest["contradicts_confluence"]
    );
    let bias = document["news"]["bias"].as_str().map(str::to_uppercase);
    assert_eq!(shown["news"][0][2].as_str(), bias.as_deref());
}

#[tokio::test]
async fn a_full_day_reads_the_same() {
    compare_all("full").await;
}

#[tokio::test]
async fn a_day_with_gaps_reads_the_same() {
    compare_all("gaps").await;
}
