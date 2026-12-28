//! Holds the collector to what the first version of this project, in TypeScript,
//! stored for the same answers. The `.items.json` files are its items.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::HashMap;
use std::fs;
use std::time::Duration;

use collector::bedrock::Answer;
use collector::{
    Item, Report, classifier, economy, institutional, news, onchain, options, prediction, price,
};
use domain::collected::LastKnown;
use domain::etf::{Holding, TICKERS};
use domain::headlines::{Article, Score};
use domain::prediction::Context;
use domain::stored::EtfFund;
use jiff::civil::Date;
use serde::de::DeserializeOwned;
use serde_json::Value;
use sources::{
    SourceError, binance, bls, coinalyze, coingecko, coinmetrics, cryptoetf, federal_reserve,
    mempool_space, new_york_fed, treasury,
};
use store::{Fixture, Store, Table};

const NOW: &str = "2026-12-22T15:04:35.507Z";

fn upstream(name: &str) -> Value {
    let path = format!(
        "{}/../../fixtures/upstream/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn answer<T: DeserializeOwned>(answers: &Value, name: &str) -> T {
    serde_json::from_value(answers[name].clone()).unwrap()
}

fn recorded_price() -> price::Collected {
    let answers = upstream("price.json");
    let candles = |name| answer::<Vec<binance::Candle>>(&answers, name);
    price::Collected {
        snapshot: coingecko::snapshot(&answer(&answers, "coingecko"), NOW.parse().unwrap()),
        volume_delta: binance::volume_delta(&candles("futures")),
        daily_bar: binance::daily_bar(&candles("spot")),
    }
}

fn items(collected: price::Collected) -> (Vec<Item>, Report) {
    let mut report = Report::default();
    let items = price::items(collected, NOW.parse().unwrap(), &mut report).unwrap();
    (items.into_iter().map(|(_, item)| item).collect(), report)
}

/// As it ends up in the table: `Dynamo::put` adds the expiry.
fn stored(item: &Item) -> Value {
    let mut body = item.body.clone();
    if let Some(expires) = item.expires {
        body["ttl"] = expires.into();
    }
    body
}

/// Field by field. A number is the same one whether or not it has a decimal
/// point, and no difference is allowed: both sides do the same sums.
fn assert_same(ours: &Value, theirs: &Value) {
    let (ours, theirs) = (ours.as_object().unwrap(), theirs.as_object().unwrap());
    assert_eq!(
        ours.keys().collect::<Vec<_>>(),
        theirs.keys().collect::<Vec<_>>()
    );
    for (field, value) in theirs {
        match value.as_f64() {
            Some(number) => assert_eq!(ours[field].as_f64(), Some(number), "{field}"),
            None => assert_eq!(&ours[field], value, "{field}"),
        }
    }
}

#[test]
fn the_same_price_answers_make_the_same_items() {
    let theirs = upstream("price.items.json");
    let (items, report) = items(recorded_price());
    assert_eq!(report, Report::default());
    let [snapshot, bar] = items.as_slice() else {
        panic!("expected two items, got {items:?}");
    };
    assert_eq!(
        (snapshot.table, bar.table),
        (Table::Prices, Table::DailyBars)
    );
    assert_same(&stored(snapshot), &theirs["price-snapshots"]);
    assert_same(&stored(bar), &theirs["daily-ohlcv"]);
}

#[test]
fn a_snapshot_without_its_delta_is_still_stored() {
    let (items, report) = items(price::Collected {
        volume_delta: Err(SourceError::Unusable("down")),
        ..recorded_price()
    });
    assert_eq!(items.len(), 2);
    assert!(items[0].body.get("cvd_24h_btc").is_none());
    assert_eq!(report.failed, ["binance_futures"]);
}

#[test]
fn one_source_down_does_not_stop_the_other() {
    let (items, report) = items(price::Collected {
        snapshot: Err(SourceError::Unusable("down")),
        ..recorded_price()
    });
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].table, Table::DailyBars);
    assert_eq!(report.failed, ["coingecko"]);
}

