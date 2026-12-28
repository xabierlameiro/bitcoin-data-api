//! The document the website reads, and how it is put together.

use jiff::{Timestamp, Unit as TimeUnit};
use schemars::JsonSchema;
use serde::Serialize;

use crate::calendar::{self, days_between, parse_day, parse_instant, utc_day};
use crate::confluence::{self, Confluence, SignalId};
use crate::etf::week_flow;
use crate::headlines::outlets;
use crate::history::{self, FundingRow, History, MacroRow, OnchainRow};
use crate::indicators;
use crate::outcomes::{self, HorizonRecord};
use crate::reading::MissingReason::{
    ImplausibleSource, InsufficientHistory, NotCollected, ReadFailed, SourceUnavailable,
};
use crate::reading::{MissingReason, Origin, Reading, StandsInFor, Unit, Verdict};
use crate::rules;
use crate::source::{SourceCredit, SourceId};
use crate::stored::{
    self, Bar, CoinmetricsStatus, Direction, EtfSession, ExchangeFlowStatus, Headline,
};
use crate::trend::{self, TrendScore};

pub const SCHEMA_VERSION: u32 = 1;

/// What came back from reading one table.
#[derive(Debug, Clone, Default)]
pub enum Loaded<T> {
    Found(T),
    Empty,
    #[default]
    Failed,
}

impl<T> Loaded<T> {
    pub fn get(&self) -> Option<&T> {
        match self {
            Self::Found(value) => Some(value),
            Self::Empty | Self::Failed => None,
        }
    }

    pub fn has_failed(&self) -> bool {
        matches!(self, Self::Failed)
    }

    /// Why a value taken from here would be missing.
    fn gap(&self) -> MissingReason {
        if self.has_failed() {
            ReadFailed
        } else {
            NotCollected
        }
    }
}

/// Everything the document is made from.
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    pub price: Loaded<stored::Price>,
    /// Oldest first.
    pub bars: Loaded<Vec<Bar>>,
    pub economy: Loaded<stored::Macro>,
    pub onchain: Loaded<stored::Onchain>,
    /// Oldest first.
    pub etf_sessions: Loaded<Vec<EtfSession>>,
    pub funding: Loaded<stored::Funding>,
    pub options: Loaded<stored::Options>,
    /// Newest first.
    pub headlines: Loaded<Vec<Headline>>,
    pub prediction: Loaded<stored::Prediction>,
}

/// The part that takes thousands of items to work out and changes slowly.
#[derive(Debug, Clone, Default)]
pub struct Background {
    pub economy: Loaded<Vec<MacroRow>>,
    pub onchain: Loaded<Vec<OnchainRow>>,
    pub funding: Loaded<Vec<FundingRow>>,
    pub predictions: Loaded<Vec<stored::PredictionTargets>>,
    pub fear_and_greed: Loaded<stored::FearAndGreed>,
}

