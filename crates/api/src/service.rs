//! Builds the document and keeps it for a moment, so a burst of visits costs one
//! round of reads.

use axum::body::Bytes;
use domain::snapshot::{self, Background, Inputs, Loaded, Snapshot};
use jiff::{SignedDuration, Timestamp};
use store::Store;
use tokio::sync::Mutex;

use crate::fear_and_greed;

const DOCUMENT_AGE: SignedDuration = SignedDuration::from_secs(30);
/// Three months of hourly items are some megabytes, and change once an hour.
const BACKGROUND_AGE: SignedDuration = SignedDuration::from_hours(1);
/// Incomplete background data is asked for again sooner.
const PARTIAL_BACKGROUND_AGE: SignedDuration = SignedDuration::from_mins(2);

/// Wall-clock time on purpose: a monotonic clock may stop while Lambda keeps the
/// process frozen between requests.
struct Kept<T> {
    until: Timestamp,
    value: T,
}

pub struct Service {
    store: Store,
    /// Absent when serving a fixture, which must not depend on the network.
    http: Option<reqwest::Client>,
    clock: fn() -> Timestamp,
    document: Mutex<Option<Kept<Bytes>>>,
    background: Mutex<Option<Kept<Background>>>,
}

impl Service {
    pub fn new(store: Store, http: Option<reqwest::Client>) -> Self {
        Self::at(store, http, Timestamp::now)
    }

    /// With a clock of its own, for fixtures that belong to a given day.
    pub fn at(store: Store, http: Option<reqwest::Client>, clock: fn() -> Timestamp) -> Self {
        Self {
            store,
            http,
            clock,
            document: Mutex::new(None),
            background: Mutex::new(None),
        }
    }

    /// `None` when nothing at all could be read.
    pub async fn snapshot(&self) -> Option<Bytes> {
        let now = (self.clock)();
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
        let mut background = self.background.lock().await;
        let is_fresh = background.as_ref().is_some_and(|kept| kept.until > now);
        let inputs = if is_fresh {
            self.store.inputs().await
        } else {
            let (inputs, loaded) = tokio::join!(self.store.inputs(), self.load_background(now));
            let age = if is_complete(&loaded) {
                BACKGROUND_AGE
            } else {
                PARTIAL_BACKGROUND_AGE
            };
            *background = Some(Kept {
                until: now + age,
                value: loaded,
            });
            inputs
        };
        if has_nothing(&inputs) {
            return None;
        }
        let background = background.as_ref()?;
        Some(snapshot::build(&inputs, &background.value, now))
    }

    async fn load_background(&self, now: Timestamp) -> Background {
        let fear_and_greed = async {
            match &self.http {
                Some(client) => fear_and_greed::fetch(client).await,
                None => Loaded::Failed,
            }
        };
        let (background, fear_and_greed) = tokio::join!(self.store.background(now), fear_and_greed);
        Background {
            fear_and_greed,
            ..background
        }
    }
}

fn is_complete(background: &Background) -> bool {
    let Background {
        economy,
        onchain,
        funding,
        predictions,
        fear_and_greed,
    } = background;
    !(economy.has_failed()
        || onchain.has_failed()
        || funding.has_failed()
        || predictions.has_failed()
        || fear_and_greed.has_failed())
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