fn recorded_onchain() -> (onchain::Collected, Vec<f64>) {
    let answers = upstream("onchain.json");
    let year: Vec<_> = answer(&answers, "/api/v1/mining/blocks/rewards/1y");
    let collected = onchain::Collected {
        mempool: answer::<mempool_space::Mempool>(&answers, "/api/mempool").checked(),
        fees: answer::<mempool_space::Fees>(&answers, "/api/v1/fees/precise").checked(),
        hash_rate: mempool_space::hash_rate(&answer(&answers, "/api/v1/mining/hashrate/3d")),
        retarget: Ok(mempool_space::retarget(&answer(
            &answers,
            "/api/v1/difficulty-adjustment",
        ))),
        daily_exahashes: Ok(mempool_space::daily_exahashes(&answer(
            &answers,
            "/api/v1/mining/hashrate/1y",
        ))),
        rewards: mempool_space::rewards(
            &answer(&answers, "/api/v1/mining/reward-stats/144"),
            &year,
        ),
        coinmetrics: coinmetrics::metrics(
            &answer(&answers, "/v4/timeseries/asset-metrics"),
            NOW.parse().unwrap(),
        ),
        stablecoins: coingecko::stablecoins(&answer(&answers, "/api/v3/simple/price")),
    };
    (collected, answer(&answers, "closes"))
}

fn onchain_item(collected: onchain::Collected, closes: &[f64]) -> (Option<Item>, Report) {
    let mut report = Report::default();
    let item = onchain::item(collected, closes, NOW.parse().unwrap(), &mut report).unwrap();
    (item, report)
}

#[test]
fn the_same_onchain_answers_make_the_same_item() {
    let (collected, closes) = recorded_onchain();
    let (item, report) = onchain_item(collected, &closes);
    assert_eq!(report, Report::default());
    let theirs = upstream("onchain.items.json");
    assert_same(&stored(&item.unwrap()), &theirs["onchain-snapshots"]);
}

#[test]
fn an_onchain_source_down_costs_only_its_figures() {
    let (collected, _) = recorded_onchain();
    let (item, report) = onchain_item(
        onchain::Collected {
            coinmetrics: Err(SourceError::Unusable("down")),
            rewards: Err(SourceError::Unusable("down")),
            ..collected
        },
        &[],
    );
    let body = item.unwrap().body;
    assert_eq!(body["coinmetrics_status"], "unavailable");
    assert_eq!(body["block_height"], 981_216);
    for absent in ["mvrv", "puell_multiple", "realized_price_sth_proxy"] {
        assert!(body.get(absent).is_none(), "{absent}");
    }
    assert_eq!(report.failed, ["miner_rewards", "coinmetrics"]);
}

#[test]
fn without_the_mempool_there_is_no_snapshot() {
    let (collected, closes) = recorded_onchain();
    let (item, report) = onchain_item(
        onchain::Collected {
            fees: Err(SourceError::Unusable("down")),
            ..collected
        },
        &closes,
    );
    assert!(item.is_none());
    assert_eq!(report.failed, ["mempool_fees"]);
}

fn recorded_options() -> options::Collected {
    let answers = upstream("options.json");
    options::Collected {
        funding: binance::funding(&answer(&answers, "/fapi/v1/premiumIndex")),
        marks: Ok(answer(&answers, "/eapi/v1/mark")),
    }
}

fn options_items(collected: options::Collected) -> (Vec<Item>, Report) {
    let mut report = Report::default();
    let items = options::items(collected, NOW.parse().unwrap(), &mut report).unwrap();
    (items.into_iter().map(|(_, item)| item).collect(), report)
}

/// The option chain comes from another exchange on purpose, so its figures are
/// held to the volatility the recorded prices were made with.
#[test]
fn the_same_options_answers_make_the_same_funding() {
    let (items, report) = options_items(recorded_options());
    assert_eq!(report, Report::default());
    let theirs = upstream("options.items.json");
    let [funding, chain] = items.as_slice() else {
        panic!("expected two items, got {items:?}");
    };
    assert_same(&stored(funding), &theirs["options-snapshots/binance"]);

    assert_eq!(chain.body["exchange"], "binance_options");
    let volatility = chain.body["implied_volatility_30d"].as_f64().unwrap();
    assert!((volatility - 62.0).abs() < 0.5, "{volatility}");
    let skew = chain.body["skew_25d_1m_pct"].as_f64().unwrap();
    let node = theirs["options-snapshots/deribit"]["skew_25d_1m_pct"].as_f64();
    assert!((skew - node.unwrap()).abs() < 2.0, "{skew}");
}

