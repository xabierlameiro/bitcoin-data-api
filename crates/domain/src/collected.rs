//! Items as the collectors write them: the other side of `stored`, which reads
//! them back. A figure that was not read is absent, never zero.

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::calendar::{days_between, parse_day};
use crate::reading::Verdict;
use crate::stored::{CoinmetricsStatus, EtfFund, ExchangeFlowStatus, FlowSource};

/// The only partition of the price tables.
pub const BITCOIN: &str = "BTCUSD";
/// The only partition of the macro table.
pub const ECONOMY: &str = "COMPOSITE";
/// The only partition of the institutional table.
pub const FUNDS: &str = "ETF_AGGREGATE";
/// The only partition of the on-chain table.
pub const NETWORK: &str = "MEMPOOL";
/// The two partitions of the options table.
pub const FUNDING: &str = "binance";
pub const OPTIONS: &str = "binance_options";
/// The only partition of the predictions table.
pub const FORECASTS: &str = "PREDICTION";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PriceSnapshot {
    pub symbol: &'static str,
    pub timestamp: String,
    pub price_usd: f64,
    pub market_cap_usd: f64,
    pub volume_24h_usd: f64,
    pub price_change_24h_pct: f64,
    pub price_change_7d_pct: f64,
    pub price_change_30d_pct: f64,
    pub source: &'static str,
    /// Taker buys less taker sells over the last 24 hours, in bitcoin.
    pub cvd_24h_btc: Option<f64>,
}

/// A finished day. Never the one in progress.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DailyBar {
    pub symbol: &'static str,
    pub date: String,
    pub timestamp: String,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

