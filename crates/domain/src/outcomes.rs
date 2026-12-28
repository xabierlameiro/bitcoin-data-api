//! How past predictions turned out, each next to the guess it has to beat.
//!
//! A target is settled by the daily close of the day its horizon ends, and not
//! before. Nothing is stored: a corrected close corrects the record.

use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::{Timestamp, ToSpan};
use schemars::JsonSchema;
use serde::Serialize;

use crate::calendar::{parse_day, parse_instant, utc_day};
use crate::reading::Verdict;
use crate::stored::{Direction, PredictionTargets, PriceTarget};

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct HorizonRecord {
    pub days: u32,
    pub predictions: usize,
    pub settled: usize,
    /// How many of those settled do not overlap. A forecast of 90 days made every
    /// day is mostly the one of the day before.
    pub independent: usize,
    /// Null while no directional call has been settled.
    pub direction: Option<DirectionRecord>,
    /// Null while nothing has been settled.
    pub range: Option<RangeRecord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct DirectionRecord {
    pub calls: usize,
    pub right_pct: f64,
    /// Always saying `baseline_call` over the same days: the way the price went
    /// most often, which is known only afterwards. It is a high bar on purpose.
    pub baseline_pct: f64,
    pub baseline_call: Verdict,
    /// Never true with fewer than 30 calls.
    pub beats_baseline: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct RangeRecord {
    pub in_range_pct: f64,
    pub stated_confidence_pct: f64,
    pub band_width_pct: f64,
    pub target_miss_pct: f64,
    /// The miss of assuming that the price does not move.
    pub no_change_miss_pct: f64,
}

const CALLS_NEEDED: usize = 30;

struct Settled<'a> {
    day: Date,
    target: &'a PriceTarget,
    baseline: f64,
    close: f64,
}

fn mean(values: impl ExactSizeIterator<Item = f64>) -> f64 {
    let count = values.len() as f64;
    values.sum::<f64>() / count
}

fn percent(part: usize, whole: usize) -> f64 {
    part as f64 / whole as f64 * 100.0
}

/// Several runs on one day are one forecast made twice: the last one stands.
fn last_of_each_day(
    predictions: &[PredictionTargets],
) -> BTreeMap<Date, (Timestamp, &PredictionTargets)> {
    let mut by_day = BTreeMap::new();
    for prediction in predictions {
        let Some(made_at) = parse_instant(&prediction.created_at) else {
            continue;
        };
        let entry = by_day
            .entry(utc_day(made_at))
            .or_insert((made_at, prediction));
        if made_at >= entry.0 {
            *entry = (made_at, prediction);
        }
    }
    by_day
}

pub fn record(
    predictions: &[PredictionTargets],
    closes: &[(String, f64)],
    days: u32,
) -> HorizonRecord {
    let closes: BTreeMap<Date, f64> = closes
        .iter()
        .filter_map(|(day, close)| Some((parse_day(day)?, *close)))
        .collect();

    let mut made = 0;
    let mut settled = Vec::new();
    for (day, (_, prediction)) in last_of_each_day(predictions) {
        let target = prediction
            .price_targets
            .iter()
            .find(|target| target.timeframe_days == days);
        let (Some(baseline), Some(target)) = (prediction.baseline_price_usd, target) else {
            continue;
        };
        made += 1;
        let due = day.checked_add(i64::from(days).days()).ok();
        if let Some(close) = due.and_then(|due| closes.get(&due)) {
            settled.push(Settled {
                day,
                target,
                baseline,
                close: *close,
            });
        }
    }

    HorizonRecord {
        days,
        predictions: made,
        settled: settled.len(),
        independent: independent(&settled, days),
        direction: direction_record(&settled),
        range: range_record(&settled),
    }
}

/// Oldest first, taking each one that starts once the last one taken has ended.
fn independent(settled: &[Settled<'_>], days: u32) -> usize {
    let mut free_from: Option<Date> = None;
    let mut count = 0;
    for outcome in settled {
        if free_from.is_none_or(|from| outcome.day >= from) {
            count += 1;
            free_from = outcome.day.checked_add(i64::from(days).days()).ok();
        }
    }
    count
}

fn direction_record(settled: &[Settled<'_>]) -> Option<DirectionRecord> {
    let calls: Vec<_> = settled
        .iter()
        .filter(|outcome| outcome.target.direction != Direction::Neutral)
        .collect();
    if calls.is_empty() {
        return None;
    }
    let rose = |outcome: &&&Settled<'_>| outcome.close > outcome.baseline;
    let fell = |outcome: &&&Settled<'_>| outcome.close < outcome.baseline;
    let hits = calls
        .iter()
        .filter(|outcome| match outcome.target.direction {
            Direction::Bullish => rose(outcome),
            Direction::Bearish => fell(outcome),
            Direction::Neutral => false,
        })
        .count();
    let (rose, fell) = (
        calls.iter().filter(rose).count(),
        calls.iter().filter(fell).count(),
    );
    let baseline_hits = rose.max(fell);
    Some(DirectionRecord {
        calls: calls.len(),
        right_pct: percent(hits, calls.len()),
        baseline_pct: percent(baseline_hits, calls.len()),
        baseline_call: if rose >= fell {
            Verdict::Bullish
        } else {
            Verdict::Bearish
        },
        beats_baseline: calls.len() >= CALLS_NEEDED && hits > baseline_hits,
    })
}

fn range_record(settled: &[Settled<'_>]) -> Option<RangeRecord> {
    if settled.is_empty() {
        return None;
    }
    let average = |of: fn(&Settled<'_>) -> f64| mean(settled.iter().map(of)) * 100.0;
    let in_range = settled
        .iter()
        .filter(|outcome| {
            (outcome.target.low_bound_usd..=outcome.target.high_bound_usd).contains(&outcome.close)
        })
        .count();
    Some(RangeRecord {
        in_range_pct: percent(in_range, settled.len()),
        stated_confidence_pct: average(|outcome| outcome.target.confidence),
        band_width_pct: average(|outcome| {
            (outcome.target.high_bound_usd - outcome.target.low_bound_usd) / outcome.baseline
        }),
        target_miss_pct: average(|outcome| {
            (outcome.target.target_price_usd - outcome.close).abs() / outcome.close
        }),
        no_change_miss_pct: average(|outcome| {
            (outcome.baseline - outcome.close).abs() / outcome.close
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(at: &str, direction: Direction) -> PredictionTargets {
        PredictionTargets {
            created_at: at.to_owned(),
            baseline_price_usd: Some(100.0),
            price_targets: vec![PriceTarget {
                timeframe_days: 7,
                target_price_usd: 110.0,
                low_bound_usd: 95.0,
                high_bound_usd: 120.0,
                confidence: 0.6,
                direction,
            }],
        }
    }

    fn closes(days: &[(&str, f64)]) -> Vec<(String, f64)> {
        days.iter()
            .map(|(day, close)| ((*day).to_owned(), *close))
            .collect()
    }

    #[test]
    fn a_target_waits_for_its_own_close() {
        let predictions = [made("2026-12-01T14:30:00Z", Direction::Bullish)];
        let early = record(&predictions, &closes(&[("2026-12-07", 130.0)]), 7);
        assert_eq!((early.predictions, early.settled), (1, 0));
        assert_eq!(early.direction, None);
        assert_eq!(early.range, None);

        let due = record(&predictions, &closes(&[("2026-12-08", 110.0)]), 7);
        assert_eq!(due.settled, 1);
        assert_eq!(due.direction.unwrap().right_pct, 100.0);
        assert_eq!(due.range.unwrap().target_miss_pct, 0.0);
    }

    #[test]
    fn the_last_run_of_a_day_stands() {
        let predictions = [
            made("2026-12-01T14:30:00.500Z", Direction::Bearish),
            made("2026-12-01T14:30:00Z", Direction::Bullish),
        ];
        let result = record(&predictions, &closes(&[("2026-12-08", 90.0)]), 7);
        assert_eq!(result.predictions, 1);
        assert_eq!(result.direction.unwrap().right_pct, 100.0);
    }

    #[test]
    fn matching_the_baseline_is_not_beating_it() {
        let predictions = [made("2026-12-01T14:30:00Z", Direction::Bullish)];
        let result = record(&predictions, &closes(&[("2026-12-08", 101.0)]), 7);
        let direction = result.direction.unwrap();
        assert_eq!(direction.baseline_call, Verdict::Bullish);
        assert!(!direction.beats_baseline);
    }

    /// Up and down by turns, and right every time: the baseline is right on half.
    fn always_right(count: i64) -> HorizonRecord {
        let first: Date = "2026-01-01".parse().unwrap();
        let on = |offset: i64| first.checked_add(offset.days()).unwrap().to_string();
        let predictions: Vec<_> = (0..count)
            .map(|day| {
                let direction = if day % 2 == 0 {
                    Direction::Bullish
                } else {
                    Direction::Bearish
                };
                made(&format!("{}T14:30:00Z", on(day)), direction)
            })
            .collect();
        let closes: Vec<_> = (0..count)
            .map(|day| (on(day + 7), if day % 2 == 0 { 110.0 } else { 90.0 }))
            .collect();
        record(&predictions, &closes, 7)
    }

    #[test]
    fn a_few_calls_beat_nothing() {
        let few = always_right(29).direction.unwrap();
        assert_eq!(few.right_pct, 100.0);
        assert!(!few.beats_baseline);
        assert!(always_right(30).direction.unwrap().beats_baseline);
    }

    #[test]
    fn forecasts_that_overlap_count_once() {
        assert_eq!(always_right(7).independent, 1);
        assert_eq!(always_right(8).independent, 2);
        assert_eq!(always_right(30).independent, 5);
    }

    #[test]
    fn a_neutral_target_makes_no_call() {
        let predictions = [made("2026-12-01T14:30:00Z", Direction::Neutral)];
        let result = record(&predictions, &closes(&[("2026-12-08", 101.0)]), 7);
        assert_eq!(result.settled, 1);
        assert_eq!(result.direction, None);
        assert!(result.range.is_some());
    }
}
