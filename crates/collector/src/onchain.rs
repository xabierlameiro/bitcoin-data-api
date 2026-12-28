//! The network every hour: mempool, miners, exchange flows and valuation.

use std::collections::HashSet;

use domain::calendar::unbroken;
use domain::collected::{NETWORK, OnchainDay, OnchainSnapshot, stamp};
use domain::onchain::{hash_ribbon, mean_close, puell_multiple};
use domain::stored::{CoinmetricsStatus, ExchangeFlowStatus};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use reqwest::Client;
use sources::mempool_space::{self, Fees, HashRate, Mempool, Retarget, Rewards};
use sources::{SourceError, coingecko, coinmetrics};
use store::{Store, Table, expires_in_days};

use crate::keys::Keys;
use crate::{Item, Report, SNAPSHOT_DAYS, recent};

/// The longest of the two means.
const CLOSES: usize = 365;

/// What the upstreams answered. Without the mempool and its fees there is no
/// snapshot; anything else that fails costs its own figures.
pub struct Collected {
    pub mempool: Result<Mempool, SourceError>,
    pub fees: Result<Fees, SourceError>,
    pub hash_rate: Result<HashRate, SourceError>,
    pub retarget: Result<Retarget, SourceError>,
    pub daily_exahashes: Result<Vec<f64>, SourceError>,
    pub rewards: Result<Rewards, SourceError>,
    pub coinmetrics: Result<coinmetrics::Metrics, SourceError>,
    pub stablecoins: Result<coingecko::Stablecoins, SourceError>,
}

pub async fn fetch(client: &Client, keys: &Keys) -> Collected {
    let (mempool, fees, hash_rate, retarget, daily_exahashes, rewards, coinmetrics, stablecoins) = tokio::join!(
        mempool_space::fetch_mempool(client),
        mempool_space::fetch_fees(client),
        mempool_space::fetch_hash_rate(client),
        mempool_space::fetch_retarget(client),
        mempool_space::fetch_daily_exahashes(client),
        mempool_space::fetch_rewards(client),
        coinmetrics::fetch(client),
        coingecko::fetch_stablecoins(client, keys.get("COINGECKO_API_KEY")),
    );
    Collected {
        mempool,
        fees,
        hash_rate,
        retarget,
        daily_exahashes,
        rewards,
        coinmetrics,
        stablecoins,
    }
}

/// The item to store, unless the mempool or its fees failed. `closes` come
/// oldest first.
pub fn item(
    collected: Collected,
    closes: &[f64],
    now: Timestamp,
    report: &mut Report,
) -> Result<Option<Item>, serde_json::Error> {
    let mempool = report.kept("mempool", collected.mempool);
    let fees = report.kept("mempool_fees", collected.fees);
    let hash_rate = report.kept("hash_rate", collected.hash_rate);
    let retarget = report.kept("difficulty", collected.retarget);
    let daily_exahashes = report.kept("hash_rate_history", collected.daily_exahashes);
    let rewards = report.kept("miner_rewards", collected.rewards);
    let metrics = report.kept("coinmetrics", collected.coinmetrics);
    let stablecoins = report.kept("coingecko", collected.stablecoins);
    let (Some(mempool), Some(fees)) = (mempool, fees) else {
        return Ok(None);
    };

    let ribbon = daily_exahashes.and_then(|history| hash_ribbon(&history));
    // Enough to value a day's reward, and saves asking for the price again.
    let puell = rewards
        .zip(closes.last())
        .and_then(|(rewards, close)| puell_multiple(rewards.day_sats, *close, &rewards.year));
    let metrics = metrics.as_ref();
    if metrics.is_some_and(|metrics| metrics.is_flow_withheld) {
        tracing::warn!("exchange flows withheld: a day of the week is not plausible");
    }
    let snapshot = OnchainSnapshot {
        metric: NETWORK,
        timestamp: stamp(now),
        source: "mempool_space",
        pending_tx_count: mempool.count,
        total_fees_btc: mempool.total_fee / 1e8,
        mempool_size_mb: mempool.vsize / 1e6,
        min_fee_sat_vb: fees.minimum_fee,
        fee_rate_25th_percentile_sat_vb: fees.economy_fee,
        fee_rate_50th_percentile_sat_vb: fees.hour_fee,
        fee_rate_75th_percentile_sat_vb: fees.half_hour_fee,
        fee_rate_fastest_sat_vb: fees.fastest_fee,
        hash_rate_th_s: hash_rate.as_ref().map(|rate| rate.terahashes),
        difficulty: hash_rate.as_ref().map(|rate| rate.difficulty),
        difficulty_retarget_pct: retarget.as_ref().map(|retarget| retarget.change_pct),
        block_height: retarget.and_then(|retarget| retarget.block_height),
        hash_ribbon_sma_30: ribbon.as_ref().map(|ribbon| ribbon.sma_30),
        hash_ribbon_sma_60: ribbon.as_ref().map(|ribbon| ribbon.sma_60),
        hash_ribbon_signal: ribbon.map(|ribbon| ribbon.signal),
        puell_multiple: puell,
        mvrv: metrics.map(|metrics| metrics.mvrv),
        mvrv_z_score: metrics.and_then(|metrics| metrics.mvrv_deviation),
        exchange_reserve_btc: metrics.and_then(|metrics| metrics.reserve),
        exchange_netflow_24h_btc: metrics.and_then(|metrics| metrics.netflow_1d),
        exchange_netflow_7d_btc: metrics.and_then(|metrics| metrics.netflow_7d),
        exchange_flow_status: metrics.map(|metrics| {
            if metrics.is_flow_withheld {
                ExchangeFlowStatus::Withheld
            } else {
                ExchangeFlowStatus::Ok
            }
        }),
        coinmetrics_as_of: metrics.map(|metrics| metrics.as_of.clone()),
        coinmetrics_status: if metrics.is_some() {
            CoinmetricsStatus::Ok
        } else {
            CoinmetricsStatus::Unavailable
        },
        usdt_market_cap_usd: stablecoins.as_ref().map(|coins| coins.usdt_market_cap_usd),
        usdc_market_cap_usd: stablecoins.as_ref().map(|coins| coins.usdc_market_cap_usd),
        ssr: stablecoins.and_then(|coins| coins.supply_ratio),
        realized_price_sth_proxy: mean_close(closes, 90),
        realized_price_lth_proxy: mean_close(closes, CLOSES),
    };
    let expires = expires_in_days(now, SNAPSHOT_DAYS);
    Item::new(Table::Onchain, &snapshot, Some(expires)).map(Some)
}