#[test]
fn an_options_figure_that_cannot_be_read_is_stored_as_null() {
    let mut collected = recorded_options();
    let answers = upstream("options.json");
    let marks = answers["/eapi/v1/mark"].as_array().unwrap();
    let far: Vec<&Value> = marks
        .iter()
        .filter(|mark| mark["symbol"].as_str().unwrap().contains("-270326-"))
        .collect();
    collected.marks = Ok(serde_json::from_value(serde_json::to_value(far).unwrap()).unwrap());
    let (items, report) = options_items(collected);
    assert_eq!(report.failed, ["implied_volatility", "skew"]);
    for absent in ["implied_volatility_30d", "skew_25d_1m_pct"] {
        assert_eq!(items[1].body.get(absent), Some(&Value::Null), "{absent}");
    }
}

#[test]
fn without_the_chain_there_is_no_options_snapshot() {
    let (items, report) = options_items(options::Collected {
        marks: Err(SourceError::Unusable("down")),
        ..recorded_options()
    });
    assert_eq!(items.len(), 1);
    assert_eq!(report.failed, ["binance_options"]);
}

/// Gold is left out: it comes from another place on purpose.
fn recorded_macro() -> (economy::Collected, Vec<(Date, f64)>) {
    let answers = upstream("macro.json");
    let text = |name: &str| answers[name].as_str().unwrap();
    let collected = economy::Collected {
        fed_funds: new_york_fed::fed_funds(&answer(&answers, "effr")),
        money: federal_reserve::money_supply(text("h6")),
        inflation: bls::inflation(&answer(&answers, "bls")),
        ten_year: treasury::yields(text("treasury")).and_then(treasury::ten_year),
        dollar: Ok(answer(&answers, "dollar")),
        gold: Err(SourceError::Unusable("not compared")),
        balance: federal_reserve::weekly_balance(text("h41")),
        reverse_repo: Ok(new_york_fed::reverse_repo(&answer(&answers, "reverserepo"))),
    };
    (collected, answer(&answers, "closes"))
}

fn macro_item(collected: economy::Collected, last: LastKnown) -> (Option<Item>, Report) {
    let mut report = Report::default();
    let (_, closes) = recorded_macro();
    let now = NOW.parse().unwrap();
    let item = economy::item(collected, &closes, last, now, &mut report).unwrap();
    (item, report)
}

/// Every reading FRED also has is the same one, but for the name of its source.
#[test]
fn the_publishers_give_the_figures_fred_does() {
    let (item, report) = macro_item(recorded_macro().0, LastKnown::default());
    assert_eq!(report.failed, ["gold"]);
    let ours = stored(&item.unwrap());
    let theirs = &upstream("macro.items.json")["macro-snapshots"];
    for reading in [
        "fed_funds",
        "m2",
        "cpi",
        "ten_yr_yield",
        "fed_net_liquidity",
    ] {
        let unnamed = |item: &Value| {
            let mut reading = item[reading].clone();
            let fields = reading.as_object_mut().unwrap();
            fields.retain(|name, _| name != "source" && name != "series_id");
            reading
        };
        assert_same(&unnamed(&ours), &unnamed(theirs));
    }
    assert_eq!(ours["ttl"].as_f64(), theirs["ttl"].as_f64());
    assert_eq!(ours["snapshot_at"], theirs["snapshot_at"]);
    assert_eq!(
        ours["dollar_btc_correlation_30d"],
        theirs["dxy_btc_correlation_30d"]
    );
    assert_eq!(
        ours["dollar_index"]["change_pct_1d"],
        theirs["dxy"]["change_pct_1d"]
    );
    assert!(ours.get("dxy").is_none());
}

/// The readings of the other collector, as they are the day it is replaced.
fn last_known() -> LastKnown {
    let item = &upstream("macro.items.json")["macro-snapshots"];
    LastKnown {
        money: Some(answer(item, "m2")),
        inflation: Some(answer(item, "cpi")),
        liquidity: Some(answer(item, "fed_net_liquidity")),
    }
}

fn releases_down() -> economy::Collected {
    economy::Collected {
        money: Err(SourceError::Unusable("down")),
        inflation: Err(SourceError::Unusable("down")),
        balance: Err(SourceError::Unusable("down")),
        ..recorded_macro().0
    }
}

