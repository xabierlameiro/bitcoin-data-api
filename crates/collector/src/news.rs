//! Headlines and what a model makes of them, every ten minutes.

use std::collections::{HashMap, HashSet};

use domain::headlines::{Article, Classification, NewsItem, Score, outlets};
use futures_util::future::try_join_all;
use jiff::{SignedDuration, Timestamp};
use reqwest::Client;
use serde_json::Value;
use sources::gdelt;
use store::{ReadError, Store, Table, expires_in_days};
use uuid::Uuid;

use crate::classifier::Classifier;
use crate::{Item, Report};

/// Only the newest are shown.
const KEPT_DAYS: i64 = 30;
/// An article is three days old at most when it is found, and is read again later.
const LOOKED_BACK: SignedDuration = SignedDuration::from_hours(4 * 24);
/// How long a headline without its classification is asked again.
const ASKED_AGAIN: SignedDuration = SignedDuration::from_hours(2);

/// A headline that is not in the table as it should be.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub item: NewsItem,
    /// The table has it like this already, only without its classification.
    stored: bool,
}

/// The headlines that need something: new, or still without classification. An
/// outlet that publishes a title again, or moves an article, does not repeat it.
pub fn drafts(articles: Vec<Article>, stored: &[Value], now: Timestamp) -> Vec<Draft> {
    let stored: Vec<NewsItem> = stored.iter().filter_map(stored_item).collect();
    let mut known: HashSet<(String, String)> = HashSet::new();
    let mut taken: HashSet<(String, String)> = HashSet::new();
    for item in &stored {
        known.insert((item.source_name.clone(), item.title.clone()));
        known.insert((item.source_name.clone(), item.source_url.clone()));
        taken.insert((item.source_name.clone(), item.published_at.clone()));
    }

    let mut drafts: Vec<Draft> = stored
        .into_iter()
        .filter(|item| {
            let fetched = item.fetched_at.parse::<Timestamp>();
            item.classification.is_none()
                && fetched.is_ok_and(|at| now.duration_since(at) <= ASKED_AGAIN)
        })
        .map(|item| Draft { item, stored: true })
        .collect();
    for article in articles {
        let publisher = article.publisher.to_owned();
        let is_new_title = known.insert((publisher.clone(), article.title.clone()));
        let is_new_url = known.insert((publisher.clone(), article.url.clone()));
        if !(is_new_title && is_new_url) {
            continue;
        }
        // The table has room for one headline of an outlet at each instant.
        let mut published = article.published_at;
        while !taken.insert((publisher.clone(), format!("{published:.3}"))) {
            published += SignedDuration::from_millis(1);
        }
        let published_at = format!("{published:.3}");
        let item = NewsItem {
            id: id(&publisher, &published_at),
            title: article.title,
            source_name: publisher,
            source_url: article.url,
            published_at,
            fetched_at: format!("{now:.3}"),
            tags: vec!["BTC".to_owned()],
            language: "en".to_owned(),
            classification: None,
        };
        drafts.push(Draft {
            item,
            stored: false,
        });
    }
    drafts
}

/// A classification that cannot be read is as if it was not there.
fn stored_item(stored: &Value) -> Option<NewsItem> {
    let mut stored = stored.clone();
    let known = stored
        .get("classification")
        .and_then(|known| serde_json::from_value::<Classification>(known.clone()).ok());
    if !known.is_some_and(|known| known.score.is_valid()) {
        stored.as_object_mut()?.remove("classification");
    }
    serde_json::from_value(stored).ok()
}

/// The same for a headline in every run: from the key it has in the table.
fn id(publisher: &str, published_at: &str) -> String {
    let key = format!("{publisher} {published_at}");
    Uuid::new_v5(&Uuid::NAMESPACE_URL, key.as_bytes()).to_string()
}

/// The items to store. A headline the model did not score is stored without it,
/// unless it is there already.
pub fn items(
    drafts: Vec<Draft>,
    mut scores: HashMap<String, Score>,
    model_id: &str,
    now: Timestamp,
) -> Result<Vec<Item>, serde_json::Error> {
    let expires = Some(expires_in_days(now, KEPT_DAYS));
    drafts
        .into_iter()
        .filter_map(|Draft { mut item, stored }| {
            if item.classification.is_none() {
                item.classification = scores.remove(&item.id).map(|score| Classification {
                    score,
                    model_id: model_id.to_owned(),
                    classified_at: format!("{now:.3}"),
                });
            }
            (!stored || item.classification.is_some())
                .then(|| Item::new(Table::News, &item, expires))
        })
        .collect()
}

pub async fn run(
    client: &Client,
    classifier: Option<&Classifier>,
    store: &Store,
) -> Result<Report, serde_json::Error> {
    let mut report = Report::default();
    let model_id = classifier.map_or("", |classifier| classifier.model.id.as_str());
    let now = Timestamp::now();
    // Without knowing what is there, a headline could be repeated.
    let stored = stored(store, now - LOOKED_BACK).await;
    let Some(stored) = report.kept("stored_headlines", stored) else {
        return Ok(report);
    };
    let articles = report.kept("gdelt", gdelt::fetch(client).await);

    // Without new ones there can be some left to classify.
    let drafts = drafts(articles.unwrap_or_default(), &stored, now);
    let unclassified: Vec<&NewsItem> = drafts
        .iter()
        .map(|draft| &draft.item)
        .filter(|item| item.classification.is_none())
        .collect();
    let (scores, result) = match classifier {
        Some(classifier) => classifier.classify(&unclassified).await,
        None => (HashMap::new(), Ok(())),
    };
    report.kept("classifier", result);
    tracing::info!(
        pending = unclassified.len(),
        classified = scores.len(),
        "headlines read"
    );
    for item in items(drafts, scores, model_id, Timestamp::now())? {
        report.write(store, "headlines", &item).await;
    }
    report.written.dedup();
    report.failed.dedup();
    Ok(report)
}

async fn stored(store: &Store, since: Timestamp) -> Result<Vec<Value>, ReadError> {
    let since = format!("{since:.3}");
    let of = |publisher| store.headlines_since(publisher, since.clone());
    let pages = try_join_all(outlets().into_iter().map(of)).await?;
    Ok(pages.into_iter().flatten().collect())
}
