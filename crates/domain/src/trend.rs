//! Trend score: six components out of 100, weighted.
//!
//! Weights are whole points: with fractions, an exact half can come out one point
//! lower (59.4999 for 59.5).

use schemars::JsonSchema;
use serde::Serialize;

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

pub struct Inputs {
    pub change_7d_pct: f64,
    pub change_30d_pct: f64,
    pub etf_flow_btc: Option<f64>,
    pub fed_liquidity_change_bil: Option<f64>,
    pub exchange_netflow_btc: Option<f64>,
    pub liquidations_usd: Option<f64>,
    pub volume_delta_btc: Option<f64>,
    pub stablecoin_supply_ratio: Option<f64>,
}

/// Position of `value` between `from` (0) and `to` (100). `from` may be the
/// larger of the two, for figures that are better when lower.
fn scale(value: f64, from: f64, to: f64) -> f64 {
    ((value - from) / (to - from) * 100.0)
        .clamp(0.0, 100.0)
        .round()
}

pub fn compute(inputs: &Inputs) -> TrendScore {
    let momentum = [inputs.change_7d_pct, inputs.change_30d_pct]
        .map(|change| scale(change, -20.0, 20.0))
        .iter()
        .sum::<f64>()
        / 2.0;
    let leverage: Vec<f64> = [
        inputs.liquidations_usd.map(|usd| scale(usd, 1e9, 0.0)),
        inputs
            .volume_delta_btc
            .map(|btc| scale(btc, -5000.0, 5000.0)),
    ]
    .into_iter()
    .flatten()
    .collect();

    let components = [
        (ComponentId::PriceMomentum, 25.0, Some(momentum.round())),
        (
            ComponentId::EtfFlow,
            20.0,
            inputs.etf_flow_btc.map(|btc| scale(btc, -5000.0, 5000.0)),
        ),
        (
            ComponentId::FedLiquidity,
            20.0,
            inputs
                .fed_liquidity_change_bil
                .map(|bil| scale(bil, -500.0, 500.0)),
        ),
        (
            ComponentId::ExchangeSupply,
            15.0,
            inputs
                .exchange_netflow_btc
                .map(|btc| scale(btc, 5000.0, -5000.0)),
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
    let total: f64 = measured().map(|(score, weight)| score * weight).sum();
    let score = (total / weight).round();

    TrendScore {
        score,
        tier: tier(score),
        components: components.into(),
    }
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

    const FLAT: Inputs = Inputs {
        change_7d_pct: 0.0,
        change_30d_pct: 0.0,
        etf_flow_btc: None,
        fed_liquidity_change_bil: None,
        exchange_netflow_btc: None,
        liquidations_usd: None,
        volume_delta_btc: None,
        stablecoin_supply_ratio: None,
    };

    #[test]
    fn missing_components_do_not_pull_the_score_to_the_middle() {
        let result = compute(&Inputs {
            change_7d_pct: 20.0,
            change_30d_pct: 20.0,
            ..FLAT
        });
        assert_eq!((result.score, result.tier), (100.0, Tier::StrongBull));
    }

    #[test]
    fn outflows_from_exchanges_and_low_supply_ratio_score_high() {
        let result = compute(&Inputs {
            exchange_netflow_btc: Some(-5000.0),
            stablecoin_supply_ratio: Some(5.0),
            liquidations_usd: Some(0.0),
            ..FLAT
        });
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
