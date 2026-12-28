//! When a figure is good or bad for the price. Each rule takes a value that is
//! known: a missing one never gets this far.

use crate::reading::Verdict::{self, Bearish, Bullish, Neutral};

/// Good above `bullish`, bad below `bearish`.
fn rising(value: f64, bearish: f64, bullish: f64) -> Verdict {
    if value > bullish {
        Bullish
    } else if value < bearish {
        Bearish
    } else {
        Neutral
    }
}

/// Good below `bullish`, bad above `bearish`.
fn falling(value: f64, bullish: f64, bearish: f64) -> Verdict {
    if value < bullish {
        Bullish
    } else if value > bearish {
        Bearish
    } else {
        Neutral
    }
}

/// The size of a week that says something. A tenth of the weeks measured, in the
/// ETFs and in the exchanges, stay inside it.
const WEEK_OF_FLOW_BTC: f64 = 2_000.0;
const DAY_OF_FLOW_BTC: f64 = 1_000.0;
const DAY_OF_DELTA_BTC: f64 = 500.0;
const FUNDINGS_A_YEAR: f64 = 3.0 * 365.0;

pub fn etf_flow_7d(btc: f64) -> Verdict {
    rising(btc, -WEEK_OF_FLOW_BTC, WEEK_OF_FLOW_BTC)
}

/// It fires on 21% of the last 509 sessions of our index. A cut-off of 0.2% fired
/// on half of those of the DXY.
pub fn dollar_change(pct: f64) -> Verdict {
    falling(pct, -0.4, 0.4)
}

pub fn mvrv(ratio: f64) -> Verdict {
    falling(ratio, 1.0, 3.7)
}

/// Coins leaving exchanges are coins not for sale.
pub fn exchange_netflow_7d(btc: f64) -> Verdict {
    falling(btc, -WEEK_OF_FLOW_BTC, WEEK_OF_FLOW_BTC)
}

pub fn exchange_netflow_1d(btc: f64) -> Verdict {
    falling(btc, -DAY_OF_FLOW_BTC, DAY_OF_FLOW_BTC)
}

pub fn fed_liquidity(pct: f64) -> Verdict {
    rising(pct, -2.0, 2.0)
}

pub fn m2_growth(pct: f64) -> Verdict {
    rising(pct, 0.0, 3.0)
}

/// Longs paying a lot to stay long are crowded.
pub fn funding_rate(pct: f64) -> Verdict {
    falling(pct, -0.01, 0.05)
}

/// The same rate, so the same verdict.
pub fn funding_annualised(pct: f64) -> Verdict {
    funding_rate(pct / FUNDINGS_A_YEAR)
}

pub fn ten_year_yield(pct: f64) -> Verdict {
    falling(pct, 3.5, 4.5)
}

pub fn inflation(pct: f64) -> Verdict {
    falling(pct, 2.5, 4.0)
}

/// Calls dearer than puts, in points of volatility.
pub fn skew(points: f64) -> Verdict {
    rising(points, -3.0, 3.0)
}

pub fn above_average(price: f64, average: f64) -> Verdict {
    if price > average { Bullish } else { Bearish }
}

pub fn macd(value: f64) -> Verdict {
    if value > 0.0 { Bullish } else { Bearish }
}

pub fn rsi(value: f64) -> Verdict {
    if value >= 70.0 {
        Bearish
    } else if value <= 30.0 {
        Bullish
    } else {
        Neutral
    }
}

pub fn volume_delta(btc: f64) -> Verdict {
    rising(btc, -DAY_OF_DELTA_BTC, DAY_OF_DELTA_BTC)
}

/// The signal is the short average crossing above twice the long one. It marks
/// tops, so it either warns or says nothing.
pub fn pi_cycle_top(sma_111: f64, sma_350: f64) -> Verdict {
    if sma_111 > sma_350 * 2.0 {
        Bearish
    } else {
        Neutral
    }
}

pub fn hash_ribbon(fast: f64, slow: f64) -> Verdict {
    if fast > slow {
        Bullish
    } else if fast < slow {
        Bearish
    } else {
        Neutral
    }
}

pub fn difficulty_change(pct: f64) -> Verdict {
    rising(pct, -5.0, 5.0)
}

pub fn stablecoin_supply_ratio(ratio: f64) -> Verdict {
    falling(ratio, 3.0, 10.0)
}

/// Forced closes on either side read the same way: longs flushed out mark lows,
/// shorts flushed out are forced buying.
pub fn liquidations(usd: f64) -> Verdict {
    if usd > 200_000_000.0 {
        Bullish
    } else {
        Neutral
    }
}

pub fn fear_and_greed(index: f64) -> Verdict {
    if index <= 39.0 {
        Bearish
    } else if index >= 60.0 {
        Bullish
    } else {
        Neutral
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_offs_are_exclusive() {
        assert_eq!(dollar_change(0.4), Neutral);
        assert_eq!(dollar_change(0.41), Bearish);
        assert_eq!(dollar_change(-0.41), Bullish);
        assert_eq!(mvrv(1.0), Neutral);
        assert_eq!(mvrv(0.99), Bullish);
        assert_eq!(m2_growth(3.0), Neutral);
        assert_eq!(m2_growth(-0.1), Bearish);
        assert_eq!(funding_rate(0.05), Neutral);
        assert_eq!(funding_rate(-0.011), Bullish);
        assert_eq!(liquidations(200_000_000.0), Neutral);
    }

    #[test]
    fn rsi_and_fear_include_their_edges() {
        assert_eq!(rsi(70.0), Bearish);
        assert_eq!(rsi(30.0), Bullish);
        assert_eq!(fear_and_greed(39.0), Bearish);
        assert_eq!(fear_and_greed(60.0), Bullish);
    }

    #[test]
    fn a_flow_near_zero_is_neutral() {
        for (flow, week_of_etfs, week_of_exchanges, day) in [
            (-3.0, Neutral, Neutral, Neutral),
            (-1_500.0, Neutral, Neutral, Bullish),
            (-2_000.0, Neutral, Neutral, Bullish),
            (-2_001.0, Bearish, Bullish, Bullish),
            (2_001.0, Bullish, Bearish, Bearish),
        ] {
            assert_eq!(etf_flow_7d(flow), week_of_etfs, "{flow}");
            assert_eq!(exchange_netflow_7d(flow), week_of_exchanges, "{flow}");
            assert_eq!(exchange_netflow_1d(flow), day, "{flow}");
        }
    }

    #[test]
    fn a_funding_rate_reads_the_same_by_the_year() {
        for rate in [-0.02, -0.005, 0.025, 0.06] {
            assert_eq!(funding_rate(rate), funding_annualised(rate * 3.0 * 365.0));
        }
    }

    #[test]
    fn pi_cycle_never_reads_bullish() {
        assert_eq!(pi_cycle_top(50.0, 60.0), Neutral);
        assert_eq!(pi_cycle_top(121.0, 60.0), Bearish);
    }
}
