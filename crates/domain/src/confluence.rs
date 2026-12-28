//! Seven weighted signals reduced to one direction.

use schemars::JsonSchema;
use serde::Serialize;

use crate::reading::{Reading, Verdict};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
pub enum SignalId {
    #[serde(rename = "etf_flow_7d")]
    EtfFlow7d,
    #[serde(rename = "dollar_1d")]
    Dollar1d,
    #[serde(rename = "mvrv")]
    Mvrv,
    #[serde(rename = "exchange_netflow_7d")]
    ExchangeNetflow7d,
    #[serde(rename = "fed_liquidity_7d")]
    FedLiquidity7d,
    #[serde(rename = "m2_yoy")]
    M2Yoy,
    #[serde(rename = "funding_rate")]
    FundingRate,
}

impl SignalId {
    /// Whole points, not fractions: 0.20 + 0.10 and 0.15 + 0.15 differ in
    /// floating point, and that put equal scores on either side of the cut-off.
    const fn weight_pct(self) -> i32 {
        match self {
            Self::EtfFlow7d => 25,
            Self::Dollar1d => 20,
            Self::Mvrv | Self::ExchangeNetflow7d => 15,
            Self::FedLiquidity7d | Self::M2Yoy => 10,
            Self::FundingRate => 5,
        }
    }
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Signal {
    pub id: SignalId,
    pub weight_pct: i32,
    #[serde(flatten)]
    pub reading: Reading,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Confluence {
    /// Null when the signals with data hold less than half of the weight.
    pub direction: Option<Verdict>,
    /// Weighted score without its sign, out of 100.
    pub conviction_pct: f64,
    /// At least four signals on the side of the verdict.
    pub is_high: bool,
    /// Signals on the side of the verdict.
    pub agreeing: usize,
    /// Signals that had data.
    pub informed: usize,
    pub total: usize,
    pub signals: Vec<Signal>,
}

const HIGH_CONFLUENCE_VOTES: usize = 4;
/// Below it one signal would speak for all.
const WEIGHT_NEEDED_PCT: i32 = 50;

pub fn compute(readings: [(SignalId, Reading); 7]) -> Confluence {
    let signals: Vec<Signal> = readings
        .into_iter()
        .map(|(id, reading)| Signal {
            id,
            weight_pct: id.weight_pct(),
            reading,
        })
        .collect();

    // Only signals with data vote, and the weights are taken over those.
    let votes: Vec<(i32, Verdict)> = signals
        .iter()
        .filter_map(|signal| Some((signal.weight_pct, signal.reading.verdict()?)))
        .collect();
    let informed_weight: i32 = votes.iter().map(|(weight, _)| weight).sum();
    let score: i32 = votes
        .iter()
        .map(|(weight, verdict)| match verdict {
            Verdict::Bullish => *weight,
            Verdict::Bearish => -weight,
            Verdict::Neutral => 0,
        })
        .sum();

    // Beyond 3/10 of the informed weight, written without the division.
    let direction = if informed_weight < WEIGHT_NEEDED_PCT {
        None
    } else if score * 10 > informed_weight * 3 {
        Some(Verdict::Bullish)
    } else if score * 10 < -informed_weight * 3 {
        Some(Verdict::Bearish)
    } else {
        Some(Verdict::Neutral)
    };
    let agreeing = votes
        .iter()
        .filter(|(_, verdict)| Some(*verdict) == direction)
        .count();
    let conviction_pct = if direction.is_none() {
        0.0
    } else {
        f64::from(score.abs()) / f64::from(informed_weight) * 100.0
    };

    Confluence {
        direction,
        conviction_pct,
        is_high: matches!(direction, Some(Verdict::Bullish | Verdict::Bearish))
            && agreeing >= HIGH_CONFLUENCE_VOTES,
        agreeing,
        informed: votes.len(),
        total: signals.len(),
        signals,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::{MissingReason, Origin, Unit};
    use crate::source::SourceId;

    const IDS: [SignalId; 7] = [
        SignalId::EtfFlow7d,
        SignalId::Dollar1d,
        SignalId::Mvrv,
        SignalId::ExchangeNetflow7d,
        SignalId::FedLiquidity7d,
        SignalId::M2Yoy,
        SignalId::FundingRate,
    ];

    /// `+` bullish, `-` bearish, `0` neutral, `.` no data, in the order of `IDS`.
    fn score(votes: &str) -> Confluence {
        let mut votes = votes.chars();
        compute(IDS.map(|id| {
            let verdict = match votes.next() {
                Some('+') => Some(Verdict::Bullish),
                Some('-') => Some(Verdict::Bearish),
                Some('0') => Some(Verdict::Neutral),
                _ => None,
            };
            let origin = Origin {
                observed_at: Some("2026-12-22"),
                source: SourceId::Derived,
                missing: MissingReason::NotCollected,
            };
            (
                id,
                origin.judged(verdict.map(|_| 1.0), Unit::Ratio, verdict),
            )
        }))
    }

    #[test]
    fn weights_add_up_to_a_hundred() {
        assert_eq!(IDS.iter().map(|id| id.weight_pct()).sum::<i32>(), 100);
    }

    #[test]
    fn missing_signals_leave_the_scale() {
        let result = score("++0....");
        assert_eq!(result.direction, Some(Verdict::Bullish));
        assert_eq!(result.conviction_pct, 75.0);
        assert_eq!((result.informed, result.total), (3, 7));
    }

    #[test]
    fn exactly_thirty_per_cent_is_neutral() {
        assert_eq!(score("0+00+00").direction, Some(Verdict::Neutral));
        assert_eq!(score("0+00+00").agreeing, 5);
        assert_eq!(score("00++000").direction, Some(Verdict::Neutral));
        assert_eq!(score("+00000+").direction, Some(Verdict::Neutral));
        assert_eq!(score("+000+00").direction, Some(Verdict::Bullish));
        assert_eq!(score("-000-00").direction, Some(Verdict::Bearish));
    }

    #[test]
    fn high_confluence_needs_four_votes_on_the_winning_side() {
        assert!(score("++++000").is_high);
        assert!(!score("+++0000").is_high);
        assert!(!score("--++++0").is_high);
    }

    #[test]
    fn less_than_half_of_the_weight_gives_no_verdict() {
        for votes in [".......", "+......", "-.....0", "++....."] {
            let result = score(votes);
            assert_eq!(result.direction, None, "{votes}");
            assert_eq!((result.conviction_pct, result.is_high), (0.0, false));
        }
        assert_eq!(score("+....++").informed, 3);
        assert_eq!(score("+-...0.").direction, Some(Verdict::Neutral));
    }
}
