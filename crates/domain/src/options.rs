//! What the option chain says about the next 30 days.

use jiff::Timestamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Call,
    Put,
}

/// A listed contract with an implied volatility.
#[derive(Debug, Clone, PartialEq)]
pub struct Contract {
    pub expiry: Timestamp,
    pub strike: f64,
    pub side: Side,
    /// Percent.
    pub volatility: f64,
    /// In dollars, for one bitcoin.
    pub price: f64,
}

const YEAR_DAYS: f64 = 365.0;
const MS_PER_DAY: f64 = 86_400_000.0;
const HORIZON_DAYS: f64 = 30.0;
/// Below this an expiry says more about the week than about the month.
const NEAREST_DAYS: f64 = 7.0;
/// The next expiry cannot be so far that the line to it means nothing.
const FURTHEST_DAYS: f64 = 100.0;
/// How far from 0.25 a contract can be and still stand for it.
const DELTA_TOLERANCE: f64 = 0.08;

/// The contracts of one expiry.
struct Slice<'a> {
    days: f64,
    contracts: Vec<&'a Contract>,
}

impl Slice<'_> {
    /// The price for that day, from the strike where a call and a put cost the
    /// most alike: one less the other is the forward less the strike.
    fn forward(&self) -> Option<f64> {
        let puts = || self.contracts.iter().filter(|c| c.side == Side::Put);
        self.contracts
            .iter()
            .filter(|contract| contract.side == Side::Call)
            .flat_map(|call| {
                puts()
                    .filter(|put| put.strike == call.strike)
                    .map(|put| (call.strike, call.price - put.price))
            })
            .min_by(|(_, a), (_, b)| a.abs().total_cmp(&b.abs()))
            .map(|(strike, gap)| strike + gap)
            .filter(|forward| *forward > 0.0)
    }

    fn volatility_at_strike(&self, strike: f64) -> f64 {
        let quoted: Vec<f64> = self
            .contracts
            .iter()
            .filter(|contract| contract.strike == strike)
            .map(|contract| contract.volatility)
            .collect();
        quoted.iter().sum::<f64>() / quoted.len() as f64
    }

    /// At the money: on the line between the strikes at each side of the forward.
    fn volatility(&self) -> Option<f64> {
        let forward = self.forward()?;
        let strikes = || self.contracts.iter().map(|contract| contract.strike);
        let below = strikes()
            .filter(|strike| *strike <= forward)
            .max_by(f64::total_cmp)?;
        let above = strikes()
            .filter(|strike| *strike > forward)
            .min_by(f64::total_cmp)?;
        let share = (forward - below) / (above - below);
        let (low, high) = (
            self.volatility_at_strike(below),
            self.volatility_at_strike(above),
        );
        Some(low + (high - low) * share)
    }

    /// Volatility of the 25-delta call less that of the 25-delta put, in points.
    /// By delta and not by distance to the price, because a fixed distance once
    /// gave 4.0 for a real 1.2.
    fn skew(&self) -> Option<f64> {
        let forward = self.forward()?;
        let volatility_at = |side: Side, target: f64| {
            self.contracts
                .iter()
                .filter(|contract| contract.side == side)
                .filter_map(|contract| {
                    let gap = (delta(contract, forward, self.days / YEAR_DAYS)? - target).abs();
                    Some((gap, contract.volatility))
                })
                .min_by(|(a, _), (b, _)| a.total_cmp(b))
                .filter(|(gap, _)| *gap <= DELTA_TOLERANCE)
                .map(|(_, volatility)| volatility)
        };
        Some(volatility_at(Side::Call, 0.25)? - volatility_at(Side::Put, -0.25)?)
    }
}

/// Standard normal distribution, Abramowitz and Stegun 7.1.26: good to 1.5e-7,
/// when the result is only used to choose the nearest contract.
fn normal_cdf(x: f64) -> f64 {
    let z = x.abs() / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let series = (((1.061_405_429 * t - 1.453_152_027) * t + 1.421_413_741) * t - 0.284_496_736)
        * t
        + 0.254_829_592;
    let y = 1.0 - series * t * (-z * z).exp();
    0.5 * (1.0 + if x < 0.0 { -y } else { y })
}

/// Black-76, on the forward. The discount is left out: it scales both sides alike.
fn delta(contract: &Contract, forward: f64, years: f64) -> Option<f64> {
    let volatility = contract.volatility / 100.0;
    if contract.strike <= 0.0 || volatility <= 0.0 || years <= 0.0 {
        return None;
    }
    let d1 = ((forward / contract.strike).ln() + 0.5 * volatility * volatility * years)
        / (volatility * years.sqrt());
    Some(match contract.side {
        Side::Call => normal_cdf(d1),
        Side::Put => normal_cdf(d1) - 1.0,
    })
}

/// The expiries at each side of 30 days, and how far from the first to the second
/// the 30 days fall. No expiry is 30 days away most of the time, and the nearest
/// one changes from one day to the next.
fn around_a_month(chain: &[Contract], now: Timestamp) -> Option<(Slice<'_>, Slice<'_>, f64)> {
    let days_to =
        |expiry: Timestamp| (expiry.as_millisecond() - now.as_millisecond()) as f64 / MS_PER_DAY;
    let slice = |expiry: Timestamp| Slice {
        days: days_to(expiry),
        contracts: chain.iter().filter(|c| c.expiry == expiry).collect(),
    };
    let expiries = || chain.iter().map(|contract| contract.expiry);
    let before = expiries()
        .filter(|expiry| (NEAREST_DAYS..=HORIZON_DAYS).contains(&days_to(*expiry)))
        .max()?;
    let after = expiries()
        .filter(|expiry| days_to(*expiry) > HORIZON_DAYS && days_to(*expiry) <= FURTHEST_DAYS)
        .min()?;
    let share = (HORIZON_DAYS - days_to(before)) / (days_to(after) - days_to(before));
    Some((slice(before), slice(after), share))
}

