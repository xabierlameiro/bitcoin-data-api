//! Headlines as the collector writes them: title and link, never the article.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::stored::Direction;

/// The outlets whose headlines are kept, by the site they are on: most of what
/// GDELT reads is not written for someone who follows the price.
const OUTLETS: [(&str, &str); 15] = [
    ("bravenewcoin.com", "Brave New Coin"),
    ("businesstimes.com.sg", "The Business Times"),
    ("cnbc.com", "CNBC"),
    ("econotimes.com", "EconoTimes"),
    ("hedgeweek.com", "Hedgeweek"),
    ("hindustantimes.com", "Hindustan Times"),
    ("ibtimes.co.uk", "International Business Times"),
    ("ibtimes.com", "International Business Times"),
    ("indiatimes.com", "Indiatimes"),
    ("investinglive.com", "investingLive"),
    ("kitco.com", "Kitco"),
    ("koreaherald.com", "The Korea Herald"),
    ("livemint.com", "Mint"),
    ("newsbtc.com", "NewsBTC"),
    ("seekingalpha.com", "Seeking Alpha"),
];

/// The name of the outlet on this site, if its headlines are kept.
pub fn outlet(site: &str) -> Option<&'static str> {
    OUTLETS
        .iter()
        .find(|(known, _)| *known == site)
        .map(|(_, name)| *name)
}

/// The names of the outlets, each once.
pub fn outlets() -> Vec<&'static str> {
    let mut names: Vec<_> = OUTLETS.iter().map(|(_, name)| *name).collect();
    names.dedup();
    names
}

/// An article as it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Article {
    pub publisher: &'static str,
    pub title: String,
    pub url: String,
    pub published_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewsItem {
    pub id: String,
    pub title: String,
    pub source_name: String,
    pub source_url: String,
    pub published_at: String,
    pub fetched_at: String,
    pub tags: Vec<String>,
    pub language: String,
    pub classification: Option<Classification>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Category {
    Regulation,
    Macro,
    #[serde(rename = "On-chain")]
    OnChain,
    Technical,
    Institutional,
    Other,
}

/// What the model says of a headline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub news_item_id: String,
    pub sentiment: Direction,
    /// From -1, bearish, to 1, bullish.
    pub sentiment_score: f64,
    /// From 0 to 1.
    pub confidence: f64,
    pub category: Category,
    pub themes: Vec<String>,
    pub summary: String,
}

impl Score {
    /// The readers refuse the whole list for one score outside these limits.
    pub fn is_valid(&self) -> bool {
        const LONGEST_SUMMARY: usize = 300;
        (-1.0..=1.0).contains(&self.sentiment_score)
            && (0.0..=1.0).contains(&self.confidence)
            && self.summary.encode_utf16().count() <= LONGEST_SUMMARY
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Classification {
    #[serde(flatten)]
    pub score: Score,
    pub model_id: String,
    pub classified_at: String,
}
