//! Valuation, exchanges, stablecoins, miners and the mempool.

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use super::Loaded;
use crate::reading::MissingReason::{ImplausibleSource, SourceUnavailable};
use crate::reading::{Origin, Reading, StandsInFor, Unit};
use crate::source::SourceId;
use crate::stored::{CoinmetricsStatus, ExchangeFlowStatus};
use crate::{freshness, indicators, rules, stored};

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Onchain {
    pub mvrv: Reading,
    /// Distance from its own 90-day mean. Not the MVRV Z-Score.
    pub mvrv_deviation: Reading,
    pub nupl: Reading,
    pub exchange_reserve: Reading,
    pub exchange_netflow_1d: Reading,
    pub exchange_netflow_7d: Reading,
    pub stablecoin_supply_ratio: Reading,
    pub usdt_market_cap: Reading,
    pub usdc_market_cap: Reading,
    pub mean_price_90d: Reading,
    pub mean_price_365d: Reading,
    pub hash_rate: Reading,
    pub hash_rate_sma_30d: Reading,
    pub hash_rate_sma_60d: Reading,
    pub difficulty: Reading,
    pub next_difficulty_change: Reading,
    pub puell_multiple: Reading,
    pub pending_transactions: Reading,
    pub mempool_size: Reading,
    pub mempool_fees: Reading,
    pub fee_minimum: Reading,
    pub fee_economy: Reading,
    pub fee_one_hour: Reading,
    pub fee_half_hour: Reading,
    pub fee_next_block: Reading,
}

pub(super) fn onchain(table: &Loaded<stored::Onchain>, now: Timestamp) -> Onchain {
    let item = table.get();
    let taken_at = item.map(|item| item.timestamp.as_str());
    let origin = |source| {
        Origin {
            observed_at: taken_at,
            source,
            missing: table.gap(),
        }
        .within(freshness::HOURLY, now)
    };
    let pick = |of: fn(&stored::Onchain) -> Option<f64>| item.and_then(of);

    let mempool = origin(SourceId::MempoolSpace);
    let coingecko = origin(SourceId::Coingecko);
    let binance = origin(SourceId::Binance);
    let has_no_coinmetrics =
        item.is_some_and(|item| item.coinmetrics_status == Some(CoinmetricsStatus::Unavailable));
    let coinmetrics = Origin {
        observed_at: item
            .and_then(|item| item.coinmetrics_as_of.as_deref())
            .or(taken_at),
        source: SourceId::Coinmetrics,
        missing: if has_no_coinmetrics {
            SourceUnavailable
        } else {
            table.gap()
        },
    }
    .within(freshness::DAY_BEFORE, now);
    let is_withheld =
        item.is_some_and(|item| item.exchange_flow_status == Some(ExchangeFlowStatus::Withheld));
    let flows = if is_withheld {
        coinmetrics.because(ImplausibleSource)
    } else {
        coinmetrics
    };

    let mvrv = pick(|item| item.mvrv);
    let flow_1d = pick(|item| item.exchange_netflow_24h_btc);
    let flow_7d = pick(|item| item.exchange_netflow_7d_btc);
    let supply_ratio = pick(|item| item.ssr);
    let hash_fast = pick(|item| item.hash_ribbon_sma_30);
    let hash_slow = pick(|item| item.hash_ribbon_sma_60);
    let ribbon = hash_fast
        .zip(hash_slow)
        .map(|(fast, slow)| rules::hash_ribbon(fast, slow));
    let retarget = pick(|item| item.difficulty_retarget_pct);
    let fee = |of: fn(&stored::Onchain) -> f64| mempool.plain(item.map(of), Unit::SatPerVbyte);

    Onchain {
        mvrv: coinmetrics.judged(mvrv, Unit::Ratio, mvrv.map(rules::mvrv)),
        mvrv_deviation: coinmetrics.plain(pick(|item| item.mvrv_z_score), Unit::Sigma),
        nupl: coinmetrics.plain(mvrv.and_then(indicators::nupl), Unit::Ratio),
        exchange_reserve: flows.plain(pick(|item| item.exchange_reserve_btc), Unit::Btc),
        exchange_netflow_1d: flows.judged(
            flow_1d,
            Unit::Btc,
            flow_1d.map(rules::exchange_netflow_1d),
        ),
        exchange_netflow_7d: flows.judged(
            flow_7d,
            Unit::Btc,
            flow_7d.map(rules::exchange_netflow_7d),
        ),
        stablecoin_supply_ratio: coingecko.judged(
            supply_ratio,
            Unit::Ratio,
            supply_ratio.map(rules::stablecoin_supply_ratio),
        ),
        usdt_market_cap: coingecko.plain(pick(|item| item.usdt_market_cap_usd), Unit::Usd),
        usdc_market_cap: coingecko.plain(pick(|item| item.usdc_market_cap_usd), Unit::Usd),
        mean_price_90d: binance.proxy(
            pick(|item| item.realized_price_sth_proxy),
            Unit::Usd,
            StandsInFor::ShortTermHolderRealizedPrice,
        ),
        mean_price_365d: binance.proxy(
            pick(|item| item.realized_price_lth_proxy),
            Unit::Usd,
            StandsInFor::LongTermHolderRealizedPrice,
        ),
        hash_rate: mempool.plain(
            pick(|item| item.hash_rate_th_s).map(|terahashes| terahashes / 1e6),
            Unit::ExahashPerSecond,
        ),
        hash_rate_sma_30d: mempool.judged(hash_fast, Unit::ExahashPerSecond, ribbon),
        hash_rate_sma_60d: mempool.plain(hash_slow, Unit::ExahashPerSecond),
        difficulty: mempool.plain(pick(|item| item.difficulty), Unit::Difficulty),
        next_difficulty_change: mempool.judged(
            retarget,
            Unit::Percent,
            retarget.map(rules::difficulty_change),
        ),
        puell_multiple: mempool.plain(pick(|item| item.puell_multiple), Unit::Ratio),
        pending_transactions: mempool
            .plain(item.map(|item| item.pending_tx_count), Unit::Transactions),
        mempool_size: mempool.plain(item.map(|item| item.mempool_size_mb), Unit::Megabytes),
        mempool_fees: mempool.plain(item.map(|item| item.total_fees_btc), Unit::Btc),
        fee_minimum: fee(|item| item.min_fee_sat_vb),
        fee_economy: fee(|item| item.fee_rate_25th_percentile_sat_vb),
        fee_one_hour: fee(|item| item.fee_rate_50th_percentile_sat_vb),
        fee_half_hour: fee(|item| item.fee_rate_75th_percentile_sat_vb),
        fee_next_block: mempool.plain(pick(|item| item.fee_rate_fastest_sat_vb), Unit::SatPerVbyte),
    }
}