#[test]
fn the_last_readings_stand_in_for_the_ones_that_fail() {
    let (item, report) = macro_item(releases_down(), last_known());
    let failed = ["money_supply", "inflation", "gold", "fed_balance"];
    assert_eq!(report.failed, failed);
    let (body, theirs) = (item.unwrap().body, upstream("macro.items.json"));
    for reading in ["m2", "cpi", "fed_net_liquidity"] {
        assert_same(&body[reading], &theirs["macro-snapshots"][reading]);
    }
}

#[test]
fn an_old_reading_does_not_stand_in() {
    let mut last = last_known();
    last.inflation.as_mut().unwrap().date = "2026-09-01".to_owned();
    last.liquidity.as_mut().unwrap().as_of_date = "2026-12-07".to_owned();
    let body = macro_item(releases_down(), last).0.unwrap().body;
    assert!(body.get("m2").is_some());
    assert!(body.get("cpi").is_none());
    assert!(body.get("fed_net_liquidity").is_none());
}

#[test]
fn without_any_money_supply_there_is_no_macro_snapshot() {
    assert!(
        macro_item(releases_down(), LastKnown::default())
            .0
            .is_none()
    );
}

/// In the order of the feed: newest first.
fn recorded_articles() -> Vec<Article> {
    let theirs = upstream("news.items.json");
    let mut articles: Vec<Article> = theirs
        .as_object()
        .unwrap()
        .iter()
        .filter(|(key, _)| key.starts_with("news-items/"))
        .map(|(_, item)| Article {
            publisher: "NewsBTC",
            title: answer(item, "title"),
            url: answer(item, "source_url"),
            published_at: answer(item, "published_at"),
        })
        .collect();
    articles.sort_by_key(|article| std::cmp::Reverse(article.published_at));
    articles
}

/// The items for these headlines, with what the model said of each in the order
/// of the feed.
fn news_items(articles: Vec<Article>, stored: &[Value], scored: usize) -> Vec<Item> {
    let now = NOW.parse().unwrap();
    let drafts = news::drafts(articles, stored, now);
    let answers = upstream("news.json");
    let pending = drafts
        .iter()
        .filter(|draft| draft.item.classification.is_none());
    let scores: HashMap<String, Score> = pending
        .zip(answers["scores"].as_array().unwrap())
        .take(scored)
        .map(|(draft, score)| {
            let mut score = score.clone();
            score["news_item_id"] = draft.item.id.clone().into();
            let answer = format!("```json\n[{score}]\n```");
            let score = classifier::scores(&answer).unwrap().remove(0);
            (score.news_item_id.clone(), score)
        })
        .collect();
    news::items(drafts, scores, MODEL, now).unwrap()
}

const MODEL: &str = "eu.anthropic.claude-haiku-4-5-20251001-v1:0";

/// The ids aside: the other collector makes new ones in every run.
#[test]
fn the_same_headlines_make_the_same_items() {
    let mut theirs = upstream("news.items.json");
    let items = news_items(recorded_articles(), &[], 20);
    assert_eq!(items.len(), 20);
    for item in &items {
        assert_eq!(item.table, Table::News);
        let mut ours = stored(item);
        let date = ours["published_at"].as_str().unwrap();
        let theirs = &mut theirs[format!("news-items/{date}")];
        assert_eq!(ours["id"], ours["classification"]["news_item_id"]);
        for item in [&mut ours, &mut *theirs] {
            item["id"] = Value::Null;
            item["classification"]["news_item_id"] = Value::Null;
        }
        let (ours_said, theirs_said) = (
            ours["classification"].take(),
            theirs["classification"].take(),
        );
        assert_same(&ours_said, &theirs_said);
        assert_same(&ours, theirs);
    }
}

#[test]
fn the_model_is_asked_the_same() {
    let theirs = upstream("news.items.json");
    let requests = theirs["requests"].as_array().unwrap();
    assert_eq!(requests.len(), 2);
    let articles = recorded_articles();
    let mut asked = 0;
    for (request, articles) in requests.iter().zip(articles.chunks(10)) {
        let ids: Vec<String> = articles
            .iter()
            .map(|_| {
                asked += 1;
                format!("00000000-0000-4000-8000-{asked:012}")
            })
            .collect();
        let headlines = ids.iter().zip(articles);
        let prompt = classifier::prompt(
            headlines.map(|(id, article)| (id.as_str(), article.title.as_str())),
        );
        assert_eq!(request["messages"][0]["content"][0]["text"], prompt);
        assert_eq!(request["system"][0]["text"], classifier::SYSTEM);
        assert_eq!(request["modelId"], MODEL);
        let limits = &request["inferenceConfig"];
        assert_eq!(limits["maxTokens"], classifier::MAX_TOKENS);
        assert_eq!(limits["temperature"], 0.1);
    }
}

