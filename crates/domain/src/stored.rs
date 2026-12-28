//! Items as the collectors write them. Unknown fields are ignored; a missing
//! required one makes the item unreadable, never zero.

use crate::etf::current_ticker;
use crate::source::SourceId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
pub struct Price {
    pub price_usd: f64,
    pub market_cap_usd: f64,
    pub volume_24h_usd: f64,
    pub price_change_24h_pct: f64,
    pub price_change_7d_pct: f64,
    pub price_change_30d_pct: f64,
    pub timestamp: String,
    pub cvd_24h_btc: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Bar {
    pub date: String,
    pub high: f64,
    pub low: f64,
    pub close: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Macro {
    pub snapshot_at: String,
    pub fed_funds: Option<FedFunds>,
    pub m2: MoneySupply,
    pub cpi: Option<Inflation>,
    pub dollar_index: Option<DollarIndex>,
    /// Only the Node collector writes it. Goes away with it.
    pub dxy: Option<Dxy>,
    pub gold: Option<Gold>,
    pub ten_yr_yield: Option<TenYearYield>,
    pub fed_net_liquidity: Option<FedLiquidity>,
    pub dollar_btc_correlation_30d: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FedFunds {
    pub date: String,
    pub target_rate_lower: f64,
    pub target_rate_upper: f64,
    pub effective_rate: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MoneySupply {
    pub date: String,
    pub value_billions_usd: f64,
    pub yoy_change_pct: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Inflation {
    pub date: String,
    pub yoy_change_pct: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DollarIndex {
    pub date: String,
    pub value: f64,
    pub change_pct_1d: f64,
    /// Oldest first, all of it with the weights of this item.
    #[serde(default)]
    pub history: Vec<DollarDay>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Dxy {
    pub value: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DollarDay {
    pub date: String,
    pub value: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Gold {
    pub date: String,
    pub price_usd_oz: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TenYearYield {
    pub date: String,
    pub yield_pct: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FedLiquidity {
    pub as_of_date: String,
    pub net_liquidity_bil: f64,
    pub change_7d_bil: Option<f64>,
    pub change_7d_pct: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CoinmetricsStatus {
    Ok,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExchangeFlowStatus {
    Ok,
    Withheld,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Onchain {
    pub timestamp: String,
    pub pending_tx_count: f64,
    pub total_fees_btc: f64,
    pub mempool_size_mb: f64,
    pub min_fee_sat_vb: f64,
    pub fee_rate_25th_percentile_sat_vb: f64,
    pub fee_rate_50th_percentile_sat_vb: f64,
    pub fee_rate_75th_percentile_sat_vb: f64,
    pub fee_rate_fastest_sat_vb: Option<f64>,
    pub hash_rate_th_s: Option<f64>,
    pub difficulty: Option<f64>,
    pub difficulty_retarget_pct: Option<f64>,
    pub block_height: Option<u64>,
    pub hash_ribbon_ema_30: Option<f64>,
    pub hash_ribbon_ema_60: Option<f64>,
    pub puell_multiple: Option<f64>,
    pub mvrv: Option<f64>,
    pub mvrv_z_score: Option<f64>,
    pub exchange_reserve_btc: Option<f64>,
    pub exchange_netflow_24h_btc: Option<f64>,
    pub exchange_netflow_7d_btc: Option<f64>,
    pub ssr: Option<f64>,
    pub usdt_market_cap_usd: Option<f64>,
    pub usdc_market_cap_usd: Option<f64>,
    pub realized_price_sth_proxy: Option<f64>,
    pub realized_price_lth_proxy: Option<f64>,
    pub coinmetrics_as_of: Option<String>,
    pub coinmetrics_status: Option<CoinmetricsStatus>,
    pub exchange_flow_status: Option<ExchangeFlowStatus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowSource {
    TftcDataset,
    Cryptoetf,
    /// Every flow in the row is a placeholder zero.
    Unavailable,
}

impl FlowSource {
    pub fn source(self) -> SourceId {
        match self {
            Self::TftcDataset => SourceId::Tftc,
            Self::Cryptoetf | Self::Unavailable => SourceId::Cryptoetf,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct EtfSession {
    pub date: String,
    pub total_net_flow_btc: f64,
    pub total_net_flow_usd: f64,
    pub total_holdings_btc: f64,
    pub flows: Vec<EtfFund>,
    pub flow_source_status: Option<FlowSource>,
    pub collected_on: Option<String>,
    pub liquidations_long_24h_usd: Option<f64>,
    pub liquidations_short_24h_usd: Option<f64>,
    pub liquidations_total_24h_usd: Option<f64>,
}

impl EtfSession {
    pub fn flow_source(&self) -> SourceId {
        self.flow_source_status
            .map_or(SourceId::Cryptoetf, FlowSource::source)
    }

    /// Rows from before the status existed are read as having no flow.
    pub fn has_flow(&self) -> bool {
        !matches!(
            self.flow_source_status,
            None | Some(FlowSource::Unavailable)
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EtfFund {
    pub fund: String,
    /// Day the holdings refer to. Sponsors publish a day after the flows.
    pub date: String,
    pub net_flow_btc: f64,
    pub net_flow_usd: f64,
    pub total_holdings_btc: f64,
    pub total_aum_usd: f64,
    pub source: String,
}

impl EtfFund {
    pub fn ticker(&self) -> String {
        current_ticker(&self.fund)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Funding {
    pub timestamp: String,
    pub funding_rate_pct: f64,
    pub annualized_rate_pct: f64,
    pub next_funding_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Options {
    pub exchange: String,
    pub timestamp: String,
    /// Deribit's index in the items stored before.
    #[serde(alias = "dvol_30d")]
    pub implied_volatility_30d: Option<f64>,
    pub skew_25d_1m_pct: Option<f64>,
}

impl Options {
    pub fn source(&self) -> SourceId {
        if self.exchange == "deribit" {
            SourceId::Deribit
        } else {
            SourceId::Binance
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Bullish,
    Bearish,
    Neutral,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Headline {
    pub title: String,
    pub source_name: String,
    pub source_url: String,
    pub published_at: String,
    pub classification: Option<Classification>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Classification {
    pub sentiment: Direction,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Prediction {
    pub created_at: String,
    pub data_snapshot_at: String,
    pub baseline_price_usd: Option<f64>,
    pub price_targets: Vec<PriceTarget>,
    pub key_signals: Vec<String>,
    pub risks: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PredictionTargets {
    pub created_at: String,
    pub baseline_price_usd: Option<f64>,
    pub price_targets: Vec<PriceTarget>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceTarget {
    pub timeframe_days: u32,
    pub target_price_usd: f64,
    pub low_bound_usd: f64,
    pub high_bound_usd: f64,
    pub confidence: f64,
    pub direction: Direction,
}

/// Not stored: read from alternative.me by the API.
#[derive(Debug, Clone)]
pub struct FearAndGreed {
    pub value: f64,
    pub observed_on: String,
}