/// The days of Coin Metrics that no snapshot has, as after an outage or on the
/// first run. A day already out of the history is left out.
pub fn missing_days(
    days: &[coinmetrics::Day],
    stored: &HashSet<Date>,
    now: Timestamp,
) -> Result<Vec<Item>, serde_json::Error> {
    let oldest = history_start(now);
    let ended = |day: &coinmetrics::Day| {
        let next = day.date.tomorrow().ok()?.to_zoned(TimeZone::UTC).ok()?;
        Some(next.timestamp() - SignedDuration::from_millis(1))
    };
    days.iter()
        .filter(|day| !stored.contains(&day.date))
        .filter_map(|day| Some((day, ended(day).filter(|at| *at > oldest)?)))
        .map(|(day, at)| {
            let row = OnchainDay {
                metric: NETWORK,
                timestamp: stamp(at),
                source: "coinmetrics",
                coinmetrics_as_of: day.date.to_string(),
                coinmetrics_status: CoinmetricsStatus::Ok,
                mvrv: day.mvrv,
                exchange_netflow_24h_btc: day.netflow,
                exchange_flow_status: match day.netflow {
                    Some(_) => ExchangeFlowStatus::Ok,
                    None => ExchangeFlowStatus::Withheld,
                },
                exchange_reserve_btc: day.reserve,
            };
            Item::new(
                Table::Onchain,
                &row,
                Some(expires_in_days(at, SNAPSHOT_DAYS)),
            )
        })
        .collect()
}

fn history_start(now: Timestamp) -> Timestamp {
    now - SignedDuration::from_hours(24 * SNAPSHOT_DAYS)
}

pub async fn run(client: &Client, keys: &Keys, store: &Store) -> Result<Report, serde_json::Error> {
    let mut report = Report::default();
    let now = Timestamp::now();
    let (collected, closes) = tokio::join!(fetch(client, keys), store.daily_closes(CLOSES));
    let closes = report.kept("daily_closes", closes).unwrap_or_default();
    let closes: Vec<f64> = unbroken(recent(&closes, now), |(day, _)| Some(*day))
        .iter()
        .map(|(_, close)| *close)
        .collect();
    let days = collected
        .coinmetrics
        .as_ref()
        .map_or_else(|_| Vec::new(), |metrics| metrics.days.clone());
    let Some(item) = item(collected, &closes, now, &mut report)? else {
        return Ok(report);
    };
    report.write(store, "onchain", &item).await;
    // After the snapshot: until there is one, a past day would pass for the newest.
    if report.written.is_empty() {
        return Ok(report);
    }
    let stored = store.valued_days(stamp(history_start(now))).await;
    if let Some(stored) = report.kept("valued_days", stored) {
        let missing = missing_days(&days, &stored, now)?;
        let missing: Vec<_> = missing
            .into_iter()
            .map(|item| ("onchain_history", item))
            .collect();
        report.write_all(store, &missing).await;
    }
    Ok(report)
}
