//! A reading is measured, stands in for something else, or is missing.
//! A missing one has no value and no verdict, so it cannot pass for neutral.

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::freshness::MaxAge;
use crate::source::SourceId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Bullish,
    Bearish,
    Neutral,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Usd,
    UsdBillions,
    UsdPerOunce,
    Btc,
    Percent,
    Ratio,
    Index,
    /// Standard deviations from the metric's own mean.
    Sigma,
    SatPerVbyte,
    Transactions,
    Megabytes,
    ExahashPerSecond,
    Difficulty,
    /// Points out of 100.
    Score,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MissingReason {
    /// The store could not be read, or held something unreadable.
    ReadFailed,
    /// Nothing has been collected yet, or this field was not.
    NotCollected,
    /// The source did not answer when it was last asked.
    SourceUnavailable,
    /// The source answered with a figure that cannot be true.
    ImplausibleSource,
    /// The last one stored is too old to pass for the current one.
    Stale,
    /// The calculation needs a longer series than there is.
    InsufficientHistory,
}

/// What a proxy stands in for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StandsInFor {
    ShortTermHolderRealizedPrice,
    LongTermHolderRealizedPrice,
    /// Net assets over the price, for a fund that does not publish its coins.
    ReportedHoldings,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Reading {
    Measured {
        value: f64,
        unit: Unit,
        #[serde(skip_serializing_if = "Option::is_none")]
        verdict: Option<Verdict>,
        /// Day or instant the figure refers to, not when it was fetched.
        observed_at: String,
        source: SourceId,
    },
    Proxy {
        value: f64,
        unit: Unit,
        observed_at: String,
        source: SourceId,
        stands_in_for: StandsInFor,
    },
    Unavailable {
        reason: MissingReason,
        source: SourceId,
    },
}

impl Reading {
    pub fn value(&self) -> Option<f64> {
        match self {
            Self::Measured { value, .. } | Self::Proxy { value, .. } => Some(*value),
            Self::Unavailable { .. } => None,
        }
    }

    pub fn verdict(&self) -> Option<Verdict> {
        match self {
            Self::Measured { verdict, .. } => *verdict,
            Self::Proxy { .. } | Self::Unavailable { .. } => None,
        }
    }

    pub fn missing(&self) -> Option<MissingReason> {
        match self {
            Self::Unavailable { reason, .. } => Some(*reason),
            Self::Measured { .. } | Self::Proxy { .. } => None,
        }
    }
}

/// Where a group of readings comes from: its date, its source, and why a value
/// would be missing from it.
#[derive(Debug, Clone, Copy)]
pub struct Origin<'a> {
    pub observed_at: Option<&'a str>,
    pub source: SourceId,
    pub missing: MissingReason,
}

impl Origin<'_> {
    /// A figure shown without a judgement.
    pub fn plain(self, value: Option<f64>, unit: Unit) -> Reading {
        self.judged(value, unit, None)
    }

    pub fn judged(self, value: Option<f64>, unit: Unit, verdict: Option<Verdict>) -> Reading {
        match self.known(value) {
            Some((value, observed_at)) => Reading::Measured {
                value,
                unit,
                verdict,
                observed_at,
                source: self.source,
            },
            None => self.unavailable(),
        }
    }

    pub fn proxy(self, value: Option<f64>, unit: Unit, stands_in_for: StandsInFor) -> Reading {
        match self.known(value) {
            Some((value, observed_at)) => Reading::Proxy {
                value,
                unit,
                observed_at,
                source: self.source,
                stands_in_for,
            },
            None => self.unavailable(),
        }
    }

    /// Loses its date, and with it its figures, once it is too old.
    pub fn within(self, limit: MaxAge, now: Timestamp) -> Self {
        match self.observed_at {
            Some(at) if !limit.allows(at, now) => Self {
                observed_at: None,
                missing: MissingReason::Stale,
                ..self
            },
            _ => self,
        }
    }

    pub fn because(self, missing: MissingReason) -> Self {
        Self { missing, ..self }
    }

    fn known(self, value: Option<f64>) -> Option<(f64, String)> {
        let value = value.filter(|value| value.is_finite())?;
        Some((value, self.observed_at?.to_owned()))
    }

    fn unavailable(self) -> Reading {
        Reading::Unavailable {
            reason: self.missing,
            source: self.source,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: Origin<'_> = Origin {
        observed_at: Some("2026-12-18"),
        source: SourceId::Cryptoetf,
        missing: MissingReason::NotCollected,
    };

    #[test]
    fn a_missing_value_loses_its_verdict() {
        let reading = ORIGIN.judged(None, Unit::Btc, Some(Verdict::Bullish));
        assert_eq!(reading.value(), None);
        assert_eq!(reading.verdict(), None);
        assert_eq!(
            serde_json::to_value(&reading).unwrap(),
            serde_json::json!({"status": "unavailable", "reason": "not_collected", "source": "cryptoetf"})
        );
    }

    #[test]
    fn an_old_value_is_missing_and_says_why() {
        let on = |day: &str| format!("{day}T12:00:00Z").parse().unwrap();
        let reading = |now| {
            ORIGIN
                .within(MaxAge::Days(3), now)
                .judged(Some(1.0), Unit::Btc, Some(Verdict::Bullish))
        };
        assert_eq!(reading(on("2026-12-21")).verdict(), Some(Verdict::Bullish));
        let old = reading(on("2026-12-22"));
        assert_eq!((old.value(), old.verdict()), (None, None));
        assert_eq!(old.missing(), Some(MissingReason::Stale));
    }

    #[test]
    fn a_real_zero_is_measured() {
        assert_eq!(ORIGIN.plain(Some(0.0), Unit::Btc).value(), Some(0.0));
    }

    #[test]
    fn a_value_that_is_not_a_number_is_missing() {
        assert_eq!(ORIGIN.plain(Some(f64::NAN), Unit::Btc).value(), None);
    }
}
