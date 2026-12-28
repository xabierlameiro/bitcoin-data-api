//! Trend score: six components out of 100, weighted.
//!
//! Weights are whole points: with fractions, an exact half can come out one point
//! lower (59.4999 for 59.5).

use schemars::JsonSchema;
use serde::Serialize;

use crate::reading::{MissingReason, Reading};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    StrongBull,
    Bull,
    Neutral,
    Bear,
    StrongBear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ComponentId {
    PriceMomentum,
    EtfFlow,
    FedLiquidity,
    ExchangeSupply,
    Leverage,
    StablecoinSupply,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Component {
    pub id: ComponentId,
    pub weight_pct: f64,
    /// Null when the component had no data. It then has no weight either.
    pub score: Option<f64>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct TrendScore {
    pub score: f64,
    pub tier: Tier,
    pub components: Vec<Component>,
}

#[derive(Clone, Copy)]
pub struct Inputs<'a> {
    pub change_7d_pct: &'a Reading,
    pub change_30d_pct: &'a Reading,
    pub etf_flow_7d_btc: &'a Reading,
    pub fed_liquidity_change_bil: &'a Reading,
    pub exchange_netflow_btc: &'a Reading,
    pub liquidations_usd: &'a Reading,
    pub volume_delta_btc: &'a Reading,
    pub stablecoin_supply_ratio: &'a Reading,
}

impl Inputs<'_> {
    /// Why the heaviest component without data has none.
    pub fn first_gap(&self) -> Option<MissingReason> {
        [
            self.change_7d_pct,
            self.change_30d_pct,
            self.etf_flow_7d_btc,
            self.fed_liquidity_change_bil,
            self.exchange_netflow_btc,
        ]
        .into_iter()
        .find_map(Reading::missing)
    }
}

/// Below it the score would be that of one or two components.
const WEIGHT_NEEDED_PCT: f64 = 50.0;
/// Three quarters of the weeks measured are inside it.
const WEEK_OF_FLOW_BTC: f64 = 20_000.0;
const WEEK_OF_LIQUIDITY_BIL: f64 = 200.0;
const DAY_OF_FLOW_BTC: f64 = 5_000.0;

/// Position of `value` between `from` (0) and `to` (100). `from` may be the
/// larger of the two, for figures that are better when lower.
fn scale(value: f64, from: f64, to: f64) -> f64 {
    ((value - from) / (to - from) * 100.0)
        .clamp(0.0, 100.0)
        .round()
}

/// None without the price, or with too little of the rest.
pub fn compute(inputs: &Inputs<'_>) -> Option<TrendScore> {
    let (week, month) = (
        inputs.change_7d_pct.value()?,
        inputs.change_30d_pct.value()?,
    );
    let momentum = [week, month]
        .map(|change| scale(change, -20.0, 20.0))
        .iter()
        .sum::<f64>()
        / 2.0;
    let leverage: Vec<f64> = [
        inputs
            .liquidations_usd
            .value()
            .map(|usd| scale(usd, 1e9, 0.0)),
        inputs
            .volume_delta_btc
            .value()
            .map(|btc| scale(btc, -DAY_OF_FLOW_BTC, DAY_OF_FLOW_BTC)),
    ]
    .into_iter()
    .flatten()
    .collect();

    let components = [
        (ComponentId::PriceMomentum, 25.0, Some(momentum.round())),
        (
            ComponentId::EtfFlow,
            20.0,
            inputs
                .etf_flow_7d_btc
                .value()
                .map(|btc| scale(btc, -WEEK_OF_FLOW_BTC, WEEK_OF_FLOW_BTC)),
        ),
        (
            ComponentId::FedLiquidity,
            20.0,
            inputs
                .fed_liquidity_change_bil
                .value()
                .map(|bil| scale(bil, -WEEK_OF_LIQUIDITY_BIL, WEEK_OF_LIQUIDITY_BIL)),
        ),
        (
            ComponentId::ExchangeSupply,
            15.0,
            inputs
                .exchange_netflow_btc
                .value()
                .map(|btc| scale(btc, DAY_OF_FLOW_BTC, -DAY_OF_FLOW_BTC)),
        ),
        (
            ComponentId::Leverage,
            10.0,
            (!leverage.is_empty())
                .then(|| (leverage.iter().sum::<f64>() / leverage.len() as f64).round()),
        ),
        (
            ComponentId::StablecoinSupply,
            10.0,
            inputs
                .stablecoin_supply_ratio
                .value()
                .map(|ratio| scale(ratio, 25.0, 5.0)),
        ),
    ]
    .map(|(id, weight_pct, score)| Component {
        id,
        weight_pct,
        score,
    });

    let measured = || {
        components
            .iter()
            .filter_map(|component| Some((component.score?, component.weight_pct)))
    };
    let weight: f64 = measured().map(|(_, weight)| weight).sum();
    if weight < WEIGHT_NEEDED_PCT {
        return None;
    }
    let total: f64 = measured().map(|(score, weight)| score * weight).sum();
    let score = (total / weight).round();

    Some(TrendScore {
        score,
        tier: tier(score),
        components: components.into(),
    })
}

fn tier(score: f64) -> Tier {
    match score {
        score if score >= 80.0 => Tier::StrongBull,
        score if score >= 60.0 => Tier::Bull,
        score if score >= 40.0 => Tier::Neutral,
        score if score >= 20.0 => Tier::Bear,
        _ => Tier::StrongBear,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(value: Option<f64>) -> Reading {
        crate::reading::Origin {
            observed_at: Some("2026-12-22"),
            source: crate::source::SourceId::Derived,
            missing: MissingReason::Stale,
        }
        .plain(value, crate::reading::Unit::Ratio)
    }

    /// In the order of the fields. The price changes 20% up, the top of its scale.
    fn score(figures: [Option<f64>; 6]) -> Option<TrendScore> {
        let up = reading(Some(20.0));
        let [etf, fed, exchange, liquidations, delta, supply] = figures.map(reading);
        compute(&Inputs {
            change_7d_pct: &up,
            change_30d_pct: &up,
            etf_flow_7d_btc: &etf,
            fed_liquidity_change_bil: &fed,
            exchange_netflow_btc: &exchange,
            liquidations_usd: &liquidations,
            volume_delta_btc: &delta,
            stablecoin_supply_ratio: &supply,
        })
    }

    #[test]
    fn missing_components_do_not_pull_the_score_to_the_middle() {
        let result = score([Some(20_000.0), None, None, None, None, Some(5.0)]).unwrap();
        assert_eq!((result.score, result.tier), (100.0, Tier::StrongBull));
    }

    #[test]
    fn half_of_the_weight_is_needed() {
        assert!(score([None; 6]).is_none());
        assert!(score([Some(1.0), None, None, None, None, None]).is_none());
        assert!(score([Some(1.0), None, None, None, Some(0.0), None]).is_some());
    }

    #[test]
    fn outflows_from_exchanges_and_low_supply_ratio_score_high() {
        let figures = [None, None, Some(-5_000.0), Some(0.0), None, Some(5.0)];
        let result = score(figures).unwrap();
        let scores: Vec<_> = result.components.iter().map(|c| c.score).collect();
        assert_eq!(scores[3..], [Some(100.0), Some(100.0), Some(100.0)]);
        assert_eq!(scores[1], None);
    }

    #[test]
    fn values_off_the_scale_are_clamped() {
        assert_eq!(scale(-9000.0, -5000.0, 5000.0), 0.0);
        assert_eq!(scale(2e9, 1e9, 0.0), 0.0);
    }
}
