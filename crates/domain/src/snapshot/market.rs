//! The price, its averages, its futures and options, and the halving.

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use super::{Inputs, Loaded};
use crate::calendar::{days_between, parse_day, utc_day};
use crate::reading::MissingReason::InsufficientHistory;
use crate::reading::{Origin, Reading, Unit};
use crate::source::SourceId;
use crate::stored::Bar;
use crate::{calendar, freshness, indicators, rules, stored};

const BARS_IN_A_YEAR: usize = 365;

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

/// The closes up to the newest one, without a day missing.
fn unbroken_bars(bars: &Loaded<Vec<Bar>>) -> &[Bar] {
    let bars = bars.get().map_or(&[][..], Vec::as_slice);
    calendar::unbroken(bars, |bar| parse_day(&bar.date))
}

/// None with less than a year: the lowest of a month is not that of a year.
fn last_year(bars: &Loaded<Vec<Bar>>) -> Option<&[Bar]> {
    let bars = unbroken_bars(bars);
    Some(&bars[bars.len().checked_sub(BARS_IN_A_YEAR)?..])
}

/// Of a figure worked out from the closes.
fn closes_origin(bars: &Loaded<Vec<Bar>>, source: SourceId, now: Timestamp) -> Origin<'_> {
    let newest = bars.get().and_then(|bars| bars.last());
    Origin {
        observed_at: newest.map(|bar| bar.date.as_str()),
        source,
        missing: if newest.is_some() {
            InsufficientHistory
        } else {
            bars.gap()
        },
    }
    .within(freshness::DAY_BEFORE, now)
}

pub(super) fn price(inputs: &Inputs, now: Timestamp) -> Price {
    let item = inputs.price.get();
    let origin = Origin {
        observed_at: item.map(|item| item.timestamp.as_str()),
        source: SourceId::Coingecko,
        missing: inputs.price.gap(),
    }
    .within(freshness::PRICE, now);
    let plain = |of: fn(&stored::Price) -> f64, unit| origin.plain(item.map(of), unit);

    let year = last_year(&inputs.bars);
    let extreme = |of: fn(&Bar) -> f64, pick: fn(f64, f64) -> f64| {
        year.and_then(|year| year.iter().map(of).reduce(pick))
    };
    let bars = closes_origin(&inputs.bars, SourceId::Binance, now);
    Price {
        spot: plain(|item| item.price_usd, Unit::Usd),
        change_24h: plain(|item| item.price_change_24h_pct, Unit::Percent),
        change_7d: plain(|item| item.price_change_7d_pct, Unit::Percent),
        change_30d: plain(|item| item.price_change_30d_pct, Unit::Percent),
        market_cap: plain(|item| item.market_cap_usd, Unit::Usd),
        volume_24h: plain(|item| item.volume_24h_usd, Unit::Usd),
        high_1y: bars.plain(extreme(|bar| bar.high, f64::max), Unit::Usd),
        low_1y: bars.plain(extreme(|bar| bar.low, f64::min), Unit::Usd),
    }
}

pub(super) fn technical(inputs: &Inputs, spot: Option<f64>, now: Timestamp) -> Technical {
    let closes: Vec<f64> = unbroken_bars(&inputs.bars)
        .iter()
        .map(|bar| bar.close)
        .collect();
    let origin = closes_origin(&inputs.bars, SourceId::Binance, now);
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
        .within(freshness::PRICE, now)
        .judged(delta, Unit::Btc, delta.map(rules::volume_delta)),
    }
}

pub(super) fn derivatives(inputs: &Inputs, now: Timestamp) -> Derivatives {
    let funding = inputs.funding.get();
    let binance = Origin {
        observed_at: funding.map(|item| item.timestamp.as_str()),
        source: SourceId::Binance,
        missing: inputs.funding.gap(),
    }
    .within(freshness::HOURLY, now);
    let rate = funding.map(|item| item.funding_rate_pct);
    let annualised = funding.map(|item| item.annualized_rate_pct);

    let options = inputs.options.get();
    let chain = Origin {
        observed_at: options.map(|item| item.timestamp.as_str()),
        source: SourceId::Binance,
        missing: inputs.options.gap(),
    }
    .within(freshness::HOURLY, now);
    let volatility = options.and_then(|item| item.implied_volatility_30d);
    let skew = options.and_then(|item| item.skew_25d_1m_pct);

    Derivatives {
        funding_rate: binance.judged(rate, Unit::Percent, rate.map(rules::funding_rate)),
        funding_annualised: binance.judged(
            annualised,
            Unit::Percent,
            annualised.map(rules::funding_annualised),
        ),
        next_funding_at: funding
            .map(|item| item.next_funding_at.clone())
            .filter(|_| binance.observed_at.is_some()),
        implied_volatility_30d: chain.plain(volatility, Unit::Index),
        skew_25d_1m: chain.judged(skew, Unit::Percent, skew.map(rules::skew)),
    }
}

pub(super) fn cycle(inputs: &Inputs, spot: &Reading, now: Timestamp) -> Cycle {
    let today = utc_day(now);
    let height = inputs.onchain.get().and_then(|item| item.block_height);
    let next = calendar::next_halving(height, now);
    let days_since = days_between(calendar::LAST_HALVING, today);
    let days_to = (next.duration_since(now).as_hours() / 24).max(0);

    let year = last_year(&inputs.bars);
    let closes = closes_origin(&inputs.bars, SourceId::Derived, now);
    // The live price counts as a candidate low, or a new low would read as a
    // negative rise.
    let live = spot.value();
    let rise = year.and_then(|year| {
        let current = live.or(year.last().map(|bar| bar.close))?;
        let low = year
            .iter()
            .map(|bar| bar.close)
            .chain(live)
            .reduce(f64::min)?;
        Some((current - low) / low * 100.0)
    });
    let rise_from_low = match spot {
        // Dated by the price it uses, once there are closes to compare it with.
        Reading::Measured { observed_at, .. } if closes.observed_at.is_some() => Origin {
            observed_at: Some(observed_at),
            ..closes
        },
        _ => closes,
    }
    .plain(rise, Unit::Percent);

    Cycle {
        last_halving: calendar::LAST_HALVING.to_string(),
        last_halving_block: calendar::LAST_HALVING_BLOCK,
        days_since_halving: days_since,
        next_halving: utc_day(next).to_string(),
        next_halving_block: calendar::NEXT_HALVING_BLOCK,
        days_to_halving: days_to,
        progress_pct: days_since as f64 / (days_since + days_to) as f64 * 100.0,
        rise_from_low,
        next_fomc: calendar::next_fomc(today).map(str::to_owned),
    }
}
