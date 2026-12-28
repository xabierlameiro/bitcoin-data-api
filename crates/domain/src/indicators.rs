//! Series calculations. Prices come oldest first. `None` means the series is
//! too short to give a figure worth showing.

pub struct Macd {
    pub line: f64,
    pub signal: f64,
    pub histogram: f64,
}

/// Two decimals, halves up as JavaScript rounds them: -2.5 goes to -2.
pub fn round2(value: f64) -> f64 {
    let hundredths = value * 100.0;
    let below = hundredths.floor();
    let rounded = if hundredths - below >= 0.5 {
        below + 1.0
    } else {
        below
    };
    rounded / 100.0
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

pub fn sma(prices: &[f64], period: usize) -> Option<f64> {
    let start = prices.len().checked_sub(period)?;
    Some(mean(&prices[start..]))
}

/// Every EMA value, seeded with the average of the first `period` prices.
fn ema_series(prices: &[f64], period: usize) -> Vec<f64> {
    if prices.len() < period {
        return Vec::new();
    }
    let (seed_window, rest) = prices.split_at(period);
    let weight = 2.0 / (period as f64 + 1.0);
    let mut current = mean(seed_window);
    let mut series = vec![current];
    for price in rest {
        current = price * weight + current * (1.0 - weight);
        series.push(current);
    }
    series
}

/// Prices an EMA needs before its seed weighs less than 5% of the result. With
/// a year of prices the seed of EMA-200 still weighed 19% and moved it by 1.6%.
fn ema_warmup(period: usize) -> usize {
    let decay = 1.0 - 2.0 / (period as f64 + 1.0);
    period + (0.05_f64.ln() / decay.ln()).ceil() as usize
}

pub fn ema(prices: &[f64], period: usize) -> Option<f64> {
    if prices.len() < ema_warmup(period) {
        return None;
    }
    ema_series(prices, period).last().copied()
}

/// MACD 12-26-9.
pub fn macd(prices: &[f64]) -> Option<Macd> {
    let fast = ema_series(prices, 12);
    let slow = ema_series(prices, 26);
    let lines: Vec<f64> = fast
        .iter()
        .skip(26 - 12)
        .zip(&slow)
        .map(|(fast, slow)| fast - slow)
        .collect();
    let signal = *ema_series(&lines, 9).last()?;
    let line = *lines.last()?;
    Some(Macd {
        line,
        signal,
        histogram: line - signal,
    })
}

/// RSI with Wilder's smoothing.
pub fn rsi(prices: &[f64], period: usize) -> Option<f64> {
    let changes: Vec<f64> = prices.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let (seed, rest) = changes.split_at_checked(period)?;
    let length = period as f64;
    let mut gain = seed.iter().map(|change| change.max(0.0)).sum::<f64>() / length;
    let mut loss = seed.iter().map(|change| (-change).max(0.0)).sum::<f64>() / length;
    for change in rest {
        gain = (gain * (length - 1.0) + change.max(0.0)) / length;
        loss = (loss * (length - 1.0) + (-change).max(0.0)) / length;
    }
    Some(match (gain == 0.0, loss == 0.0) {
        (true, true) => 50.0,
        (false, true) => 100.0,
        (true, false) => 0.0,
        (false, false) => 100.0 - 100.0 / (1.0 + gain / loss),
    })
}

/// Net unrealised profit or loss as a share of the market value, in the same
/// terms as MVRV: `(market - realised) / market`.
pub fn nupl(mvrv: f64) -> Option<f64> {
    (mvrv > 0.0).then(|| 1.0 - 1.0 / mvrv)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(left: f64, right: f64) {
        assert!((left - right).abs() < 1e-9, "{left} is not {right}");
    }

    #[test]
    fn halves_round_up_on_both_sides_of_zero() {
        assert_eq!(round2(0.125), 0.13);
        assert_eq!(round2(-0.125), -0.12);
        assert_eq!(round2(-0.126), -0.13);
        assert_eq!(round2(0.0), 0.0);
    }

    #[test]
    fn a_short_series_gives_nothing() {
        assert!(sma(&[1.0, 2.0], 3).is_none());
        assert!(rsi(&[1.0; 14], 14).is_none());
        assert!(macd(&[1.0; 33]).is_none());
        assert!(ema(&vec![1.0; 499], 200).is_none());
        assert!(ema(&vec![1.0; 500], 200).is_some());
    }

    #[test]
    fn sma_reads_the_last_window() {
        close(sma(&[100.0, 1.0, 2.0, 3.0], 3).unwrap(), 2.0);
    }

    #[test]
    fn rsi_handles_a_market_that_only_moves_one_way() {
        let up: Vec<f64> = (0..20).map(f64::from).collect();
        let down: Vec<f64> = up.iter().rev().copied().collect();
        close(rsi(&up, 14).unwrap(), 100.0);
        close(rsi(&down, 14).unwrap(), 0.0);
        close(rsi(&[5.0; 20], 14).unwrap(), 50.0);
    }

    #[test]
    fn macd_of_a_flat_market_is_zero() {
        let macd = macd(&[7.0; 60]).unwrap();
        close(macd.line, 0.0);
        close(macd.histogram, 0.0);
    }

    #[test]
    fn nupl_turns_negative_below_cost() {
        close(nupl(2.0).unwrap(), 0.5);
        assert!(nupl(0.91).unwrap() < 0.0);
        assert!(nupl(0.0).is_none());
    }
}