#[test]
fn a_headline_already_classified_is_left_alone() {
    let before: Vec<Value> = news_items(recorded_articles(), &[], 20)
        .iter()
        .map(stored)
        .collect();
    assert!(news::drafts(recorded_articles(), &before, NOW.parse().unwrap()).is_empty());
}

#[test]
fn a_headline_is_not_repeated() {
    let before: Vec<Value> = news_items(recorded_articles(), &[], 20)
        .iter()
        .map(stored)
        .collect();
    let mut articles = recorded_articles();
    articles[3].title = "Corrected".to_owned();
    articles[4].url = "https://example.com/moved".to_owned();
    assert!(news::drafts(articles, &before, NOW.parse().unwrap()).is_empty());
}

#[test]
fn headlines_of_the_same_second_are_all_kept() {
    let mut articles = recorded_articles();
    let first = articles[0].published_at;
    for article in &mut articles[..3] {
        article.published_at = first;
    }
    let before: Vec<Value> = news_items(articles[..1].to_vec(), &[], 1)
        .iter()
        .map(stored)
        .collect();
    let items = news_items(articles[..3].to_vec(), &before, 2);
    let key = |item: &Value| item["published_at"].as_str().unwrap().to_owned();
    let mut keys: Vec<String> = before.iter().map(key).collect();
    keys.extend(items.iter().map(|item| key(&stored(item))));
    assert_eq!(keys.len(), 3);
    assert!(keys.windows(2).all(|pair| pair[0] < pair[1]), "{keys:?}");
}

#[test]
fn a_headline_not_scored_is_stored_once_and_asked_again() {
    let before: Vec<Value> = news_items(recorded_articles(), &[], 12)
        .iter()
        .map(stored)
        .collect();
    assert_eq!(before.len(), 20);
    assert!(before[12].get("classification").is_none());
    // Also when it is not in the newest file any more, but not for ever.
    for articles in [recorded_articles(), Vec::new()] {
        assert!(news_items(articles.clone(), &before, 0).is_empty());
        assert_eq!(news_items(articles, &before, 20).len(), 8);
    }
    let now: jiff::Timestamp = NOW.parse().unwrap();
    let later = now + jiff::SignedDuration::from_hours(3);
    assert!(news::drafts(Vec::new(), &before, later).is_empty());
}

fn recorded_funds() -> (institutional::Collected, Vec<EtfFund>) {
    let answers = upstream("institutional.json");
    let text = |name: &str| answers[name].as_str().unwrap();
    let markets = coinalyze::bitcoin_perpetuals(answer(&answers, "markets"));
    let histories: Vec<coinalyze::History> = markets
        .iter()
        .map(|symbol| answer(&answers["liquidations"], symbol))
        .collect();
    let session = cryptoetf::session(&cryptoetf::tool_answer(text("flows")).unwrap()).unwrap();
    let closes_at = session.closes_at().unwrap();
    let candles: Vec<binance::Candle> = answer(&answers, "close");
    let collected = institutional::Collected {
        balances: cryptoetf::balances(&cryptoetf::tool_answer(text("balances")).unwrap()),
        session: Ok(session),
        close: binance::price_at(&candles, closes_at),
        price: binance::price(&answer(&answers, "price")),
        liquidations: coinalyze::total(&histories, NOW.parse().unwrap()),
    };
    (collected, answer(&answers, "stored"))
}

fn funds_item(
    collected: institutional::Collected,
    last: Option<&[EtfFund]>,
) -> (Option<Item>, Report) {
    let mut report = Report::default();
    let item = institutional::item(collected, last, NOW.parse().unwrap(), &mut report).unwrap();
    (item, report)
}