/// Implied volatility at the money for the next 30 days, in percent. Variance, and
/// not volatility, is what adds up over time.
pub fn volatility_30_days(chain: &[Contract], now: Timestamp) -> Option<f64> {
    let (before, after, share) = around_a_month(chain, now)?;
    let variance =
        |slice: &Slice<'_>| Some(slice.volatility()?.powi(2) * slice.days / HORIZON_DAYS);
    let (low, high) = (variance(&before)?, variance(&after)?);
    Some((low + (high - low) * share).sqrt())
}

/// The 25-delta skew for the next 30 days, in points.
pub fn skew_30_days(chain: &[Contract], now: Timestamp) -> Option<f64> {
    let (before, after, share) = around_a_month(chain, now)?;
    let (low, high) = (before.skew()?, after.skew()?);
    Some(low + (high - low) * share)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-09-04T08:00:00Z";
    const FORWARD: f64 = 80_400.0;
    /// 20 and 40 days away: the month is half way.
    const BEFORE: &str = "2026-09-24T08:00:00Z";
    const AFTER: &str = "2026-10-14T08:00:00Z";

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    /// Only what a call costs over a put counts here, so the put is worth nothing
    /// below the forward and the call nothing above.
    fn listed(expiry: &str, volatility: fn(f64) -> f64) -> Vec<Contract> {
        (50..=120)
            .flat_map(|thousands| {
                let strike = f64::from(thousands) * 1_000.0;
                [Side::Call, Side::Put].map(|side| Contract {
                    expiry: at(expiry),
                    strike,
                    side,
                    volatility: volatility(strike),
                    price: match side {
                        Side::Call => (FORWARD - strike).max(0.0),
                        Side::Put => (strike - FORWARD).max(0.0),
                    },
                })
            })
            .collect()
    }

    fn both(before: fn(f64) -> f64, after: fn(f64) -> f64) -> Vec<Contract> {
        [listed(BEFORE, before), listed(AFTER, after)].concat()
    }

    #[test]
    fn the_volatility_is_the_one_at_the_forward() {
        // 0.4 of the way from the 80,000 strike to the 81,000.
        let slope = |strike: f64| strike / 2_000.0;
        let read = volatility_30_days(&both(slope, slope), at(NOW)).unwrap();
        // The two expiries say 40.2 and it is variance what is on the line.
        assert!((read - 40.2).abs() < 1e-9, "{read}");
    }

    #[test]
    fn variance_is_on_the_line_between_expiries() {
        let read = volatility_30_days(&both(|_| 40.0, |_| 60.0), at(NOW)).unwrap();
        let by_hand = ((1_600.0 * 20.0 + 3_600.0 * 40.0) / 2.0 / 30.0_f64).sqrt();
        assert!((read - by_hand).abs() < 1e-9, "{read}");
    }

    #[test]
    fn the_skew_is_read_at_25_delta_on_both_expiries() {
        let slope = |strike: f64| strike / 2_000.0;
        let one = |expiry: &str, days: f64| {
            let contracts = listed(expiry, slope);
            Slice {
                days,
                contracts: contracts.iter().collect(),
            }
            .skew()
            .unwrap()
        };
        // By hand, at 40 days: the 89,000 call (delta 0.255, 44.5%) and the 74,000
        // put (-0.251, 37%). At 20 days: 87,000 (0.235) and 76,000 (-0.249).
        assert_eq!(one(AFTER, 40.0), 7.5);
        assert_eq!(one(BEFORE, 20.0), 5.5);
        assert_eq!(skew_30_days(&both(slope, slope), at(NOW)), Some(6.5));
        assert_eq!(skew_30_days(&both(|_| 40.0, |_| 40.0), at(NOW)), Some(0.0));
    }

    #[test]
    fn a_month_needs_an_expiry_at_each_side() {
        let flat = |expiry: &str| listed(expiry, |_| 40.0);
        let read = |chain: &[Contract]| volatility_30_days(chain, at(NOW));
        assert!(read(&flat(BEFORE)).is_none());
        assert!(read(&flat(AFTER)).is_none());
        // Two days away, and half a year.
        assert!(read(&[flat("2026-09-06T08:00:00Z"), flat(AFTER)].concat()).is_none());
        assert!(read(&[flat(BEFORE), flat("2027-03-26T08:00:00Z")].concat()).is_none());
        assert!(read(&[]).is_none());
    }

    #[test]
    fn a_side_missing_or_far_from_the_delta_is_no_reading() {
        let chain = both(|_| 40.0, |_| 40.0);
        let only = |keep: fn(&Contract) -> bool| -> Vec<Contract> {
            chain.iter().filter(|c| keep(c)).cloned().collect()
        };
        let calls = only(|c| c.side == Side::Call);
        assert!(skew_30_days(&calls, at(NOW)).is_none());
        assert!(volatility_30_days(&calls, at(NOW)).is_none());
        // Every strike above the forward: nothing at the money.
        let high = only(|c| c.strike > 97_000.0);
        assert!(volatility_30_days(&high, at(NOW)).is_none());
        assert!(skew_30_days(&high, at(NOW)).is_none());
    }
}
