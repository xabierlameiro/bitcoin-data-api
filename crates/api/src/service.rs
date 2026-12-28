//! Builds the document and keeps it for a moment, so a burst of visits costs one
//! round of reads.

use axum::body::Bytes;
use domain::snapshot::{self, Background, Inputs, Loaded, Snapshot};
use domain::stored::FearAndGreed;
use jiff::{SignedDuration, Timestamp};
use store::{Dynamo, Fixture, Store};
use tokio::sync::Mutex;

use crate::fear_and_greed;

const DOCUMENT_AGE: SignedDuration = SignedDuration::from_secs(30);
/// Three months of hourly items are some megabytes, and change once an hour.
const BACKGROUND_AGE: SignedDuration = SignedDuration::from_hours(1);
/// What could not be read is asked for again sooner.
const RETRY_AGE: SignedDuration = SignedDuration::from_mins(2);

/// Wall-clock time on purpose: a monotonic clock may stop while Lambda keeps the
/// process frozen between requests.
struct Kept<T> {
    until: Timestamp,
    value: T,
}

enum Clock {
    Running,
    /// For fixtures, which belong to a given day.
    Stopped(Timestamp),
}

pub struct Service {
    store: Store,
    /// Absent when serving a fixture.
    http: Option<reqwest::Client>,
    clock: Clock,
    document: Mutex<Option<Kept<Bytes>>>,
    background: Mutex<Option<Kept<Background>>>,
    fear_and_greed: Mutex<Option<Kept<Loaded<FearAndGreed>>>>,
}

impl Service {
    pub fn new(store: Dynamo, http: reqwest::Client) -> Self {
        Self::with(Store::Dynamo(store), Some(http), Clock::Running)
    }

    /// As if it were always that moment, and without the network.
    pub fn at(fixture: Fixture, moment: Timestamp) -> Self {
        Self::with(Store::Fixture(fixture), None, Clock::Stopped(moment))
    }

    fn with(store: Store, http: Option<reqwest::Client>, clock: Clock) -> Self {
        Self {
            store,
            http,
            clock,
            document: Mutex::new(None),
            background: Mutex::new(None),
            fear_and_greed: Mutex::new(None),
        }
    }

    /// `None` when nothing at all could be read.
    pub async fn snapshot(&self) -> Option<Bytes> {
        let now = match self.clock {
            Clock::Running => Timestamp::now(),
            Clock::Stopped(moment) => moment,
        };
        // Held while building: requests that arrive meanwhile wait for this one.
        let mut document = self.document.lock().await;
        if let Some(kept) = document.as_ref().filter(|kept| kept.until > now) {
            return Some(kept.value.clone());
        }
        let body = match serde_json::to_vec(&self.build(now).await?) {
            Ok(json) => Bytes::from(json),
            Err(error) => {
                tracing::error!(%error, "the document could not be written");
                return None;
            }
        };
        *document = Some(Kept {
            until: now + DOCUMENT_AGE,
            value: body.clone(),
        });
        Some(body)
    }

    async fn build(&self, now: Timestamp) -> Option<Snapshot> {
        let (inputs, background, index) = tokio::join!(
            self.store.inputs(),
            self.background(now),
            self.fear_and_greed(now),
        );
        if has_nothing(&inputs) {
            return None;
        }
        let background = Background {
            fear_and_greed: index,
            ..background
        };
        Some(snapshot::build(&inputs, &background, now))
    }

    async fn background(&self, now: Timestamp) -> Background {
        let mut kept = self.background.lock().await;
        if let Some(kept) = kept.as_ref().filter(|kept| kept.until > now) {
            return kept.value.clone();
        }
        let read = self.store.background(now).await;
        let age = if read.is_complete() {
            BACKGROUND_AGE
        } else {
            RETRY_AGE
        };
        let last = kept.take().map(|kept| kept.value).unwrap_or_default();
        let value = read.or_last(last);
        *kept = Some(Kept {
            until: now + age,
            value: value.clone(),
        });
        value
    }

    /// Apart from the histories: when its site fails they are not read again.
    async fn fear_and_greed(&self, now: Timestamp) -> Loaded<FearAndGreed> {
        let mut kept = self.fear_and_greed.lock().await;
        if let Some(kept) = kept.as_ref().filter(|kept| kept.until > now) {
            return kept.value.clone();
        }
        let read = match (&self.store, &self.http) {
            (Store::Fixture(fixture), _) => fixture
                .fear_and_greed()
                .map_or(Loaded::Failed, Loaded::Found),
            (Store::Dynamo(_), Some(client)) => fear_and_greed::fetch(client).await,
            (Store::Dynamo(_), None) => Loaded::Failed,
        };
        let age = if read.has_failed() {
            RETRY_AGE
        } else {
            BACKGROUND_AGE
        };
        let last = kept.take().map_or(Loaded::Failed, |kept| kept.value);
        let value = read.or_last(last);
        *kept = Some(Kept {
            until: now + age,
            value: value.clone(),
        });
        value
    }
}

fn has_nothing(inputs: &Inputs) -> bool {
    let Inputs {
        price,
        bars,
        economy,
        onchain,
        etf_sessions,
        funding,
        options,
        headlines,
        prediction,
    } = inputs;
    price.has_failed()
        && bars.has_failed()
        && economy.has_failed()
        && onchain.has_failed()
        && etf_sessions.has_failed()
        && funding.has_failed()
        && options.has_failed()
        && headlines.has_failed()
        && prediction.has_failed()
}
