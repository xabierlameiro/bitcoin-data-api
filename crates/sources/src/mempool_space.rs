//! The mempool, the fees and what miners are doing. No key.

use domain::indicators::round2;
use domain::onchain::RewardPoint;
use reqwest::Client;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::{SourceError, answer};

const BASE_URL: &str = "https://mempool.space/api";
/// Hash rates arrive in H/s, too large for a double to hold exactly.
const HASHES_PER_EXAHASH: f64 = 1e18;
const HASHES_PER_TERAHASH: f64 = 1e12;

async fn get<T: DeserializeOwned>(client: &Client, path: &str) -> Result<T, SourceError> {
    answer(client.get(format!("{BASE_URL}{path}"))).await
}

#[derive(Debug, Deserialize)]
pub struct Mempool {
    /// Transactions waiting.
    pub count: u64,
    /// Virtual bytes.
    pub vsize: f64,
    /// Satoshis.
    pub total_fee: f64,
}

impl Mempool {
    pub fn checked(self) -> Result<Self, SourceError> {
        if self.vsize >= 0.0 && self.total_fee >= 0.0 {
            Ok(self)
        } else {
            Err(SourceError::Unusable("negative size or fees"))
        }
    }
}

pub async fn fetch_mempool(client: &Client) -> Result<Mempool, SourceError> {
    get::<Mempool>(client, "/mempool").await?.checked()
}

/// Satoshis per virtual byte.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fees {
    pub fastest_fee: f64,
    pub half_hour_fee: f64,
    pub hour_fee: f64,
    pub economy_fee: f64,
    pub minimum_fee: f64,
}

impl Fees {
    pub fn checked(self) -> Result<Self, SourceError> {
        let fees = [
            self.fastest_fee,
            self.half_hour_fee,
            self.hour_fee,
            self.economy_fee,
            self.minimum_fee,
        ];
        if fees.iter().all(|fee| *fee > 0.0) {
            Ok(self)
        } else {
            Err(SourceError::Unusable("a fee is not positive"))
        }
    }
}

