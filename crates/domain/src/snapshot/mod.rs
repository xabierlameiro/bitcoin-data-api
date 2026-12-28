//! The document the website reads, and how it is put together.

mod economy;
mod inputs;
mod institutional;
mod market;
mod onchain;
mod outlook;

use std::collections::HashSet;

use jiff::{Timestamp, Unit as TimeUnit};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::calendar::parse_instant;
use crate::confluence::{Confluence, SignalId};
use crate::history::History;
use crate::reading::MissingReason::NotCollected;
use crate::reading::{MissingReason, Verdict};
use crate::source::{SourceCredit, SourceId};
use crate::stored::{Direction, Headline};
use crate::trend::TrendScore;
use crate::{confluence, history, trend};

pub use economy::Economy;
pub use inputs::{Background, Inputs, Loaded};
pub use institutional::{Fund, Institutional};
pub use market::{Cycle, Derivatives, Price, Technical};
pub use onchain::Onchain;
pub use outlook::{Article, Forecast, News, Prediction, Record, Target};

pub const SCHEMA_VERSION: u32 = 1;

/// A part that is either there in full or not at all.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
#[schemars(rename = "{T}Section")]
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

impl From<Direction> for Verdict {
    fn from(direction: Direction) -> Self {
        match direction {
            Direction::Bullish => Self::Bullish,
            Direction::Bearish => Self::Bearish,
            Direction::Neutral => Self::Neutral,
        }
    }
}

const PRICE_HISTORY_DAYS: usize = 366;

pub fn build(inputs: &Inputs, background: &Background, now: Timestamp) -> Snapshot {
    let price = market::price(inputs, now);
    let spot = price.spot.value();
    let etf_week = institutional::etf_week(&inputs.etf_sessions, now);
    let institutional = institutional::institutional(&inputs.etf_sessions, now);
    let economy = economy::economy(&inputs.economy, now);
    let onchain = onchain::onchain(&inputs.onchain, now);
    let derivatives = market::derivatives(inputs, now);
    let technical = market::technical(inputs, spot, now);
    let trend = trend(&trend::Inputs {
        change_7d_pct: &price.change_7d,
        change_30d_pct: &price.change_30d,
        etf_flow_7d_btc: &etf_week,
        fed_liquidity_change_bil: &economy.net_liquidity_change_7d,
        exchange_netflow_btc: &onchain.exchange_netflow_1d,
        liquidations_usd: &institutional.liquidations_total,
        volume_delta_btc: &technical.volume_delta_24h,
        stablecoin_supply_ratio: &onchain.stablecoin_supply_ratio,
    });
    let confluence = confluence::compute([
        (SignalId::EtfFlow7d, etf_week),
        (SignalId::Dollar1d, economy.dollar_index_change_1d.clone()),
        (SignalId::Mvrv, onchain.mvrv.clone()),
        (
            SignalId::ExchangeNetflow7d,
            onchain.exchange_netflow_7d.clone(),
        ),
        (
            SignalId::FedLiquidity7d,
            economy.net_liquidity_change_7d_pct.clone(),
        ),
        (SignalId::M2Yoy, economy.m2_yoy.clone()),
        (SignalId::FundingRate, derivatives.funding_rate.clone()),
    ]);
    let mut document = Snapshot {
        schema_version: SCHEMA_VERSION,
        generated_at: now.round(TimeUnit::Second).unwrap_or(now).to_string(),
        trend,
        institutional,
        economy,
        onchain,
        derivatives,
        technical,
        cycle: market::cycle(inputs, &price.spot, now),
        news: outlook::news(&inputs.headlines, &background.fear_and_greed, now),
        prediction: Prediction {
            latest: outlook::forecast(inputs, spot, confluence.direction, now),
            record: outlook::record(background, &inputs.bars),
        },
        history: history(inputs, background),
        sources: Vec::new(),
        confluence,
        price,
    };
    document.sources = credits(&document);
    document
}

/// The sources of the figures in the document, there or missing.
fn credits(document: &Snapshot) -> Vec<SourceCredit> {
    fn named(part: &Value, found: &mut HashSet<String>) {
        match part {
            Value::Object(fields) => {
                if let Some(source) = fields.get("source").and_then(Value::as_str) {
                    found.insert(source.to_owned());
                }
                fields.values().for_each(|field| named(field, found));
            }
            Value::Array(items) => items.iter().for_each(|item| named(item, found)),
            _ => {}
        }
    }
    let mut found = HashSet::new();
    if let Ok(document) = serde_json::to_value(document) {
        named(&document, &mut found);
    }
    // The rates and the weights that the dollar index is worked out from.
    let used = [SourceId::Ecb, SourceId::FederalReserve];
    SourceId::ALL
        .into_iter()
        .filter(|source| used.contains(source) || found.contains(&source.name()))
        .map(SourceId::credit)
        .collect()
}

fn trend(inputs: &trend::Inputs<'_>) -> Section<TrendScore> {
    trend::compute(inputs).map_or_else(
        || Section::Unavailable {
            reason: inputs.first_gap().unwrap_or(NotCollected),
        },
        Section::Available,
    )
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
