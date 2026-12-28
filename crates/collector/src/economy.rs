//! Rates, money, prices, the dollar and gold, every hour. Most change once a day
//! or less; each reading carries its own date.

use domain::calendar::utc_day;
use domain::collected::{
    ECONOMY, FedFunds, Gold, Inflation, LastKnown, MacroSnapshot, MoneySupply, TenYearYield, stamp,
};
use domain::dollar::correlation;
use domain::liquidity::{WeeklyBalance, net_liquidity};
use jiff::Timestamp;
use jiff::civil::Date;
use reqwest::Client;
use sources::{
    SourceError, bls, ecb, federal_reserve, national_bank_of_ukraine, new_york_fed, treasury,
};
use store::{Dynamo, Table, expires_in_days};

use crate::keys::Keys;
use crate::{Item, Report, SNAPSHOT_DAYS};

/// Covers the three months of the dollar index.
const CLOSES: usize = 100;

/// What the upstreams answered. One that fails costs its own reading, if the last
/// one stored cannot stand in for it.
pub struct Collected {
    pub fed_funds: Result<FedFunds, SourceError>,
    pub money: Result<MoneySupply, SourceError>,
    pub inflation: Result<Inflation, SourceError>,
    pub ten_year: Result<TenYearYield, SourceError>,
    pub dollar: Result<Vec<(Date, f64)>, SourceError>,
    pub gold: Result<Gold, SourceError>,
    pub balance: Result<WeeklyBalance, SourceError>,
    pub reverse_repo: Result<Vec<(Date, f64)>, SourceError>,
}

pub async fn fetch(client: &Client, keys: &Keys, now: Timestamp) -> Collected {
    let today = utc_day(now);
    let (fed_funds, money, inflation, ten_year, dollar, gold, balance, reverse_repo) = tokio::join!(
        new_york_fed::fetch_fed_funds(client),
        federal_reserve::fetch_money_supply(client),
        bls::fetch(client, keys.get("BLS_API_KEY")),
        treasury::fetch(client, today),
        ecb::fetch(client),
        national_bank_of_ukraine::fetch(client, today),
        federal_reserve::fetch_weekly_balance(client),
        new_york_fed::fetch_reverse_repo(client, today),
    );
    Collected {
        fed_funds,
        money,
        inflation,
        ten_year,
        dollar,
        gold,
        balance,
        reverse_repo,
    }
}

/// The item to store, unless there is no money supply, new or stored.
pub fn item(
    collected: Collected,
    closes: &[(Date, f64)],
    last: LastKnown,
    now: Timestamp,
    report: &mut Report,
) -> Result<Option<Item>, serde_json::Error> {
    let fed_funds = report.kept("fed_funds", collected.fed_funds);
    let money = report.kept("money_supply", collected.money);
    let cpi = report.kept("inflation", collected.inflation);
    let ten_yr_yield = report.kept("ten_year_yield", collected.ten_year);
    let levels = report.kept("dollar_index", collected.dollar);
    let gold = report.kept("gold", collected.gold);
    let balance = report.kept("fed_balance", collected.balance);
    let reverse_repo = report.kept("reverse_repo", collected.reverse_repo);
    let last = last.on(utc_day(now));
    let Some(m2) = money.or(last.money) else {
        return Ok(None);
    };

    let liquidity = balance
        .zip(reverse_repo)
        .and_then(|(week, repo)| net_liquidity(&week, &repo))
        .or(last.liquidity);
    let snapshot = MacroSnapshot {
        indicator: ECONOMY,
        snapshot_at: stamp(now),
        fed_funds,
        m2,
        cpi: cpi.or(last.inflation),
        dollar_btc_correlation_30d: levels
            .as_ref()
            .and_then(|levels| correlation(closes, levels)),
        dollar_index: levels
            .and_then(|levels| report.kept("dollar_index", ecb::dollar_index(&levels))),
        gold,
        ten_yr_yield,
        fed_net_liquidity: liquidity,
    };
    let expires = expires_in_days(now, SNAPSHOT_DAYS);
    Item::new(Table::Macro, &snapshot, Some(expires)).map(Some)
}

pub async fn run(
    client: &Client,
    keys: &Keys,
    store: &Dynamo,
    history: &Dynamo,
) -> Result<Report, serde_json::Error> {
    let mut report = Report::default();
    let now = Timestamp::now();
    let (collected, closes, last) = tokio::join!(
        fetch(client, keys, now),
        history.daily_closes(CLOSES),
        store.last_known(),
    );
    let closes = report.kept("daily_closes", closes).unwrap_or_default();
    let last = report.kept("last_known", last).unwrap_or_default();
    if let Some(item) = item(collected, &closes, last, now, &mut report)? {
        report.write(store, "macro", &item).await;
    }
    Ok(report)
}
