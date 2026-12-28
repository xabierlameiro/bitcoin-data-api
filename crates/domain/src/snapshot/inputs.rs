//! What the document is made from.

use crate::history::{FundingRow, MacroRow, OnchainRow};
use crate::reading::MissingReason;
use crate::reading::MissingReason::{NotCollected, ReadFailed};
use crate::stored;
use crate::stored::{Bar, EtfSession, Headline};

/// What came back from reading one table.
#[derive(Debug, Clone, Default)]
pub enum Loaded<T> {
    Found(T),
    Empty,
    #[default]
    Failed,
}

impl<T> Loaded<T> {
    pub fn get(&self) -> Option<&T> {
        match self {
            Self::Found(value) => Some(value),
            Self::Empty | Self::Failed => None,
        }
    }

    pub fn has_failed(&self) -> bool {
        matches!(self, Self::Failed)
    }

    /// What was read before, when this could not be.
    pub fn or_last(self, last: Self) -> Self {
        if self.has_failed() { last } else { self }
    }

    /// Why a value taken from here would be missing.
    pub(super) fn gap(&self) -> MissingReason {
        if self.has_failed() {
            ReadFailed
        } else {
            NotCollected
        }
    }
}

/// Everything the document is made from.
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    pub price: Loaded<stored::Price>,
    /// Oldest first.
    pub bars: Loaded<Vec<Bar>>,
    pub economy: Loaded<stored::Macro>,
    pub onchain: Loaded<stored::Onchain>,
    /// Oldest first.
    pub etf_sessions: Loaded<Vec<EtfSession>>,
    pub funding: Loaded<stored::Funding>,
    pub options: Loaded<stored::Options>,
    /// Newest first.
    pub headlines: Loaded<Vec<Headline>>,
    pub prediction: Loaded<stored::Prediction>,
}

/// The part that takes thousands of items to work out and changes slowly.
#[derive(Debug, Clone, Default)]
pub struct Background {
    pub economy: Loaded<Vec<MacroRow>>,
    pub onchain: Loaded<Vec<OnchainRow>>,
    pub funding: Loaded<Vec<FundingRow>>,
    pub predictions: Loaded<Vec<stored::PredictionTargets>>,
    pub fear_and_greed: Loaded<stored::FearAndGreed>,
}

impl Background {
    /// The histories only: the index is read apart from them.
    pub fn is_complete(&self) -> bool {
        !(self.economy.has_failed()
            || self.onchain.has_failed()
            || self.funding.has_failed()
            || self.predictions.has_failed())
    }

    /// A history that failed keeps the one read before.
    #[must_use]
    pub fn or_last(self, last: Self) -> Self {
        Self {
            economy: self.economy.or_last(last.economy),
            onchain: self.onchain.or_last(last.onchain),
            funding: self.funding.or_last(last.funding),
            predictions: self.predictions.or_last(last.predictions),
            fear_and_greed: self.fear_and_greed.or_last(last.fear_and_greed),
        }
    }
}