/// The sources of the funds are others, so the balances differ. The flows are the
/// same to the tenth of a million that the new one gives.
#[test]
fn the_same_session_makes_an_item_with_the_same_flows() {
    let (collected, last) = recorded_funds();
    let (item, report) = funds_item(collected, Some(&last));
    assert_eq!(report, Report::default());
    let item = item.unwrap();
    assert_eq!((item.table, item.expires), (Table::Institutional, None));

    let ours = item.body;
    let mut theirs = upstream("institutional.items.json")["institutional-snapshots"].take();
    theirs
        .as_object_mut()
        .unwrap()
        .remove("holdings_collected_on");
    let fields = |item: &Value| {
        item.as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(fields(&ours), fields(&theirs));
    for (field, expected) in theirs.as_object().unwrap() {
        if !matches!(
            field.as_str(),
            "flows"
                | "flow_source_status"
                | "total_holdings_btc"
                | "total_net_flow_btc"
                | "total_net_flow_usd"
        ) {
            assert_eq!(&ours[field], expected, "{field}");
        }
    }
    assert_eq!(ours["flow_source_status"], "cryptoetf");

    let same_flow = |ours: &Value, theirs: &Value, usd: &str, btc: &str| {
        let apart = |field| (ours[field].as_f64().unwrap() - theirs[field].as_f64().unwrap()).abs();
        assert!(apart(usd) <= 50_000.0, "{ours} {theirs}");
        assert!(apart(btc) <= 1.2, "{ours} {theirs}");
    };
    same_flow(&ours, &theirs, "total_net_flow_usd", "total_net_flow_btc");
    let funds = ours["flows"].as_array().unwrap();
    assert_eq!(funds.len(), TICKERS.len());
    for ours in funds {
        assert_eq!(fields(ours), fields(&theirs["flows"][0]));
        let expected = theirs["flows"].as_array().unwrap();
        let theirs = expected.iter().find(|row| row["fund"] == ours["fund"]);
        same_flow(ours, theirs.unwrap(), "net_flow_usd", "net_flow_btc");
    }
    // The one it lists without coins.
    let kept = funds.iter().find(|row| row["fund"] == "MSBT").unwrap();
    assert_eq!(kept["source"], "bitbo_etf_tracker+carried");
}

fn unanswered() -> institutional::Collected {
    institutional::Collected {
        balances: Err(SourceError::Unusable("down")),
        session: Err(SourceError::Unusable("down")),
        close: Err(SourceError::Unusable("down")),
        price: Err(SourceError::Unusable("down")),
        liquidations: Err(SourceError::Unusable("down")),
    }
}

#[test]
fn without_flows_the_balances_are_stored_and_say_so() {
    let (item, report) = funds_item(
        institutional::Collected {
            session: Err(SourceError::Unusable("down")),
            liquidations: Err(SourceError::Unusable("down")),
            ..recorded_funds().0
        },
        Some(&recorded_funds().1),
    );
    assert_eq!(report.failed, ["etf_flows", "coinalyze"]);
    let body = item.unwrap().body;
    assert_eq!(body["date"], "2026-12-22");
    assert_eq!(body["flow_source_status"], "unavailable");
    assert_eq!(body["total_net_flow_usd"], 0.0);
    assert!(body.get("largest_inflow_fund").is_none());
    assert!(body.get("liquidations_total_24h_usd").is_none());
}

#[test]
fn without_the_closing_price_the_flows_use_the_one_of_the_balances() {
    let without_close = || institutional::Collected {
        close: Err(SourceError::Unusable("down")),
        ..recorded_funds().0
    };
    let last = recorded_funds().1;
    let (item, report) = funds_item(without_close(), Some(&last));
    assert_eq!(report.failed, ["etf_close"]);
    let body = item.unwrap().body;
    assert_eq!(body["flow_source_status"], "cryptoetf");
    let price =
        body["total_net_flow_usd"].as_f64().unwrap() / body["total_net_flow_btc"].as_f64().unwrap();
    assert!((price - 46_000.0).abs() < 10.0, "{price}");

    // Of another day, it is not that price.
    let mut collected = without_close();
    collected.balances.as_mut().unwrap().funds[0].date = "2026-12-22".parse().unwrap();
    let body = funds_item(collected, Some(&last)).0.unwrap().body;
    assert_eq!(body["flow_source_status"], "unavailable");
}

#[test]
fn a_fund_that_stops_reporting_is_noticed() {
    let (mut collected, last) = recorded_funds();
    collected.session.as_mut().unwrap().later_days = 2;
    assert_eq!(funds_item(collected, Some(&last)).1.failed, ["etf_session"]);
}

#[test]
fn a_total_without_some_funds_is_reported() {
    let (collected, _) = recorded_funds();
    let (item, report) = funds_item(collected, Some(&[]));
    assert_eq!(item.unwrap().body["flows"].as_array().unwrap().len(), 11);
    assert_eq!(report.failed, ["etf_total"]);
}

#[test]
fn a_total_without_some_funds_does_not_replace_what_could_not_be_read() {
    let (mut collected, _) = recorded_funds();
    assert!(funds_item(recorded_funds().0, None).0.is_none());
    let read = &mut collected.balances.as_mut().unwrap().funds;
    let missing = Holding {
        fund: "MSBT".to_owned(),
        ..read[0].clone()
    };
    read.push(missing);
    assert!(funds_item(collected, None).0.is_some());
}

#[test]
fn without_any_balance_there_is_no_item() {
    let (item, report) = funds_item(unanswered(), Some(&[]));
    assert!(item.is_none());
    assert_eq!(report.failed.len(), 4);
    let flows_only = institutional::Collected {
        session: recorded_funds().0.session,
        ..unanswered()
    };
    assert!(funds_item(flows_only, Some(&[])).0.is_none());
}

/// The figures come from the tables, so these are the fixtures of the API.
#[tokio::test]
async fn the_same_items_ask_the_same_and_store_the_same_forecast() {
    for name in ["full", "gaps"] {
        let theirs = upstream(&format!("../{name}.prediction.json"));
        let path = format!("{}/../../fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
        let store = Store::Fixture(Fixture::open(path.as_ref()).unwrap());
        let now = NOW.parse().unwrap();
        let context = Context::new(&store.inputs().await, now).unwrap();

        let question = prediction::question(&context);
        let request = &theirs["request"];
        assert_eq!(
            request["messages"][0]["content"][0]["text"],
            question.prompt
        );
        assert_eq!(request["system"][0]["text"], question.system);
        assert_eq!(request["modelId"], prediction::MODEL_ID);
        let limits = &request["inferenceConfig"];
        assert_eq!(limits["maxTokens"], question.max_tokens);
        assert_eq!(
            limits["temperature"].as_f64().unwrap() as f32,
            question.temperature
        );

        let mut stored = theirs["stored"].clone();
        let answer = Answer {
            text: stored["raw_response"].as_str().unwrap().to_owned(),
            input_tokens: Some(705),
            output_tokens: Some(809),
        };
        let item =
            prediction::item(prediction::MODEL_ID, &context, &answer, Duration::ZERO, now).unwrap();
        assert_eq!((item.table, item.expires), (Table::Predictions, None));
        // Theirs is random.
        stored["id"] = item.body["id"].clone();
        assert_same_at_any_depth(&item.body, &stored, name);
    }
}

fn assert_same_at_any_depth(ours: &Value, theirs: &Value, place: &str) {
    if let (Some(ours), Some(theirs)) = (ours.as_f64(), theirs.as_f64()) {
        assert_eq!(ours, theirs, "{place}");
        return;
    }
    match (ours, theirs) {
        (Value::Object(ours), Value::Object(theirs)) => {
            let names = |fields: &serde_json::Map<String, Value>| {
                fields.keys().cloned().collect::<Vec<_>>()
            };
            assert_eq!(names(ours), names(theirs), "{place}");
            for (name, value) in ours {
                assert_same_at_any_depth(value, &theirs[name], name);
            }
        }
        (Value::Array(ours), Value::Array(theirs)) => {
            assert_eq!(ours.len(), theirs.len(), "{place}");
            for (ours, theirs) in ours.iter().zip(theirs) {
                assert_same_at_any_depth(ours, theirs, place);
            }
        }
        _ => assert_eq!(ours, theirs, "{place}"),
    }
}

#[test]
fn an_answer_that_is_not_a_forecast_is_refused() {
    let context = Context::default();
    let item = |text: &str| {
        let answer = Answer {
            text: text.to_owned(),
            input_tokens: None,
            output_tokens: None,
        };
        prediction::item(
            prediction::MODEL_ID,
            &context,
            &answer,
            Duration::ZERO,
            NOW.parse().unwrap(),
        )
    };
    let theirs = upstream("../full.prediction.json");
    let good = theirs["stored"]["raw_response"].as_str().unwrap();
    assert!(item(good).is_ok());
    assert!(item(&good.replace("45000.5", "60000")).is_err());
    assert!(item(&good.replace("rationale", "reason")).is_err());
    assert!(item("I cannot predict the price.").is_err());
}
