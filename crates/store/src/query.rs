use thiserror::Error;

#[derive(Debug, Error)]
pub enum ReadError {
    #[error("the query failed: {0}")]
    Query(String),
    #[error("an item could not be decoded: {0}")]
    Decode(#[from] serde_dynamo::Error),
    #[error("an item has no usable {0}")]
    Shape(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    Prices,
    DailyBars,
    Macro,
    Onchain,
    Institutional,
    Options,
    News,
    Predictions,
}

impl Table {
    /// Name without its prefix, partition key and sort key.
    pub(crate) const fn layout(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Prices => ("price-snapshots", "symbol", "timestamp"),
            Self::DailyBars => ("daily-ohlcv", "symbol", "date"),
            Self::Macro => ("macro-snapshots", "indicator", "snapshot_at"),
            Self::Onchain => ("onchain-snapshots", "metric", "timestamp"),
            Self::Institutional => ("institutional-snapshots", "entity", "date"),
            Self::Options => ("options-snapshots", "exchange", "timestamp"),
            Self::News => ("news-items", "source_name", "published_at"),
            Self::Predictions => ("predictions", "pk", "created_at"),
        }
    }
}

/// Items of one partition, oldest first.
#[derive(Debug, Clone)]
pub struct Query {
    pub table: Table,
    pub partition: &'static str,
    pub range: Range,
    /// Paths to bring back. Empty brings back everything.
    pub fields: &'static [&'static str],
}

#[derive(Debug, Clone)]
pub enum Range {
    Newest(usize),
    Since(String),
}
