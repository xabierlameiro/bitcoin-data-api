//! Figures worked out from the network's own history. `None` means there is not
//! enough of it, or that the result cannot be true.

use crate::indicators::{round2, sma};
use crate::reading::Verdict;

/// Blocks in a day at the ten-minute target.
const BLOCKS_PER_DAY: f64 = 144.0;
const SATS_PER_BITCOIN: f64 = 100_000_000.0;
/// About three points a day are published. Fewer than this do not stand for a
/// year.
const YEAR_OF_REWARDS: usize = 300;
/// The multiple has stayed between 0.3 and 10 for all of Bitcoin's history.
/// Outside this range the input is broken: it once read 293.
const PLAUSIBLE_PUELL: std::ops::RangeInclusive<f64> = 0.05..=20.0;
const DEVIATION_DAYS: usize = 30;

pub struct HashRibbon {
    pub sma_30: f64,
    pub sma_60: f64,
    /// Bearish while miners switch off faster than the slow average follows.
    pub signal: Verdict,
}

/// Daily hash rate, oldest first. Simple averages, as Charles Edwards defined it.
pub fn hash_ribbon(hash_rates: &[f64]) -> Option<HashRibbon> {
    let sma_30 = sma(hash_rates, 30)?;
    let sma_60 = sma(hash_rates, 60)?;
    let signal = if sma_30 > sma_60 {
        Verdict::Bullish
    } else if sma_30 < sma_60 {
        Verdict::Bearish
    } else {
        Verdict::Neutral
    };
    Some(HashRibbon {
        sma_30,
        sma_60,
        signal,
    })
}

/// Mean reward per block over a few hours, and the price at the time.
pub struct RewardPoint {
    pub sats: f64,
    pub price_usd: f64,
}

/// Miner revenue, fees included, of the last day over the year's daily average. Each point is
/// valued at its own price: at today's, the price would cancel out and the
/// result would always be near 1.
pub fn puell_multiple(day_sats: f64, price_usd: f64, year: &[RewardPoint]) -> Option<f64> {
    if price_usd <= 0.0 || year.len() < YEAR_OF_REWARDS {
        return None;
    }
    let today = day_sats / SATS_PER_BITCOIN * price_usd;
    let per_block = year
        .iter()
        .map(|point| point.sats / SATS_PER_BITCOIN * point.price_usd)
        .sum::<f64>()
        / year.len() as f64;
    let multiple = today / (per_block * BLOCKS_PER_DAY);
    PLAUSIBLE_PUELL
        .contains(&multiple)
        .then(|| round2(multiple))
}

/// Standard deviations between the last value and the mean of them all.
pub fn deviation(values: &[f64]) -> Option<f64> {
    if values.len() < DEVIATION_DAYS {
        return None;
    }
    let count = values.len() as f64;
    let mean = values.iter().sum::<f64>() / count;
    let variance = values
        .iter()
        .map(|value| (value - mean) * (value - mean))
        .sum::<f64>()
        / count;
    let spread = variance.sqrt();
    // A flat series has no scale to measure against.
    if spread < 1e-9 {
        return Some(0.0);
    }
    Some(round2((values.last()? - mean) / spread))
}

/// Mean of the newest `days` closes, which come oldest first.
pub fn mean_close(closes: &[f64], days: usize) -> Option<f64> {
    let start = closes.len().checked_sub(days)?;
    // Newest first: the last digit depends on the order.
    let total: f64 = closes[start..].iter().rev().sum();
    Some(round2(total / days as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn year(points: usize) -> Vec<RewardPoint> {
        (0..points)
            .map(|_| RewardPoint {
                sats: 312_500_000.0,
                price_usd: 80_000.0,
            })
            .collect()
    }

    #[test]
    fn the_ribbon_follows_the_hash_rate() {
        let rising: Vec<f64> = (0..365).map(f64::from).collect();
        let falling: Vec<f64> = rising.iter().rev().copied().collect();
        assert_eq!(hash_ribbon(&rising).unwrap().signal, Verdict::Bullish);
        assert_eq!(hash_ribbon(&falling).unwrap().signal, Verdict::Bearish);
        assert_eq!(hash_ribbon(&[5.0; 365]).unwrap().signal, Verdict::Neutral);
        assert!(hash_ribbon(&rising[..59]).is_none());
    }

    #[test]
    fn the_year_is_valued_at_its_own_prices() {
        let a_day = 312_500_000.0 * 144.0;
        assert_eq!(puell_multiple(a_day, 80_000.0, &year(1_100)), Some(1.0));
        assert_eq!(puell_multiple(a_day, 40_000.0, &year(1_100)), Some(0.5));
    }

    #[test]
    fn a_multiple_that_cannot_be_is_left_out() {
        let a_day = 312_500_000.0 * 144.0;
        assert!(puell_multiple(a_day * 365.0, 80_000.0, &year(1_100)).is_none());
        assert!(puell_multiple(a_day, 80_000.0, &year(299)).is_none());
        assert!(puell_multiple(a_day, 0.0, &year(1_100)).is_none());
    }

    #[test]
    fn deviation_needs_a_month_and_some_spread() {
        let mut values = [1.0, 2.0].repeat(15);
        assert_eq!(deviation(&values), Some(1.0));
        values.pop();
        assert!(deviation(&values).is_none());
        assert_eq!(deviation(&[1.5; 30]), Some(0.0));
    }

    #[test]
    fn the_mean_takes_the_newest_closes() {
        let closes = [900.0, 1.0, 2.0];
        assert_eq!(mean_close(&closes, 2), Some(1.5));
        assert!(mean_close(&closes, 4).is_none());
    }
}