/// `precise`, because `recommended` rounds everything below 1 up to 1.
pub async fn fetch_fees(client: &Client) -> Result<Fees, SourceError> {
    get::<Fees>(client, "/v1/fees/precise").await?.checked()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentHashRate {
    current_hashrate: f64,
    current_difficulty: f64,
}

pub struct HashRate {
    pub terahashes: f64,
    pub difficulty: f64,
}

pub fn hash_rate(current: &CurrentHashRate) -> Result<HashRate, SourceError> {
    if current.current_hashrate <= 0.0 || current.current_difficulty <= 0.0 {
        return Err(SourceError::Unusable("hash rate not positive"));
    }
    Ok(HashRate {
        terahashes: current.current_hashrate / HASHES_PER_TERAHASH,
        difficulty: current.current_difficulty,
    })
}

pub async fn fetch_hash_rate(client: &Client) -> Result<HashRate, SourceError> {
    hash_rate(&get(client, "/v1/mining/hashrate/3d").await?)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Adjustment {
    difficulty_change: f64,
    remaining_blocks: Option<u64>,
    next_retarget_height: Option<u64>,
}

#[derive(Debug, PartialEq)]
pub struct Retarget {
    pub change_pct: f64,
    /// Of the last block: the retarget's height less the blocks to it.
    pub block_height: Option<u64>,
}

pub fn retarget(adjustment: &Adjustment) -> Retarget {
    let height = adjustment
        .next_retarget_height
        .zip(adjustment.remaining_blocks)
        .and_then(|(next, remaining)| next.checked_sub(remaining));
    Retarget {
        change_pct: round2(adjustment.difficulty_change),
        block_height: height.filter(|height| *height > 0),
    }
}

pub async fn fetch_retarget(client: &Client) -> Result<Retarget, SourceError> {
    Ok(retarget(&get(client, "/v1/difficulty-adjustment").await?))
}

#[derive(Debug, Deserialize)]
pub struct HashRateHistory {
    hashrates: Vec<HashRatePoint>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HashRatePoint {
    avg_hashrate: f64,
}

/// Exahashes a day, oldest first.
pub fn daily_exahashes(history: &HashRateHistory) -> Vec<f64> {
    history
        .hashrates
        .iter()
        .map(|point| point.avg_hashrate / HASHES_PER_EXAHASH)
        .collect()
}

pub async fn fetch_daily_exahashes(client: &Client) -> Result<Vec<f64>, SourceError> {
    Ok(daily_exahashes(
        &get(client, "/v1/mining/hashrate/1y").await?,
    ))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewardStats {
    total_reward: String,
}

#[derive(Debug, Deserialize)]
pub struct RewardBucket {
    #[serde(rename = "avgRewards")]
    avg_rewards: f64,
    #[serde(rename = "USD")]
    usd: f64,
}

pub struct Rewards {
    /// Of the last 144 blocks, in satoshis.
    pub day_sats: f64,
    pub year: Vec<RewardPoint>,
}

pub fn rewards(day: &RewardStats, year: &[RewardBucket]) -> Result<Rewards, SourceError> {
    let day_sats = day
        .total_reward
        .parse()
        .ok()
        .filter(|sats: &f64| sats.is_finite())
        .ok_or(SourceError::Unusable("the day's reward is not a number"))?;
    if year
        .iter()
        .any(|point| point.avg_rewards <= 0.0 || point.usd <= 0.0)
    {
        return Err(SourceError::Unusable("a reward or price not positive"));
    }
    let year = year
        .iter()
        .map(|point| RewardPoint {
            sats: point.avg_rewards,
            price_usd: point.usd,
        })
        .collect();
    Ok(Rewards { day_sats, year })
}

/// The first route takes a block count but answers with 144 whatever it is, so
/// the year has to come from the second.
pub async fn fetch_rewards(client: &Client) -> Result<Rewards, SourceError> {
    let (day, year) = tokio::try_join!(
        get::<RewardStats>(client, "/v1/mining/reward-stats/144"),
        get::<Vec<RewardBucket>>(client, "/v1/mining/blocks/rewards/1y"),
    )?;
    rewards(&day, &year)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read<T: DeserializeOwned>(json: &str) -> T {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn the_height_needs_both_of_its_terms() {
        let height = |json| retarget(&read(json)).block_height;
        assert_eq!(
            height(
                r#"{"difficultyChange": -5, "remainingBlocks": 576, "nextRetargetHeight": 981792}"#
            ),
            Some(981_216)
        );
        assert_eq!(
            height(r#"{"difficultyChange": -5, "remainingBlocks": 576}"#),
            None
        );
        assert_eq!(
            height(r#"{"difficultyChange": -5, "remainingBlocks": 9, "nextRetargetHeight": 9}"#),
            None
        );
    }

    #[test]
    fn a_size_with_decimals_does_not_cost_the_snapshot() {
        let mempool = |size: &str| {
            read::<Mempool>(&format!(
                r#"{{"count": 3, "vsize": {size}, "total_fee": 7}}"#
            ))
            .checked()
        };
        assert_eq!(mempool("1234.5").unwrap().vsize, 1234.5);
        assert!(mempool("-1").is_err());
    }

    #[test]
    fn fees_below_one_are_kept() {
        let fees = |minimum: &str| {
            read::<Fees>(&format!(
                r#"{{"fastestFee": 1, "halfHourFee": 0.5, "hourFee": 0.201,
                    "economyFee": 0.2, "minimumFee": {minimum}}}"#
            ))
            .checked()
        };
        assert_eq!(fees("0.1").unwrap().minimum_fee, 0.1);
        assert!(fees("0").is_err());
    }

    #[test]
    fn a_hash_rate_past_64_bits_is_read() {
        let current: CurrentHashRate =
            read(r#"{"currentHashrate": 866108764234209300000, "currentDifficulty": 1.5}"#);
        assert_eq!(
            hash_rate(&current).unwrap().terahashes,
            866_108_764.234_209_3
        );
    }
}
