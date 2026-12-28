//! The one figure no collector stores: it is read with the background data, once
//! an hour.

use std::time::Duration;

use domain::calendar::utc_day;
use domain::snapshot::Loaded;
use domain::stored::FearAndGreed;
use jiff::Timestamp;
use serde::Deserialize;

const URL: &str = "https://api.alternative.me/fng/?limit=1";
const TIMEOUT: Duration = Duration::from_secs(2);

const USER_AGENT: &str = concat!("bitcoin-data-api/", env!("CARGO_PKG_VERSION"));

pub fn client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .https_only(true)
        .build()
}

#[derive(Deserialize)]
struct Answer {
    data: Vec<Entry>,
}

/// Numbers arrive as text.
#[derive(Deserialize)]
struct Entry {
    value: String,
    timestamp: String,
}

fn parse(answer: &Answer) -> Option<FearAndGreed> {
    let entry = answer.data.first()?;
    Some(FearAndGreed {
        value: f64::from(
            entry
                .value
                .parse::<u8>()
                .ok()
                .filter(|value| *value <= 100)?,
        ),
        observed_on: utc_day(Timestamp::from_second(entry.timestamp.parse().ok()?).ok()?)
            .to_string(),
    })
}

pub async fn fetch(client: &reqwest::Client) -> Loaded<FearAndGreed> {
    let answer = async {
        client
            .get(URL)
            .timeout(TIMEOUT)
            .send()
            .await?
            .error_for_status()?
            .json::<Answer>()
            .await
    };
    match answer.await {
        Ok(answer) => parse(&answer).map_or(Loaded::Failed, Loaded::Found),
        Err(error) => {
            tracing::warn!(%error, "fear and greed not read");
            Loaded::Failed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(json: &str) -> Option<FearAndGreed> {
        parse(&serde_json::from_str(json).unwrap())
    }

    #[test]
    fn the_index_keeps_the_day_it_is_from() {
        let index = read(r#"{"data": [{"value": "12", "timestamp": "1797897600"}]}"#).unwrap();
        assert_eq!(index.value, 12.0);
        assert_eq!(index.observed_on, "2026-12-22");
    }

    #[test]
    fn an_answer_without_a_usable_figure_is_missing() {
        assert!(read(r#"{"data": []}"#).is_none());
        assert!(read(r#"{"data": [{"value": "?", "timestamp": "1"}]}"#).is_none());
        assert!(read(r#"{"data": [{"value": "101", "timestamp": "1"}]}"#).is_none());
    }
}
