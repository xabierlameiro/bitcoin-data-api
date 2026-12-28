//! Flows and balances of the spot ETFs, and the liquidations of the day before.
//! Twice a day: the flows of a session are published hours after it ends.

use domain::calendar::{parse_day, utc_day};
use domain::collected::{EtfSnapshot, FUNDS, Liquidations, stamp};
use domain::etf::{Balances, Flows, Session, TICKERS, holdings, keep_flows, largest, value_at};
use domain::stored::{FlowSource, LastSession};
use jiff::Timestamp;
use reqwest::Client;
use sources::{SourceError, binance, coinalyze, cryptoetf};
use store::{Dynamo, Table};

use crate::keys::Keys;
use crate::{Item, Report};

pub struct Collected {
    pub balances: Result<Balances, SourceError>,
    pub session: Result<Session, SourceError>,
    /// The price when that session closed.
    pub close: Result<f64, SourceError>,
    pub price: Result<f64, SourceError>,
    pub liquidations: Result<Liquidations, SourceError>,
}

type Read<T> = Result<T, SourceError>;

async fn fetch_flows(client: &Client) -> (Read<Session>, Read<f64>) {
    let session = cryptoetf::fetch_session(client).await;
    let closes_at = session.as_ref().ok().and_then(Session::closes_at);
    let close = match closes_at {
        Some(moment) => binance::fetch_price_at(client, moment).await,
        None => Err(SourceError::Unusable("no closing time")),
    };
    (session, close)
}

/// The flows with the price at the close or, without it, the one the source values
/// the balances of that same day at.
fn flows(session: Session, close: Option<f64>, balances: Option<&Balances>) -> Option<Flows> {
    let same_day = |balances: &&Balances| {
        let newest = balances.funds.iter().map(|fund| fund.date).max();
        newest == Some(session.date)
    };
    let close = close.or_else(|| Some(balances.filter(same_day)?.price))?;
    Some(Flows { session, close })
}

pub async fn fetch(client: &Client, keys: &Keys, now: Timestamp) -> Collected {
    let (balances, (session, close), price, liquidations) = tokio::join!(
        cryptoetf::fetch_balances(client),
        fetch_flows(client),
        binance::fetch_price(client),
        coinalyze::fetch(client, keys.get("COINALYZE_API_KEY"), now),
    );
    Collected {
        balances,
        session,
        close,
        price,
        liquidations,
    }
}

/// The item to store, unless there is no balance, new or stored. Without flows it
/// is the last session again, with the balances of now: under the date of the run
/// it would hide that session from the next ones. `last` is None
/// when it could not be read: an item without some funds would then take the place
/// of the only one that has them. The second run of a day writes over the first
/// one, so it keeps the liquidations it cannot read.
pub fn item(
    collected: Collected,
    last: Option<Option<&LastSession>>,
    now: Timestamp,
    report: &mut Report,
) -> Result<Option<Item>, serde_json::Error> {
    let balances = report.kept("etf_balances", collected.balances);
    let session = report.kept("etf_flows", collected.session);
    let close = session
        .is_some()
        .then(|| report.kept("etf_close", collected.close))
        .flatten();
    if let Some(session) = session.as_ref().filter(|session| session.later_days > 1) {
        tracing::error!(date = %session.date, "a fund has not reported since");
        report.failed.push("etf_session");
    }
    let flows = session.and_then(|session| flows(session, close, balances.as_ref()));
    let price = report.kept("binance_spot", collected.price);
    let liquidations = report.kept("coinalyze", collected.liquidations);

    let before = last.flatten();
    let mut rows = holdings(
        balances.as_ref(),
        before.map_or(&[][..], |session| session.flows.as_slice()),
    );
    let incomplete = rows.len() < TICKERS.len();
    if rows.is_empty() || (incomplete && last.is_none()) {
        return Ok(None);
    }
    for row in rows.iter().filter(|row| row.is_carried()) {
        tracing::warn!(fund = row.fund, date = row.date, "last balance kept");
    }
    if incomplete {
        tracing::error!(funds = rows.len(), "the total leaves out some funds");
        report.failed.push("etf_total");
    }
    if let Some(price) = price {
        value_at(&mut rows, price);
    }
    let (date, total_net_flow_btc, total_net_flow_usd, flow_source_status) = match (&flows, before)
    {
        (Some(flows), _) => {
            flows.assign(&mut rows);
            let (day, dollars) = (flows.session.date.to_string(), flows.session.total);
            let bitcoins = flows.in_bitcoin(dollars);
            (day, bitcoins, dollars, FlowSource::Cryptoetf)
        }
        (None, Some(last)) => {
            keep_flows(&mut rows, &last.flows);
            let source = last.flow_source_status.unwrap_or(FlowSource::Unavailable);
            let (bitcoins, dollars) = (last.total_net_flow_btc, last.total_net_flow_usd);
            (last.date.clone(), bitcoins, dollars, source)
        }
        (None, None) => return Ok(None),
    };
    let (largest_inflow_fund, largest_outflow_fund) = largest(&rows);
    let liquidations = liquidations.or_else(|| {
        let of_today = |session: &&LastSession| {
            let collected_on = session.collected_on.as_deref().and_then(parse_day);
            session.date == date && collected_on == Some(utc_day(now))
        };
        let replaced = before.filter(of_today)?;
        Some(Liquidations {
            long: replaced.liquidations_long_24h_usd?,
            short: replaced.liquidations_short_24h_usd?,
        })
    });
    let snapshot = EtfSnapshot {
        entity: FUNDS,
        date,
        collected_on: stamp(now),
        total_net_flow_btc,
        total_net_flow_usd,
        total_holdings_btc: rows.iter().map(|row| row.total_holdings_btc).sum(),
        largest_inflow_fund,
        largest_outflow_fund,
        flows: rows,
        flow_source_status,
        liquidations_long_24h_usd: liquidations.map(|day| day.long),
        liquidations_short_24h_usd: liquidations.map(|day| day.short),
        liquidations_total_24h_usd: liquidations.map(|day| day.long + day.short),
    };
    // Kept for ever: one item for each session.
    Item::new(Table::Institutional, &snapshot, None).map(Some)
}

pub async fn run(
    client: &Client,
    keys: &Keys,
    store: &Dynamo,
) -> Result<Report, serde_json::Error> {
    let mut report = Report::default();
    let now = Timestamp::now();
    let (collected, last) = tokio::join!(fetch(client, keys, now), store.last_session());
    let last = report.kept("last_session", last);
    if let Some(item) = item(
        collected,
        last.as_ref().map(Option::as_ref),
        now,
        &mut report,
    )? {
        report.write(store, "institutional", &item).await;
    }
    Ok(report)
}
