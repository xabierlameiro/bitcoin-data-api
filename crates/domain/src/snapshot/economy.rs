//! The Fed, inflation, the dollar, gold and the 10-year bond.

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use super::Loaded;
use crate::reading::MissingReason::SourceUnavailable;
use crate::reading::{Origin, Reading, Unit};
use crate::source::SourceId;
use crate::{freshness, rules, stored};

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Economy {
    pub fed_target_low: Reading,
    pub fed_target_high: Reading,
    pub fed_effective: Reading,
    pub net_liquidity: Reading,
    pub net_liquidity_change_7d: Reading,
    pub net_liquidity_change_7d_pct: Reading,
    pub m2: Reading,
    pub m2_yoy: Reading,
    /// Our own, against seven currencies. 2 January 2026 = 100.
    pub dollar_index: Reading,
    pub dollar_index_change_1d: Reading,
    pub gold: Reading,
    pub ten_year_yield: Reading,
    pub cpi_yoy: Reading,
    /// Daily returns over the last 30 sessions both traded.
    pub dollar_btc_correlation: Reading,
}

pub(super) fn economy(table: &Loaded<stored::Macro>, now: Timestamp) -> Economy {
    let item = table.get();
    let origin = |observed_at, source, limit| {
        Origin {
            observed_at,
            source,
            missing: match item {
                Some(_) => SourceUnavailable,
                None => table.gap(),
            },
        }
        .within(limit, now)
    };

    let fed = item.and_then(|item| item.fed_funds.as_ref());
    let fed_origin = origin(
        fed.map(|fed| fed.date.as_str()),
        SourceId::NewYorkFed,
        freshness::DAILY_RATE,
    );
    let m2 = item.map(|item| &item.m2);
    let m2_origin = origin(
        m2.map(|m2| m2.date.as_str()),
        SourceId::FederalReserve,
        freshness::MONTHLY,
    );
    let m2_yoy = m2.map(|m2| m2.yoy_change_pct);
    let liquidity = item.and_then(|item| item.fed_net_liquidity.as_ref());
    let liquidity_origin = origin(
        liquidity.map(|liquidity| liquidity.as_of_date.as_str()),
        SourceId::FederalReserve,
        freshness::WEEKLY,
    );
    let liquidity_pct = liquidity.and_then(|liquidity| liquidity.change_7d_pct);
    let liquidity_verdict = liquidity_pct.map(rules::fed_liquidity);
    let dollar = item.and_then(|item| item.dollar_index.as_ref());
    let dollar_origin = origin(
        dollar.map(|dollar| dollar.date.as_str()),
        SourceId::Derived,
        freshness::EXCHANGE_RATES,
    );
    let dollar_change = dollar.map(|dollar| dollar.change_pct_1d);
    let gold = item.and_then(|item| item.gold.as_ref());
    let ten_year = item.and_then(|item| item.ten_yr_yield.as_ref());
    let ten_year_pct = ten_year.map(|bond| bond.yield_pct);
    let cpi = item.and_then(|item| item.cpi.as_ref());
    let cpi_yoy = cpi.map(|cpi| cpi.yoy_change_pct);
    let correlation = item.and_then(|item| item.dollar_btc_correlation_30d);

    Economy {
        fed_target_low: fed_origin.plain(fed.map(|fed| fed.target_rate_lower), Unit::Percent),
        fed_target_high: fed_origin.plain(fed.map(|fed| fed.target_rate_upper), Unit::Percent),
        fed_effective: fed_origin.plain(fed.map(|fed| fed.effective_rate), Unit::Percent),
        net_liquidity: liquidity_origin.judged(
            liquidity.map(|liquidity| liquidity.net_liquidity_bil),
            Unit::UsdBillions,
            liquidity_verdict,
        ),
        net_liquidity_change_7d: liquidity_origin.judged(
            liquidity.and_then(|liquidity| liquidity.change_7d_bil),
            Unit::UsdBillions,
            liquidity_verdict,
        ),
        net_liquidity_change_7d_pct: liquidity_origin.judged(
            liquidity_pct,
            Unit::Percent,
            liquidity_verdict,
        ),
        m2: m2_origin.judged(
            m2.map(|m2| m2.value_billions_usd),
            Unit::UsdBillions,
            m2_yoy.map(rules::m2_growth),
        ),
        m2_yoy: m2_origin.judged(m2_yoy, Unit::Percent, m2_yoy.map(rules::m2_growth)),
        dollar_index: dollar_origin.judged(
            dollar.map(|dollar| dollar.value),
            Unit::Index,
            dollar_change.map(rules::dollar_change),
        ),
        dollar_index_change_1d: dollar_origin.judged(
            dollar_change,
            Unit::Percent,
            dollar_change.map(rules::dollar_change),
        ),
        gold: origin(
            gold.map(|gold| gold.date.as_str()),
            SourceId::NationalBankOfUkraine,
            freshness::DAILY_RATE,
        )
        .plain(gold.map(|gold| gold.price_usd_oz), Unit::UsdPerOunce),
        ten_year_yield: origin(
            ten_year.map(|bond| bond.date.as_str()),
            SourceId::Treasury,
            freshness::DAILY_RATE,
        )
        .judged(
            ten_year_pct,
            Unit::Percent,
            ten_year_pct.map(rules::ten_year_yield),
        ),
        cpi_yoy: origin(
            cpi.map(|cpi| cpi.date.as_str()),
            SourceId::Bls,
            freshness::MONTHLY,
        )
        .judged(cpi_yoy, Unit::Percent, cpi_yoy.map(rules::inflation)),
        // Its last pair cannot be newer than the index.
        dollar_btc_correlation: dollar_origin.plain(correlation, Unit::Ratio),
    }
}
