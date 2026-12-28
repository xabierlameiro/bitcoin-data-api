//! The spot ETFs and the liquidations.

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use super::Loaded;
use crate::calendar::{parse_day, parse_instant, utc_day};
use crate::etf::week_flow;
use crate::reading::MissingReason::{InsufficientHistory, NotCollected, SourceUnavailable};
use crate::reading::{Origin, Reading, StandsInFor, Unit};
use crate::source::SourceId;
use crate::stored::EtfSession;
use crate::{calendar, freshness, rules, stored};

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Institutional {
    /// Trading session the flows belong to.
    pub session: Option<String>,
    /// Weekdays ended since that session. Market holidays count as sessions.
    pub sessions_behind: Option<usize>,
    pub net_flow: Reading,
    pub net_flow_usd: Reading,
    pub holdings: Reading,
    /// Largest holder first.
    pub funds: Vec<Fund>,
    /// Flow in the source's total that no listed fund accounts for.
    pub other_funds_flow: Reading,
    pub other_funds_flow_usd: Reading,
    /// Forced closes in BTC perpetuals over the previous UTC day.
    pub liquidations_long: Reading,
    pub liquidations_short: Reading,
    pub liquidations_total: Reading,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Fund {
    pub ticker: String,
    pub holdings: Reading,
    pub holdings_usd: Reading,
    pub flow: Reading,
    pub flow_usd: Reading,
}

/// The sum of the sessions of a week.
pub(super) fn etf_week(sessions: &Loaded<Vec<EtfSession>>, now: Timestamp) -> Reading {
    let rows = sessions.get().map_or(&[][..], Vec::as_slice);
    let (newest, sum) = week_flow(rows).unzip();
    Origin {
        observed_at: newest,
        source: SourceId::Cryptoetf,
        missing: if rows.is_empty() {
            sessions.gap()
        } else {
            InsufficientHistory
        },
    }
    .within(freshness::ETF_SESSION, now)
    .judged(sum, Unit::Btc, sum.map(rules::etf_flow_7d))
}

/// A balance, or a total, with an estimate in it does not pass for a measured one.
fn holding(origin: Origin<'_>, value: Option<f64>, unit: Unit, estimated: bool) -> Reading {
    if estimated {
        origin.proxy(value, unit, StandsInFor::ReportedHoldings)
    } else {
        origin.plain(value, unit)
    }
}

pub(super) fn institutional(sessions: &Loaded<Vec<EtfSession>>, now: Timestamp) -> Institutional {
    /// Smaller gaps are rounding in the source's own total.
    const UNLISTED_FLOW_USD: f64 = 1_000_000.0;

    let item = sessions.get().and_then(|rows| rows.last());
    let session = item.map(|item| item.date.as_str());
    let flows = Origin {
        observed_at: session,
        source: SourceId::Cryptoetf,
        missing: match item {
            Some(item) if !item.has_flow() => SourceUnavailable,
            _ => sessions.gap(),
        },
    }
    .within(freshness::ETF_SESSION, now);
    let with_flow = item.filter(|item| item.has_flow());
    let unlisted = with_flow.map(|item| {
        let listed = |of: fn(&stored::EtfFund) -> f64| item.flows.iter().map(of).sum::<f64>();
        let usd = item.total_net_flow_usd - listed(|fund| fund.net_flow_usd);
        if usd.abs() < UNLISTED_FLOW_USD {
            (0.0, 0.0)
        } else {
            let btc = item.total_net_flow_btc - listed(|fund| fund.net_flow_btc);
            (btc, usd)
        }
    });

    let mut funds: Vec<Fund> = item
        .iter()
        .flat_map(|item| &item.flows)
        .map(|fund| {
            let holder = Origin {
                observed_at: Some(&fund.date),
                source: SourceId::Cryptoetf,
                missing: NotCollected,
            }
            .within(freshness::ETF_BALANCE, now);
            let held = |value, unit| holding(holder, value, unit, fund.is_estimated());
            Fund {
                ticker: fund.ticker(),
                holdings: held(Some(fund.total_holdings_btc), Unit::Btc),
                holdings_usd: held(Some(fund.total_aum_usd), Unit::Usd),
                flow: flows.plain(with_flow.map(|_| fund.net_flow_btc), Unit::Btc),
                flow_usd: flows.plain(with_flow.map(|_| fund.net_flow_usd), Unit::Usd),
            }
        })
        .collect();
    funds.sort_by(|left, right| {
        let held = |fund: &Fund| fund.holdings.value().unwrap_or(0.0);
        held(right).total_cmp(&held(left))
    });

    let oldest_holding = item
        .iter()
        .flat_map(|item| &item.flows)
        .map(|fund| fund.date.as_str())
        .min();
    let total = Origin {
        observed_at: oldest_holding.or(session),
        source: SourceId::Derived,
        missing: sessions.gap(),
    }
    .within(freshness::ETF_BALANCE, now);
    // Liquidations are those of the UTC day before the run, whatever session the
    // flows belong to: a Tuesday run can carry Friday's flows and Monday's closes.
    let liquidations_day = item
        .and_then(|item| parse_instant(item.collected_on.as_deref()?))
        .and_then(|collected| utc_day(collected).yesterday().ok())
        .map(|day| day.to_string());
    let coinalyze = Origin {
        observed_at: liquidations_day.as_deref().or(session),
        source: SourceId::Coinalyze,
        missing: sessions.gap(),
    }
    .within(freshness::DAY_BEFORE, now);
    let long = item.and_then(|item| item.liquidations_long_24h_usd);
    let short = item.and_then(|item| item.liquidations_short_24h_usd);

    Institutional {
        session: session.map(str::to_owned),
        sessions_behind: session
            .and_then(parse_day)
            .map(|day| calendar::sessions_behind(day, utc_day(now))),
        net_flow: flows.plain(with_flow.map(|item| item.total_net_flow_btc), Unit::Btc),
        net_flow_usd: flows.plain(with_flow.map(|item| item.total_net_flow_usd), Unit::Usd),
        holdings: holding(
            total,
            item.map(|item| item.total_holdings_btc),
            Unit::Btc,
            item.is_some_and(|item| item.flows.iter().any(stored::EtfFund::is_estimated)),
        ),
        funds,
        other_funds_flow: flows.plain(unlisted.map(|(btc, _)| btc), Unit::Btc),
        other_funds_flow_usd: flows.plain(unlisted.map(|(_, usd)| usd), Unit::Usd),
        liquidations_long: coinalyze.judged(long, Unit::Usd, long.map(rules::liquidations)),
        liquidations_short: coinalyze.judged(short, Unit::Usd, short.map(rules::liquidations)),
        liquidations_total: coinalyze.plain(
            item.and_then(|item| item.liquidations_total_24h_usd),
            Unit::Usd,
        ),
    }
}
