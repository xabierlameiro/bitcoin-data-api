//! What each domain stores for the answers in `fixtures/upstream`. The items are
//! in the `.items.json` files. A change in one is either meant or a mistake, and
//! the diff says which. To write them again:
//!
//! `UPDATE_ITEMS=1 cargo test -p collector --test items`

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
use domain::stored::{FlowSource, LastSession};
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
        daily_bars: binance::daily_bars(&candles("spot")),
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

/// Compares with the file of that name. A figure is read back from its text on
/// both sides, so `1` and `1.0` stay apart.
fn assert_stored(items: &[Item], name: &str) {
    assert_same(
        items.iter().map(stored).collect(),
        &format!("{name}.items.json"),
    );
}

fn assert_same(ours: Value, name: &str) {
    if std::env::var_os("UPDATE_ITEMS").is_some() {
        let path = format!(
            "{}/../../fixtures/upstream/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = serde_json::to_string_pretty(&ours).unwrap();
        fs::write(path, text + "\n").unwrap();
    }
    assert_eq!(ours, upstream(name));
}

#[test]
fn the_price_and_the_finished_day_are_stored() {
    let (items, report) = items(recorded_price());
    assert_eq!(report, Report::default());
    let [snapshot, bar] = items.as_slice() else {
        panic!("expected two items, got {items:?}");
    };
    assert_eq!(
        (snapshot.table, bar.table),
        (Table::Prices, Table::DailyBars)
    );
    assert_eq!(bar.expires, None);
    assert_stored(&items, "price");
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
fn the_network_is_stored() {
    let (collected, closes) = recorded_onchain();
    let (item, report) = onchain_item(collected, &closes);
    assert_eq!(report, Report::default());
    assert_stored(&[item.unwrap()], "onchain");
}

#[test]
fn only_the_days_that_no_snapshot_has_are_filled_in() {
    let day = |date: &str, netflow| coinmetrics::Day {
        date: date.parse().unwrap(),
        mvrv: 1.4,
        netflow,
        reserve: 2_600_000.0,
    };
    let days = [
        day("2026-09-22", Some(1.0)),
        day("2026-09-23", Some(2.0)),
        day("2026-12-19", None),
        day("2026-12-20", Some(4.0)),
    ];
    let stored = ["2026-12-20".parse().unwrap()].into();
    let items = onchain::missing_days(&days, &stored, NOW.parse().unwrap()).unwrap();
    // The first one is over 90 days old.
    let seen: Vec<_> = items.iter().map(|item| &item.body["timestamp"]).collect();
    assert_eq!(
        seen,
        ["2026-09-23T23:59:59.999Z", "2026-12-19T23:59:59.999Z"]
    );
    assert_eq!(items[0].body["exchange_netflow_24h_btc"], 2.0);
    assert_eq!(items[1].body["exchange_flow_status"], "withheld");
    assert!(items[1].body.get("exchange_netflow_24h_btc").is_none());
    assert_eq!(items[0].expires, Some(1_797_983_999));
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

/// The recorded marks were made with a volatility of 62 points.
#[test]
fn the_funding_and_the_options_are_stored() {
    let (items, report) = options_items(recorded_options());
    assert_eq!(report, Report::default());
    let [_, chain] = items.as_slice() else {
        panic!("expected two items, got {items:?}");
    };
    let volatility = chain.body["implied_volatility_30d"].as_f64().unwrap();
    assert!((volatility - 62.0).abs() < 0.5, "{volatility}");
    assert_stored(&items, "options");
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

fn recorded_macro() -> (economy::Collected, Vec<(Date, f64)>) {
    let answers = upstream("macro.json");
    let text = |name: &str| answers[name].as_str().unwrap();
    let collected = economy::Collected {
        fed_funds: new_york_fed::fed_funds(&answer(&answers, "effr")),
        money: federal_reserve::money_supply(text("h6")),
        inflation: bls::inflation(&answer(&answers, "bls")),
        ten_year: treasury::yields(text("treasury")).and_then(treasury::ten_year),
        dollar: Ok(answer(&answers, "dollar")),
        gold: Err(SourceError::Unusable("down")),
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

#[test]
fn the_economy_is_stored() {
    let (item, report) = macro_item(recorded_macro().0, LastKnown::default());
    assert_eq!(report.failed, ["gold"]);
    assert_stored(&[item.unwrap()], "macro");
}

fn last_known() -> LastKnown {
    let item = &upstream("macro.items.json")[0];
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
    let (body, last) = (item.unwrap().body, upstream("macro.items.json"));
    for reading in ["m2", "cpi", "fed_net_liquidity"] {
        assert_eq!(body[reading], last[0][reading]);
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
    let answers = upstream("news.json");
    let articles = answers["articles"].as_array().unwrap();
    articles
        .iter()
        .map(|article| Article {
            publisher: "news.example",
            title: answer(article, "title"),
            url: answer(article, "url"),
            published_at: answer(article, "published_at"),
        })
        .collect()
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

const MODEL: &str = "a-model";

#[test]
fn the_headlines_are_stored_with_their_scores() {
    let items = news_items(recorded_articles(), &[], 20);
    assert_eq!(items.len(), 20);
    for item in &items {
        assert_eq!(item.body["id"], item.body["classification"]["news_item_id"]);
    }
    assert_stored(&items, "news");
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

fn recorded_funds() -> (institutional::Collected, LastSession) {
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
    let last = LastSession {
        date: "2026-12-21".to_owned(),
        collected_on: Some("2026-12-22T06:00:12.000Z".to_owned()),
        flows: answer(&answers, "stored"),
        total_net_flow_btc: 5.0,
        total_net_flow_usd: 6.0,
        flow_source_status: Some(FlowSource::Cryptoetf),
        liquidations_long_24h_usd: Some(3.0),
        liquidations_short_24h_usd: Some(4.0),
    };
    (collected, last)
}

fn funds_item(
    collected: institutional::Collected,
    last: Option<Option<&LastSession>>,
) -> (Option<Item>, Report) {
    let mut report = Report::default();
    let item = institutional::item(collected, last, NOW.parse().unwrap(), &mut report).unwrap();
    (item, report)
}

#[test]
fn the_session_is_stored_with_a_row_for_each_fund() {
    let (collected, last) = recorded_funds();
    let (item, report) = funds_item(collected, Some(Some(&last)));
    assert_eq!(report, Report::default());
    let item = item.unwrap();
    assert_eq!((item.table, item.expires), (Table::Institutional, None));
    let funds = item.body["flows"].as_array().unwrap();
    assert_eq!(funds.len(), TICKERS.len());
    // The one the source lists without coins.
    let kept = funds.iter().find(|row| row["fund"] == "MSBT").unwrap();
    assert!(kept["source"].as_str().unwrap().ends_with("+carried"));
    assert_stored(&[item], "institutional");
}

/// The second run of a day writes over the first one.
#[test]
fn liquidations_already_stored_are_not_erased() {
    let long = |collected_on: &str, date: &str| {
        let (collected, last) = recorded_funds();
        let collected = institutional::Collected {
            liquidations: Err(SourceError::Unusable("down")),
            ..collected
        };
        let last = LastSession {
            date: date.to_owned(),
            collected_on: Some(collected_on.to_owned()),
            ..last
        };
        let body = funds_item(collected, Some(Some(&last))).0.unwrap().body;
        body.get("liquidations_long_24h_usd")
            .and_then(Value::as_f64)
    };
    let (today, session) = ("2026-12-22T06:00:12.000Z", "2026-12-21");
    assert_eq!(long(today, session), Some(3.0));
    // Those of another day are not today's.
    assert_eq!(long("2026-12-21T23:00:12.000Z", session), None);
    assert_eq!(long(today, "2026-12-18"), None);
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
fn without_flows_the_last_session_keeps_its_own_with_the_new_balances() {
    let without_flows = || institutional::Collected {
        session: Err(SourceError::Unusable("down")),
        ..recorded_funds().0
    };
    let mut last = recorded_funds().1;
    "2026-12-18".clone_into(&mut last.date);
    for fund in &mut last.flows {
        fund.net_flow_usd = 0.0;
    }
    last.flows[0].net_flow_btc = 5.0;
    last.flows[0].net_flow_usd = 6.0;
    let (item, report) = funds_item(without_flows(), Some(Some(&last)));
    assert_eq!(report.failed, ["etf_flows"]);
    let body = item.unwrap().body;
    assert_eq!(body["date"], "2026-12-18");
    assert_eq!(body["collected_on"], NOW);
    assert_eq!(body["flow_source_status"], "cryptoetf");
    assert_eq!(body["total_net_flow_usd"], 6.0);
    assert_eq!(body["largest_inflow_fund"], last.flows[0].ticker());
    let recorded = funds_item(recorded_funds().0, Some(Some(&last))).0.unwrap();
    assert_eq!(
        body["total_holdings_btc"],
        recorded.body["total_holdings_btc"]
    );

    // With no session to go back to, there is nothing to say.
    assert!(funds_item(without_flows(), Some(None)).0.is_none());
    assert!(funds_item(without_flows(), None).0.is_none());
}

#[test]
fn without_the_closing_price_the_flows_use_the_one_of_the_balances() {
    let without_close = || institutional::Collected {
        close: Err(SourceError::Unusable("down")),
        ..recorded_funds().0
    };
    let last = recorded_funds().1;
    let (item, report) = funds_item(without_close(), Some(Some(&last)));
    assert_eq!(report.failed, ["etf_close"]);
    let body = item.unwrap().body;
    assert_eq!(body["flow_source_status"], "cryptoetf");
    let price =
        body["total_net_flow_usd"].as_f64().unwrap() / body["total_net_flow_btc"].as_f64().unwrap();
    assert!((price - 46_000.0).abs() < 10.0, "{price}");

    // Of another day, it is not that price.
    let mut collected = without_close();
    collected.balances.as_mut().unwrap().funds[0].date = "2026-12-22".parse().unwrap();
    let body = funds_item(collected, Some(Some(&last))).0.unwrap().body;
    assert_eq!(body["total_net_flow_usd"], 6.0);
}

#[test]
fn a_fund_that_stops_reporting_is_noticed() {
    let (mut collected, last) = recorded_funds();
    collected.session.as_mut().unwrap().later_days = 2;
    assert_eq!(
        funds_item(collected, Some(Some(&last))).1.failed,
        ["etf_session"]
    );
}

#[test]
fn a_total_without_some_funds_is_reported() {
    let (collected, _) = recorded_funds();
    let (item, report) = funds_item(collected, Some(None));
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
    let (item, report) = funds_item(unanswered(), Some(None));
    assert!(item.is_none());
    assert_eq!(report.failed.len(), 4);
    let flows_only = institutional::Collected {
        session: recorded_funds().0.session,
        ..unanswered()
    };
    assert!(funds_item(flows_only, Some(None)).0.is_none());
}

/// The figures come from the tables, so these are the fixtures of the API.
#[tokio::test]
async fn the_figures_are_asked_about_and_the_answer_is_stored() {
    for name in ["full", "gaps"] {
        let path = format!("{}/../../fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
        let store = Store::Fixture(Fixture::open(path.as_ref()).unwrap());
        let now = NOW.parse().unwrap();
        let context = Context::new(&store.inputs().await, now).unwrap();
        let answer = Answer {
            text: model_answer(),
            input_tokens: Some(705),
            output_tokens: Some(809),
        };
        let item =
            prediction::item(prediction::MODEL_ID, &context, &answer, Duration::ZERO, now).unwrap();
        assert_eq!((item.table, item.expires), (Table::Predictions, None));
        let prompt = prediction::question(&context).prompt;
        let asked: Vec<&str> = prompt.lines().collect();
        assert_same(
            serde_json::json!({"asked": asked, "stored": item.body}),
            &format!("{name}.prediction.json"),
        );
    }
}

fn model_answer() -> String {
    let answers = upstream("prediction.json");
    format!("```json\n{}\n```", answers["answer"])
}

#[test]
fn an_answer_that_is_not_a_forecast_is_refused() {
    let context = Context {
        price_usd: 75_000.0,
        ..Context::default()
    };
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
    let good = model_answer();
    assert!(item(&good).is_ok());
    assert!(item(&good.replace("71000.5", "80000")).is_err());
    assert!(item(&good.replace("rationale", "reason")).is_err());
    assert!(item("I cannot predict the price.").is_err());
}
