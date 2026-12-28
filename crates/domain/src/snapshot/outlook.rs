//! Headlines, the forecast of the model and how the past ones turned out.

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use super::{Background, Inputs, Loaded, Section};
use crate::headlines::outlets;
use crate::outcomes::HorizonRecord;
use crate::reading::MissingReason::{ReadFailed, SourceUnavailable, Stale};
use crate::reading::{Origin, Reading, Unit, Verdict};
use crate::source::SourceId;
use crate::stored::{Bar, Headline};
use crate::{freshness, outcomes, rules, stored};

const HORIZONS_DAYS: [u32; 3] = [7, 30, 90];

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct News {
    pub fear_and_greed: Reading,
    /// Null below eight classified headlines: too few to mean anything.
    pub bias: Option<Verdict>,
    pub classified: usize,
    pub headlines: Vec<Article>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Article {
    pub title: String,
    pub url: String,
    pub publisher: String,
    /// Where it was found. Null when it was the outlet itself.
    pub source: Option<SourceId>,
    pub published_at: String,
    /// Null when the headline has not been classified.
    pub sentiment: Option<Verdict>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Prediction {
    pub latest: Section<Forecast>,
    pub record: Section<Record>,
}

// `Record` is a type of TypeScript.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(rename = "TrackRecord")]
pub struct Record {
    pub horizons: Vec<HorizonRecord>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Forecast {
    pub made_at: String,
    /// Instant of the data the model was given.
    pub data_from: String,
    pub price_then_usd: Option<f64>,
    pub direction: Verdict,
    pub stated_confidence_pct: f64,
    pub targets: Vec<Target>,
    /// Written by the model, in English.
    pub cited: Vec<String>,
    /// Written by the model, in English.
    pub risks: Vec<String>,
    /// The price has already left the 7-day range.
    pub is_overtaken: bool,
    /// The confluence points the other way.
    pub contradicts_confluence: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Target {
    pub days: u32,
    pub target_usd: f64,
    pub low_usd: f64,
    pub high_usd: f64,
    pub direction: Verdict,
}

pub(super) fn news(
    headlines: &Loaded<Vec<Headline>>,
    fear: &Loaded<stored::FearAndGreed>,
    now: Timestamp,
) -> News {
    const SAMPLE: usize = 10;
    const SHOWN: usize = 5;
    const CLASSIFIED_NEEDED: usize = 8;
    const MAJORITY: f64 = 0.6;

    let sample: Vec<&Headline> = headlines
        .get()
        .into_iter()
        .flatten()
        .filter(|item| freshness::HEADLINE.allows(&item.published_at, now))
        .take(SAMPLE)
        .collect();
    let sentiment = |item: &Headline| {
        item.classification
            .as_ref()
            .map(|classification| Verdict::from(classification.sentiment))
    };
    let votes: Vec<Verdict> = sample.iter().copied().filter_map(sentiment).collect();
    let share =
        |side| votes.iter().filter(|vote| **vote == side).count() as f64 / votes.len() as f64;
    let bias = (votes.len() >= CLASSIFIED_NEEDED).then(|| {
        if share(Verdict::Bullish) >= MAJORITY {
            Verdict::Bullish
        } else if share(Verdict::Bearish) >= MAJORITY {
            Verdict::Bearish
        } else {
            Verdict::Neutral
        }
    });

    let index = fear.get().map(|fear| fear.value);
    News {
        fear_and_greed: Origin {
            observed_at: fear.get().map(|fear| fear.observed_on.as_str()),
            source: SourceId::AlternativeMe,
            missing: SourceUnavailable,
        }
        .within(freshness::FEAR_AND_GREED, now)
        .judged(index, Unit::Score, index.map(rules::fear_and_greed)),
        bias,
        classified: votes.len(),
        headlines: sample
            .iter()
            .take(SHOWN)
            .map(|item| Article {
                title: item.title.clone(),
                url: item.source_url.clone(),
                publisher: item.source_name.clone(),
                source: outlets()
                    .contains(&item.source_name.as_str())
                    .then_some(SourceId::Gdelt),
                published_at: item.published_at.clone(),
                sentiment: sentiment(item),
            })
            .collect(),
    }
}

pub(super) fn forecast(
    inputs: &Inputs,
    spot: Option<f64>,
    confluence: Option<Verdict>,
    now: Timestamp,
) -> Section<Forecast> {
    let first = |item: &stored::Prediction| item.price_targets.first().cloned();
    let Some((item, first)) = inputs
        .prediction
        .get()
        .and_then(|item| Some((item, first(item)?)))
    else {
        return Section::Unavailable {
            reason: inputs.prediction.gap(),
        };
    };
    if !freshness::FORECAST.allows(&item.created_at, now) {
        return Section::Unavailable { reason: Stale };
    }
    let direction = Verdict::from(first.direction);
    let week = item
        .price_targets
        .iter()
        .find(|target| target.timeframe_days == 7);
    Section::Available(Forecast {
        made_at: item.created_at.clone(),
        data_from: item.data_snapshot_at.clone(),
        price_then_usd: item.baseline_price_usd,
        direction,
        stated_confidence_pct: first.confidence * 100.0,
        targets: item
            .price_targets
            .iter()
            .map(|target| Target {
                days: target.timeframe_days,
                target_usd: target.target_price_usd,
                low_usd: target.low_bound_usd,
                high_usd: target.high_bound_usd,
                direction: target.direction.into(),
            })
            .collect(),
        cited: item.key_signals.clone(),
        risks: item.risks.clone(),
        is_overtaken: week.zip(spot).is_some_and(|(week, spot)| {
            !(week.low_bound_usd..=week.high_bound_usd).contains(&spot)
        }),
        contradicts_confluence: matches!(
            (direction, confluence),
            (Verdict::Bullish, Some(Verdict::Bearish)) | (Verdict::Bearish, Some(Verdict::Bullish))
        ),
    })
}

pub(super) fn record(background: &Background, bars: &Loaded<Vec<Bar>>) -> Section<Record> {
    let (Some(predictions), Some(bars)) = (background.predictions.get(), bars.get()) else {
        return Section::Unavailable {
            reason: if bars.has_failed() {
                ReadFailed
            } else {
                background.predictions.gap()
            },
        };
    };
    let closes: Vec<(String, f64)> = bars
        .iter()
        .map(|bar| (bar.date.clone(), bar.close))
        .collect();
    Section::Available(Record {
        horizons: HORIZONS_DAYS
            .map(|days| outcomes::record(predictions, &closes, days))
            .into(),
    })
}