/// The economy, each reading with the date it belongs to. The readers require the
/// money supply.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MacroSnapshot {
    pub indicator: &'static str,
    pub snapshot_at: String,
    pub fed_funds: Option<FedFunds>,
    pub m2: MoneySupply,
    pub cpi: Option<Inflation>,
    pub dollar_index: Option<DollarIndex>,
    pub gold: Option<Gold>,
    pub ten_yr_yield: Option<TenYearYield>,
    pub fed_net_liquidity: Option<FedLiquidity>,
    pub dollar_btc_correlation_30d: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FedFunds {
    pub date: String,
    pub target_rate_lower: f64,
    pub target_rate_upper: f64,
    pub effective_rate: f64,
    pub source: &'static str,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct MoneySupply {
    pub date: String,
    pub value_billions_usd: f64,
    pub yoy_change_pct: f64,
    pub mom_change_pct: f64,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Inflation {
    pub date: String,
    pub index_value: f64,
    pub yoy_change_pct: f64,
    pub mom_change_pct: f64,
    pub series_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DollarIndex {
    pub date: String,
    pub value: f64,
    pub change_1d: f64,
    pub change_pct_1d: f64,
    pub source: &'static str,
    /// Three months, oldest first, all of it with the weights in use today.
    pub history: Vec<DatedValue>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DatedValue {
    pub date: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Gold {
    pub date: String,
    pub price_usd_oz: f64,
    pub change_pct_1d: Option<f64>,
    pub source: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TenYearYield {
    pub date: String,
    pub yield_pct: f64,
    pub change_1d: f64,
    pub series_id: &'static str,
}

/// Billions of dollars.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct FedLiquidity {
    pub fed_balance_sheet_bil: f64,
    pub reverse_repo_bil: f64,
    pub tga_bil: f64,
    pub net_liquidity_bil: f64,
    pub change_7d_bil: Option<f64>,
    pub change_7d_pct: Option<f64>,
    pub as_of_date: String,
}

/// The last stored readings that change once a week or once a month. They stand
/// in for the ones a run cannot collect, with their own date.
#[derive(Debug, Clone, Default)]
pub struct LastKnown {
    pub money: Option<MoneySupply>,
    pub inflation: Option<Inflation>,
    pub liquidity: Option<FedLiquidity>,
}

/// Published up to seven weeks after the first of its month, and replaced a month
/// later.
const MONTHLY_DAYS: i64 = 100;
/// One publication may have been missed, no more.
const WEEKLY_DAYS: i64 = 14;

impl LastKnown {
    /// Leaves out what is too old to stand in for anything.
    pub fn on(self, today: Date) -> Self {
        let within = |date: &str, days| {
            parse_day(date).is_some_and(|date| days_between(date, today) <= days)
        };
        Self {
            money: self.money.filter(|last| within(&last.date, MONTHLY_DAYS)),
            inflation: self
                .inflation
                .filter(|last| within(&last.date, MONTHLY_DAYS)),
            liquidity: self
                .liquidity
                .filter(|last| within(&last.as_of_date, WEEKLY_DAYS)),
        }
    }
}

/// The network and what is read from it. The figures from Coin Metrics belong to
/// `coinmetrics_as_of`, the rest to `timestamp`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OnchainSnapshot {
    pub metric: &'static str,
    pub timestamp: String,
    pub source: &'static str,
    pub pending_tx_count: u64,
    pub total_fees_btc: f64,
    pub mempool_size_mb: f64,
    pub min_fee_sat_vb: f64,
    /// The next three are the source's economy, one-hour and half-hour rates,
    /// not percentiles: with other names the items already stored could not be read.
    pub fee_rate_25th_percentile_sat_vb: f64,
    pub fee_rate_50th_percentile_sat_vb: f64,
    pub fee_rate_75th_percentile_sat_vb: f64,
    pub fee_rate_fastest_sat_vb: f64,
    pub hash_rate_th_s: Option<f64>,
    pub difficulty: Option<f64>,
    pub difficulty_retarget_pct: Option<f64>,
    pub block_height: Option<u64>,
    pub hash_ribbon_sma_30: Option<f64>,
    pub hash_ribbon_sma_60: Option<f64>,
    pub hash_ribbon_signal: Option<Verdict>,
    pub puell_multiple: Option<f64>,
    pub mvrv: Option<f64>,
    pub mvrv_z_score: Option<f64>,
    pub exchange_reserve_btc: Option<f64>,
    pub exchange_netflow_24h_btc: Option<f64>,
    pub exchange_netflow_7d_btc: Option<f64>,
    pub exchange_flow_status: Option<ExchangeFlowStatus>,
    pub coinmetrics_as_of: Option<String>,
    pub coinmetrics_status: CoinmetricsStatus,
    pub usdt_market_cap_usd: Option<f64>,
    pub usdc_market_cap_usd: Option<f64>,
    pub ssr: Option<f64>,
    /// Mean closes, not a realised price.
    pub realized_price_sth_proxy: Option<f64>,
    pub realized_price_lth_proxy: Option<f64>,
}

/// What longs pay shorts on the perpetual, every eight hours. Negative is the
/// other way round.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FundingRate {
    pub exchange: &'static str,
    pub symbol: String,
    pub funding_rate: f64,
    pub funding_rate_pct: f64,
    pub annualized_rate_pct: f64,
    pub next_funding_at: String,
    /// The exchange's own clock.
    pub timestamp: String,
    pub source: &'static str,
}

/// Stored with its nulls, so that a missing figure is not a missing field.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OptionsSnapshot {
    pub exchange: &'static str,
    pub timestamp: String,
    pub implied_volatility_30d: Option<f64>,
    pub skew_25d_1m_pct: Option<f64>,
    pub source: &'static str,
}

/// A day of the history that no snapshot has, written when its source gives it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OnchainDay {
    pub metric: &'static str,
    /// The end of that day.
    pub timestamp: String,
    pub source: &'static str,
    pub coinmetrics_as_of: String,
    pub coinmetrics_status: CoinmetricsStatus,
    pub mvrv: f64,
    pub exchange_netflow_24h_btc: Option<f64>,
    pub exchange_flow_status: ExchangeFlowStatus,
    pub exchange_reserve_btc: f64,
}

/// The liquidations of a day, in dollars.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Liquidations {
    pub long: f64,
    pub short: f64,
}

/// The flows of a session, with the newest balances there were when it was read.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EtfSnapshot {
    pub entity: &'static str,
    /// The session of the flows.
    pub date: String,
    pub collected_on: String,
    pub total_net_flow_btc: f64,
    pub total_net_flow_usd: f64,
    pub total_holdings_btc: f64,
    pub largest_inflow_fund: Option<String>,
    pub largest_outflow_fund: Option<String>,
    pub flows: Vec<EtfFund>,
    pub flow_source_status: FlowSource,
    /// Of the UTC day before the run.
    pub liquidations_long_24h_usd: Option<f64>,
    pub liquidations_short_24h_usd: Option<f64>,
    pub liquidations_total_24h_usd: Option<f64>,
}

/// UTC with milliseconds, as every stored key is written. Keys sort as text, so
/// the width cannot change.
pub fn stamp(time: Timestamp) -> String {
    format!("{time:.3}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_always_have_three_decimals() {
        let stamp_of = |text: &str| stamp(text.parse().unwrap());
        assert_eq!(stamp_of("2026-12-22T15:04:35Z"), "2026-12-22T15:04:35.000Z");
        assert_eq!(
            stamp_of("2026-12-22T15:04:35.507999Z"),
            "2026-12-22T15:04:35.507Z"
        );
    }
}