/// A part that is either there in full or not at all.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Section<T> {
    Available(T),
    Unavailable { reason: MissingReason },
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(title = "Bitcoin snapshot")]
pub struct Snapshot {
    pub schema_version: u32,
    pub generated_at: String,
    pub price: Price,
    pub trend: Section<TrendScore>,
    pub confluence: Confluence,
    pub institutional: Institutional,
    #[serde(rename = "macro")]
    pub economy: Economy,
    pub onchain: Onchain,
    pub derivatives: Derivatives,
    pub technical: Technical,
    pub cycle: Cycle,
    pub news: News,
    pub prediction: Prediction,
    pub history: History,
    pub sources: Vec<SourceCredit>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Price {
    pub spot: Reading,
    pub change_24h: Reading,
    pub change_7d: Reading,
    pub change_30d: Reading,
    pub market_cap: Reading,
    pub volume_24h: Reading,
    pub high_1y: Reading,
    pub low_1y: Reading,
}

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
    pub hash_rate_ema_30d: Reading,
    pub hash_rate_ema_60d: Reading,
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

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Derivatives {
    pub funding_rate: Reading,
    pub funding_annualised: Reading,
    pub next_funding_at: Option<String>,
    pub implied_volatility_30d: Reading,
    pub skew_25d_1m: Reading,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Technical {
    pub sma_111d: Reading,
    pub ema_200d: Reading,
    pub sma_350d: Reading,
    /// Twice the 350-day average. Its verdict is the Pi Cycle Top.
    pub pi_cycle_level: Reading,
    pub macd_line: Reading,
    pub macd_signal: Reading,
    pub macd_histogram: Reading,
    pub rsi_14d: Reading,
    pub volume_delta_24h: Reading,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Cycle {
    pub last_halving: String,
    pub last_halving_block: u64,
    pub days_since_halving: i64,
    /// Estimated at ten minutes a block.
    pub next_halving: String,
    pub next_halving_block: u64,
    pub days_to_halving: i64,
    pub progress_pct: f64,
    /// Above the lowest daily close of the last 365 days.
    pub rise_from_low: Reading,
    /// Null once the list of meetings runs out.
    pub next_fomc: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct News {
    pub fear_and_greed: Reading,
    /// Null below eight classified headlines: too few to mean anything.
    pub bias: Option<Verdict>,
    pub classified: usize,
    pub headlines: Vec<Article>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Article {
    pub title: String,
    pub url: String,
    pub publisher: String,
    /// Where it was found. Null when it was the outlet itself.
    pub source: Option<SourceId>,
    pub published_at: String,
    /// Null when the headline has not been classified.
    pub sentiment: Option<Verdict>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Prediction {
    pub latest: Section<Forecast>,
    pub record: Section<Record>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Record {
    pub horizons: Vec<HorizonRecord>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Forecast {
    pub made_at: String,
    /// Instant of the data the model was given.
    pub data_from: String,
    pub price_then_usd: Option<f64>,
    pub direction: Verdict,
    pub stated_confidence_pct: f64,
    pub targets: Vec<Target>,
    /// Written by the model, in English.
    pub cited: Vec<String>,
    /// Written by the model, in English.
    pub risks: Vec<String>,
    /// The price has already left the 7-day range.
    pub is_overtaken: bool,
    /// The confluence points the other way.
    pub contradicts_confluence: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Target {
    pub days: u32,
    pub target_usd: f64,
    pub low_usd: f64,
    pub high_usd: f64,
    pub direction: Verdict,
}

impl From<Direction> for Verdict {
    fn from(direction: Direction) -> Self {
        match direction {
            Direction::Bullish => Self::Bullish,
            Direction::Bearish => Self::Bearish,
            Direction::Neutral => Self::Neutral,
        }
    }
}

const BARS_IN_A_YEAR: usize = 365;
const PRICE_HISTORY_DAYS: usize = 366;
const HORIZONS_DAYS: [u32; 3] = [7, 30, 90];

pub fn build(inputs: &Inputs, background: &Background, now: Timestamp) -> Snapshot {
    let confluence = confluence(inputs);
    Snapshot {
        schema_version: SCHEMA_VERSION,
        generated_at: now.round(TimeUnit::Second).unwrap_or(now).to_string(),
        price: price(inputs),
        trend: trend(inputs),
        institutional: institutional(&inputs.etf_sessions, now),
        economy: economy(&inputs.economy),
        onchain: onchain(&inputs.onchain),
        derivatives: derivatives(inputs),
        technical: technical(inputs),
        cycle: cycle(inputs, now),
        news: news(&inputs.headlines, &background.fear_and_greed),
        prediction: Prediction {
            latest: forecast(inputs, confluence.direction),
            record: record(background, &inputs.bars),
        },
        history: history(inputs, background),
        sources: SourceId::ALL.map(SourceId::credit).into(),
        confluence,
    }
}

fn last_year(bars: &Loaded<Vec<Bar>>) -> &[Bar] {
    let bars = bars.get().map_or(&[][..], Vec::as_slice);
    &bars[bars.len().saturating_sub(BARS_IN_A_YEAR)..]
}

fn price(inputs: &Inputs) -> Price {
    let item = inputs.price.get();
    let origin = Origin {
        observed_at: item.map(|item| item.timestamp.as_str()),
        source: SourceId::Coingecko,
        missing: inputs.price.gap(),
    };
    let plain = |of: fn(&stored::Price) -> f64, unit| origin.plain(item.map(of), unit);

    let year = last_year(&inputs.bars);
    let bars = Origin {
        observed_at: year.last().map(|bar| bar.date.as_str()),
        source: SourceId::Binance,
        missing: inputs.bars.gap(),
    };
    Price {
        spot: plain(|item| item.price_usd, Unit::Usd),
        change_24h: plain(|item| item.price_change_24h_pct, Unit::Percent),
        change_7d: plain(|item| item.price_change_7d_pct, Unit::Percent),
        change_30d: plain(|item| item.price_change_30d_pct, Unit::Percent),
        market_cap: plain(|item| item.market_cap_usd, Unit::Usd),
        volume_24h: plain(|item| item.volume_24h_usd, Unit::Usd),
        high_1y: bars.plain(year.iter().map(|bar| bar.high).reduce(f64::max), Unit::Usd),
        low_1y: bars.plain(year.iter().map(|bar| bar.low).reduce(f64::min), Unit::Usd),
    }
}

fn trend(inputs: &Inputs) -> Section<TrendScore> {
    let latest_session = inputs.etf_sessions.get().and_then(|rows| rows.last());
    let (Some(price), Some(economy), Some(session), Some(onchain)) = (
        inputs.price.get(),
        inputs.economy.get(),
        latest_session,
        inputs.onchain.get(),
    ) else {
        let has_failed = inputs.price.has_failed()
            || inputs.economy.has_failed()
            || inputs.etf_sessions.has_failed()
            || inputs.onchain.has_failed();
        return Section::Unavailable {
            reason: if has_failed { ReadFailed } else { NotCollected },
        };
    };
    Section::Available(trend::compute(&trend::Inputs {
        change_7d_pct: price.price_change_7d_pct,
        change_30d_pct: price.price_change_30d_pct,
        etf_flow_btc: session.has_flow().then_some(session.total_net_flow_btc),
        fed_liquidity_change_bil: economy
            .fed_net_liquidity
            .as_ref()
            .and_then(|liquidity| liquidity.change_7d_bil),
        exchange_netflow_btc: onchain.exchange_netflow_24h_btc,
        liquidations_usd: session.liquidations_total_24h_usd,
        volume_delta_btc: price.cvd_24h_btc,
        stablecoin_supply_ratio: onchain.ssr,
    }))
}

fn etf_week(sessions: &Loaded<Vec<EtfSession>>) -> Reading {
    let rows = sessions.get().map_or(&[][..], Vec::as_slice);
    let (newest, sum) = week_flow(rows).unzip();
    Origin {
        observed_at: newest,
        source: rows
            .last()
            .map_or(SourceId::Cryptoetf, EtfSession::flow_source),
        missing: if rows.is_empty() {
            sessions.gap()
        } else {
            SourceUnavailable
        },
    }
    .judged(sum, Unit::Btc, sum.map(rules::etf_flow))
}

fn confluence(inputs: &Inputs) -> Confluence {
    let economy = economy(&inputs.economy);
    let onchain = onchain(&inputs.onchain);
    confluence::compute([
        (SignalId::EtfFlow7d, etf_week(&inputs.etf_sessions)),
        (SignalId::Dollar1d, economy.dollar_index_change_1d),
        (SignalId::Mvrv, onchain.mvrv),
        (SignalId::ExchangeNetflow7d, onchain.exchange_netflow_7d),
        (
            SignalId::FedLiquidity7d,
            economy.net_liquidity_change_7d_pct,
        ),
        (SignalId::M2Yoy, economy.m2_yoy),
        (SignalId::FundingRate, derivatives(inputs).funding_rate),
    ])
}

/// A balance, or a total, with an estimate in it does not pass for a measured one.
fn holding(origin: Origin<'_>, value: Option<f64>, unit: Unit, estimated: bool) -> Reading {
    if estimated {
        origin.proxy(value, unit, StandsInFor::ReportedHoldings)
    } else {
        origin.plain(value, unit)
    }
}

fn institutional(sessions: &Loaded<Vec<EtfSession>>, now: Timestamp) -> Institutional {
    /// Smaller gaps are rounding in the source's own total.
    const UNLISTED_FLOW_USD: f64 = 1_000_000.0;

    let item = sessions.get().and_then(|rows| rows.last());
    let session = item.map(|item| item.date.as_str());
    let flows = Origin {
        observed_at: session,
        source: item.map_or(SourceId::Cryptoetf, EtfSession::flow_source),
        missing: match item {
            Some(item) if !item.has_flow() => SourceUnavailable,
            _ => sessions.gap(),
        },
    };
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
                source: SourceId::from_holdings_label(&fund.source),
                missing: NotCollected,
            };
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
        source: SourceId::BtcIntel,
        missing: sessions.gap(),
    };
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
    };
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

fn economy(table: &Loaded<stored::Macro>) -> Economy {
    let item = table.get();
    let origin = |observed_at, source| Origin {
        observed_at,
        source,
        missing: match item {
            Some(_) => SourceUnavailable,
            None => table.gap(),
        },
    };

    let fed = item.and_then(|item| item.fed_funds.as_ref());
    let fed_origin = origin(fed.map(|fed| fed.date.as_str()), SourceId::NewYorkFed);
    let m2 = item.map(|item| &item.m2);
    let m2_origin = origin(m2.map(|m2| m2.date.as_str()), SourceId::FederalReserve);
    let m2_yoy = m2.map(|m2| m2.yoy_change_pct);
    let liquidity = item.and_then(|item| item.fed_net_liquidity.as_ref());
    let liquidity_origin = origin(
        liquidity.map(|liquidity| liquidity.as_of_date.as_str()),
        SourceId::FederalReserve,
    );
    let liquidity_pct = liquidity.and_then(|liquidity| liquidity.change_7d_pct);
    let liquidity_verdict = liquidity_pct.map(rules::fed_liquidity);
    let dollar = item.and_then(|item| item.dollar_index.as_ref());
    let dollar_origin = origin(
        dollar.map(|dollar| dollar.date.as_str()),
        SourceId::BtcIntel,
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
        )
        .plain(gold.map(|gold| gold.price_usd_oz), Unit::UsdPerOunce),
        ten_year_yield: origin(ten_year.map(|bond| bond.date.as_str()), SourceId::Treasury).judged(
            ten_year_pct,
            Unit::Percent,
            ten_year_pct.map(rules::ten_year_yield),
        ),
        cpi_yoy: origin(cpi.map(|cpi| cpi.date.as_str()), SourceId::Bls).judged(
            cpi_yoy,
            Unit::Percent,
            cpi_yoy.map(rules::inflation),
        ),
        dollar_btc_correlation: origin(
            item.map(|item| item.snapshot_at.as_str()),
            SourceId::BtcIntel,
        )
        .judged(
            correlation,
            Unit::Ratio,
            correlation.map(rules::dollar_correlation),
        ),
    }
}

fn onchain(table: &Loaded<stored::Onchain>) -> Onchain {
    let item = table.get();
    let taken_at = item.map(|item| item.timestamp.as_str());
    let origin = |source| Origin {
        observed_at: taken_at,
        source,
        missing: table.gap(),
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
    };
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
    let hash_fast = pick(|item| item.hash_ribbon_ema_30);
    let hash_slow = pick(|item| item.hash_ribbon_ema_60);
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
        exchange_netflow_1d: flows.judged(flow_1d, Unit::Btc, flow_1d.map(rules::exchange_netflow)),
        exchange_netflow_7d: flows.judged(flow_7d, Unit::Btc, flow_7d.map(rules::exchange_netflow)),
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
        hash_rate_ema_30d: mempool.judged(hash_fast, Unit::ExahashPerSecond, ribbon),
        hash_rate_ema_60d: mempool.plain(hash_slow, Unit::ExahashPerSecond),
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

fn derivatives(inputs: &Inputs) -> Derivatives {
    let funding = inputs.funding.get();
    let binance = Origin {
        observed_at: funding.map(|item| item.timestamp.as_str()),
        source: SourceId::Binance,
        missing: inputs.funding.gap(),
    };
    let rate = funding.map(|item| item.funding_rate_pct);
    let annualised = funding.map(|item| item.annualized_rate_pct);

    let options = inputs.options.get();
    let chain = Origin {
        observed_at: options.map(|item| item.timestamp.as_str()),
        source: options.map_or(SourceId::Binance, stored::Options::source),
        missing: inputs.options.gap(),
    };
    let volatility = options.and_then(|item| item.implied_volatility_30d);
    let skew = options.and_then(|item| item.skew_25d_1m_pct);

    Derivatives {
        funding_rate: binance.judged(rate, Unit::Percent, rate.map(rules::funding_rate)),
        funding_annualised: binance.judged(
            annualised,
            Unit::Percent,
            annualised.map(rules::funding_annualised),
        ),
        next_funding_at: funding.map(|item| item.next_funding_at.clone()),
        implied_volatility_30d: chain.judged(
            volatility,
            Unit::Index,
            volatility.map(rules::implied_volatility),
        ),
        skew_25d_1m: chain.judged(skew, Unit::Percent, skew.map(rules::skew)),
    }
}

fn technical(inputs: &Inputs) -> Technical {
    let bars = inputs.bars.get().map_or(&[][..], Vec::as_slice);
    let closes: Vec<f64> = bars.iter().map(|bar| bar.close).collect();
    let origin = Origin {
        observed_at: bars.last().map(|bar| bar.date.as_str()),
        source: SourceId::Binance,
        missing: if bars.is_empty() {
            inputs.bars.gap()
        } else {
            InsufficientHistory
        },
    };
    let spot = inputs.price.get().map(|item| item.price_usd);
    let average = |value: Option<f64>| {
        let verdict = spot
            .zip(value)
            .map(|(spot, value)| rules::above_average(spot, value));
        origin.judged(value, Unit::Usd, verdict)
    };

    let sma_111 = indicators::sma(&closes, 111);
    let sma_350 = indicators::sma(&closes, 350);
    let macd = indicators::macd(&closes);
    let line = macd.as_ref().map(|macd| macd.line);
    let histogram = macd.as_ref().map(|macd| macd.histogram);
    let rsi = indicators::rsi(&closes, 14);
    let delta = inputs.price.get().and_then(|item| item.cvd_24h_btc);

    Technical {
        sma_111d: average(sma_111),
        ema_200d: average(indicators::ema(&closes, 200)),
        sma_350d: average(sma_350),
        pi_cycle_level: origin.judged(
            sma_350.map(|average| average * 2.0),
            Unit::Usd,
            sma_111
                .zip(sma_350)
                .map(|(short, long)| rules::pi_cycle_top(short, long)),
        ),
        macd_line: origin.judged(line, Unit::Usd, line.map(rules::macd)),
        macd_signal: origin.plain(macd.as_ref().map(|macd| macd.signal), Unit::Usd),
        macd_histogram: origin.judged(histogram, Unit::Usd, histogram.map(rules::macd)),
        rsi_14d: origin.judged(rsi, Unit::Score, rsi.map(rules::rsi)),
        volume_delta_24h: Origin {
            observed_at: inputs.price.get().map(|item| item.timestamp.as_str()),
            source: SourceId::Binance,
            missing: inputs.price.gap(),
        }
        .judged(delta, Unit::Btc, delta.map(rules::volume_delta)),
    }
}

fn cycle(inputs: &Inputs, now: Timestamp) -> Cycle {
    let today = utc_day(now);
    let height = inputs.onchain.get().and_then(|item| item.block_height);
    let next = calendar::next_halving(height, now);
    let days_since = days_between(calendar::LAST_HALVING, today);
    let days_to = (next.duration_since(now).as_hours() / 24).max(0);

    let year = last_year(&inputs.bars);
    let spot = inputs.price.get().map(|item| item.price_usd);
    let current = spot.or(year.last().map(|bar| bar.close));
    // The live price counts as a candidate low, or a new low would read as a
    // negative rise.
    let low = year
        .iter()
        .map(|bar| bar.close)
        .chain(spot)
        .reduce(f64::min);
    let rise = current
        .zip(low)
        .filter(|_| !year.is_empty())
        .map(|(current, low)| (current - low) / low * 100.0);

    Cycle {
        last_halving: calendar::LAST_HALVING.to_string(),
        last_halving_block: calendar::LAST_HALVING_BLOCK,
        days_since_halving: days_since,
        next_halving: utc_day(next).to_string(),
        next_halving_block: calendar::NEXT_HALVING_BLOCK,
        days_to_halving: days_to,
        progress_pct: days_since as f64 / (days_since + days_to) as f64 * 100.0,
        rise_from_low: Origin {
            observed_at: inputs
                .price
                .get()
                .map(|item| item.timestamp.as_str())
                .or(year.last().map(|bar| bar.date.as_str())),
            source: SourceId::BtcIntel,
            missing: inputs.bars.gap(),
        }
        .plain(rise, Unit::Percent),
        next_fomc: calendar::next_fomc(today).map(str::to_owned),
    }
}

fn news(headlines: &Loaded<Vec<Headline>>, fear: &Loaded<stored::FearAndGreed>) -> News {
    const SAMPLE: usize = 10;
    const SHOWN: usize = 5;
    const CLASSIFIED_NEEDED: usize = 8;
    const MAJORITY: f64 = 0.6;

    let items = headlines.get().map_or(&[][..], Vec::as_slice);
    let sample = &items[..items.len().min(SAMPLE)];
    let sentiment = |item: &Headline| {
        item.classification
            .as_ref()
            .map(|classification| Verdict::from(classification.sentiment))
    };
    let votes: Vec<Verdict> = sample.iter().filter_map(sentiment).collect();
    let share =
        |side| votes.iter().filter(|vote| **vote == side).count() as f64 / votes.len() as f64;
    let bias = (votes.len() >= CLASSIFIED_NEEDED).then(|| {
        if share(Verdict::Bullish) >= MAJORITY {
            Verdict::Bullish
        } else if share(Verdict::Bearish) >= MAJORITY {
            Verdict::Bearish
        } else {
            Verdict::Neutral
        }
    });

    let index = fear.get().map(|fear| fear.value);
    News {
        fear_and_greed: Origin {
            observed_at: fear.get().map(|fear| fear.observed_on.as_str()),
            source: SourceId::AlternativeMe,
            missing: SourceUnavailable,
        }
        .judged(index, Unit::Score, index.map(rules::fear_and_greed)),
        bias,
        classified: votes.len(),
        headlines: sample
            .iter()
            .take(SHOWN)
            .map(|item| Article {
                title: item.title.clone(),
                url: item.source_url.clone(),
                publisher: item.source_name.clone(),
                source: outlets()
                    .contains(&item.source_name.as_str())
                    .then_some(SourceId::Gdelt),
                published_at: item.published_at.clone(),
                sentiment: sentiment(item),
            })
            .collect(),
    }
}

fn forecast(inputs: &Inputs, confluence: Verdict) -> Section<Forecast> {
    let first = |item: &stored::Prediction| item.price_targets.first().cloned();
    let Some((item, first)) = inputs
        .prediction
        .get()
        .and_then(|item| Some((item, first(item)?)))
    else {
        return Section::Unavailable {
            reason: inputs.prediction.gap(),
        };
    };
    let direction = Verdict::from(first.direction);
    let spot = inputs.price.get().map(|item| item.price_usd);
    let week = item
        .price_targets
        .iter()
        .find(|target| target.timeframe_days == 7);
    Section::Available(Forecast {
        made_at: item.created_at.clone(),
        data_from: item.data_snapshot_at.clone(),
        price_then_usd: item.baseline_price_usd,
        direction,
        stated_confidence_pct: first.confidence * 100.0,
        targets: item
            .price_targets
            .iter()
            .map(|target| Target {
                days: target.timeframe_days,
                target_usd: target.target_price_usd,
                low_usd: target.low_bound_usd,
                high_usd: target.high_bound_usd,
                direction: target.direction.into(),
            })
            .collect(),
        cited: item.key_signals.clone(),
        risks: item.risks.clone(),
        is_overtaken: week.zip(spot).is_some_and(|(week, spot)| {
            !(week.low_bound_usd..=week.high_bound_usd).contains(&spot)
        }),
        contradicts_confluence: matches!(
            (direction, confluence),
            (Verdict::Bullish, Verdict::Bearish) | (Verdict::Bearish, Verdict::Bullish)
        ),
    })
}

fn record(background: &Background, bars: &Loaded<Vec<Bar>>) -> Section<Record> {
    let (Some(predictions), Some(bars)) = (background.predictions.get(), bars.get()) else {
        return Section::Unavailable {
            reason: if bars.has_failed() {
                ReadFailed
            } else {
                background.predictions.gap()
            },
        };
    };
    let closes: Vec<(String, f64)> = bars
        .iter()
        .map(|bar| (bar.date.clone(), bar.close))
        .collect();
    Section::Available(Record {
        horizons: HORIZONS_DAYS
            .map(|days| outcomes::record(predictions, &closes, days))
            .into(),
    })
}

fn history(inputs: &Inputs, background: &Background) -> History {
    /// An empty table is an empty series; only a failed read is null.
    fn series<T>(
        rows: &Loaded<Vec<T>>,
        condense: impl Fn(&[T]) -> history::Series,
    ) -> Option<history::Series> {
        (!rows.has_failed()).then(|| rows.get().map(|rows| condense(rows)).unwrap_or_default())
    }
    History {
        price: series(&inputs.bars, |bars| {
            history::price(bars, PRICE_HISTORY_DAYS)
        }),
        etf_flow: series(&inputs.etf_sessions, history::etf_flow),
        dollar_index: (!inputs.economy.has_failed()).then(|| {
            let index = inputs
                .economy
                .get()
                .and_then(|item| item.dollar_index.as_ref());
            index.map(history::dollar_index).unwrap_or_default()
        }),
        mvrv: series(&background.onchain, history::mvrv),
        exchange_netflow: series(&background.onchain, history::exchange_netflow),
        fed_liquidity: series(&background.economy, history::fed_liquidity),
        m2_yoy: series(&background.economy, history::m2_yoy),
        funding_rate: series(&background.funding, history::funding_rate),
    }
}

/// Newest first by instant: publishers do not agree on how to write a date.
pub fn newest_first(headlines: &mut [Headline]) {
    headlines.sort_by_key(|item| std::cmp::Reverse(parse_instant(&item.published_at)));
}
