//! Spot Bitcoin ETFs: the bitcoin each one holds and the money in and out of it.

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::Date;

use crate::calendar::{days_between, parse_day};
use crate::indicators::round2;
use crate::stored::{EtfFund, EtfSession};

/// Every fund in the total, in the order it is stored. One that closes has to be
/// taken out by hand: until then its last balance is kept.
pub const TICKERS: [&str; 12] = [
    "IBIT", "FBTC", "BITB", "TBIT", "GBTC", "BTC", "BTCO", "EZBC", "BRRR", "HODL", "BTCW", "MSBT",
];

const REPORTED: &str = "cryptoetf_reported";
const ESTIMATED: &str = "cryptoetf_estimated";
/// Ends the source of a balance that could not be read again.
const CARRIED: &str = "+carried";

impl EtfFund {
    pub fn is_carried(&self) -> bool {
        self.source.ends_with(CARRIED)
    }

    /// Worked out from the net assets, for a fund that does not publish its coins.
    pub fn is_estimated(&self) -> bool {
        self.source.trim_end_matches(CARRIED) == ESTIMATED
    }
}

/// 21Shares renamed ARKB on 2026-12-14; older items and some sources keep the old
/// ticker.
pub fn current_ticker(ticker: &str) -> String {
    match ticker.to_uppercase().as_str() {
        "ARKB" => "TBIT".to_owned(),
        ticker => ticker.to_owned(),
    }
}

/// What a fund holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Holding {
    pub fund: String,
    pub date: Date,
    pub btc: f64,
    pub estimated: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Balances {
    pub funds: Vec<Holding>,
    /// The one the source values them at.
    pub price: f64,
}

/// A row for each fund, with no flow yet. One that was not read keeps the last
/// balance stored, with its date: a total without some of the funds would look
/// like one with all of them.
pub fn holdings(read: Option<&Balances>, stored: &[EtfFund]) -> Vec<EtfFund> {
    let new = |ticker: &str| {
        let read = read?;
        let holding = read.funds.iter().find(|holding| holding.fund == ticker)?;
        let source = if holding.estimated {
            ESTIMATED
        } else {
            REPORTED
        };
        Some(EtfFund {
            fund: ticker.to_owned(),
            date: holding.date.to_string(),
            net_flow_btc: 0.0,
            net_flow_usd: 0.0,
            total_holdings_btc: holding.btc.round(),
            total_aum_usd: (holding.btc * read.price).round(),
            source: source.to_owned(),
        })
    };
    let last = |ticker: &str| {
        let row = stored
            .iter()
            .find(|row| row.ticker() == ticker && row.total_holdings_btc > 0.0)?;
        Some(EtfFund {
            fund: ticker.to_owned(),
            net_flow_btc: 0.0,
            net_flow_usd: 0.0,
            source: format!("{}{CARRIED}", row.source.trim_end_matches(CARRIED)),
            ..row.clone()
        })
    };
    TICKERS
        .into_iter()
        .filter_map(|ticker| new(ticker).or_else(|| last(ticker)))
        .collect()
}

/// Every balance at the same price: each source values its own at another hour.
pub fn value_at(rows: &mut [EtfFund], price: f64) {
    for row in rows {
        row.total_aum_usd = (row.total_holdings_btc * price).round();
    }
}

/// The money in and out in a trading session, in dollars.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub date: Date,
    pub total: f64,
    pub funds: BTreeMap<String, f64>,
    /// Newer ones that some fund has not reported yet. One is usual.
    pub later_days: usize,
}

impl Session {
    /// When New York closes, which is when the funds are valued. On the three
    /// short sessions of a year it is three hours late.
    pub fn closes_at(&self) -> Option<Timestamp> {
        let close = self.date.at(16, 0, 0, 0).in_tz("America/New_York").ok()?;
        Some(close.timestamp())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Flows {
    pub session: Session,
    /// The price at the close, to give the flows in bitcoin. The one of the end of
    /// the UTC day was 6.5% away on 2026-12-04.
    pub close: f64,
}

impl Flows {
    pub fn in_bitcoin(&self, dollars: f64) -> f64 {
        round2(dollars / self.close)
    }

    pub fn assign(&self, rows: &mut [EtfFund]) {
        for row in rows {
            if let Some(dollars) = self.session.funds.get(&row.fund) {
                row.net_flow_usd = *dollars;
                row.net_flow_btc = self.in_bitcoin(*dollars);
            }
        }
    }
}

/// The funds with the most money in and the most out. None if no money moved that
/// way; the first one if two are equal.
pub fn largest(rows: &[EtfFund]) -> (Option<String>, Option<String>) {
    let furthest = |sign: f64| {
        rows.iter()
            .filter(|row| row.net_flow_usd * sign > 0.0)
            .rev()
            .max_by(|one, other| (one.net_flow_usd * sign).total_cmp(&(other.net_flow_usd * sign)))
            .map(|row| row.fund.clone())
    };
    (furthest(1.0), furthest(-1.0))
}

/// Puts back the flows of a session already stored.
pub fn keep_flows(rows: &mut [EtfFund], stored: &[EtfFund]) {
    for row in rows {
        if let Some(before) = stored.iter().find(|fund| fund.ticker() == row.ticker()) {
            row.net_flow_usd = before.net_flow_usd;
            row.net_flow_btc = before.net_flow_btc;
        }
    }
}

/// Net flow over the seven days up to the newest session that has one, with the
/// date of that session. Counted in days, not rows: seven sessions span nine days.
/// Sessions come oldest first. None if some of the week is missing.
pub fn week_flow(sessions: &[EtfSession]) -> Option<(&str, f64)> {
    /// At most five sessions fall in a week; two more cover late ones.
    const ROWS: usize = 7;
    /// Any seven days have five weekdays, and at most one is a market holiday.
    const SESSIONS: usize = 4;
    // The newest first, because the last digit of a sum depends on the order.
    let with_flow = sessions
        .iter()
        .rev()
        .take(ROWS)
        .filter(|session| session.has_flow());
    let newest = with_flow.clone().next()?.date.as_str();
    let week = with_flow.filter(|session| {
        let age = parse_day(newest).zip(parse_day(&session.date));
        age.is_some_and(|(newest, day)| days_between(day, newest) < 7)
    });
    let is_whole = week.clone().count() >= SESSIONS;
    is_whole.then(|| (newest, week.map(|session| session.total_net_flow_btc).sum()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stored::FlowSource;

    fn stored(fund: &str, date: &str, btc: f64, source: &str) -> EtfFund {
        EtfFund {
            fund: fund.to_owned(),
            date: date.to_owned(),
            net_flow_btc: 1.0,
            net_flow_usd: 9.0,
            total_holdings_btc: btc,
            total_aum_usd: 1.0,
            source: source.to_owned(),
        }
    }

    #[test]
    fn a_week_with_sessions_missing_has_no_flow() {
        let sessions = |days: &[&str]| -> Vec<EtfSession> {
            days.iter()
                .map(|day| EtfSession {
                    date: (*day).to_owned(),
                    total_net_flow_btc: 1.0,
                    total_net_flow_usd: 1.0,
                    total_holdings_btc: 1.0,
                    flows: Vec::new(),
                    flow_source_status: Some(FlowSource::Cryptoetf),
                    collected_on: None,
                    liquidations_long_24h_usd: None,
                    liquidations_short_24h_usd: None,
                    liquidations_total_24h_usd: None,
                })
                .collect()
        };
        let flow = |days: &[&str]| week_flow(&sessions(days)).map(|(_, flow)| flow);
        // A new deployment, and two sessions that were not collected.
        assert_eq!(flow(&["2026-12-18"]), None);
        assert_eq!(
            flow(&["2026-12-11", "2026-12-14", "2026-12-17", "2026-12-18"]),
            None
        );
        // A holiday on Friday the 25th.
        let christmas = ["2026-12-22", "2026-12-23", "2026-12-24", "2026-12-28"];
        assert_eq!(flow(&christmas), Some(4.0));
    }

    #[test]
    fn a_fund_that_is_not_read_keeps_its_last_balance_and_date() {
        let holding = |fund: &str, btc, estimated| Holding {
            fund: fund.to_owned(),
            date: "2026-12-21".parse().unwrap(),
            btc,
            estimated,
        };
        let read = Balances {
            funds: vec![
                holding("FBTC", 167_816.4, true),
                holding("IBIT", 698_460.8, false),
                holding("OBTC", 657.0, false),
            ],
            price: 2.0,
        };
        let before = [
            stored("IBIT", "2026-12-18", 700_000.0, REPORTED),
            stored("ARKB", "2026-12-15", 27_096.0, "ark_holdings_csv+carried"),
            stored("GBTC", "2026-12-18", 0.0, ESTIMATED),
            stored("BTCW", "2026-12-18", 5.0, ESTIMATED),
        ];
        let rows = holdings(Some(&read), &before);
        let seen: Vec<_> = rows
            .iter()
            .map(|row| {
                assert_eq!((row.net_flow_usd, row.net_flow_btc), (0.0, 0.0));
                (
                    row.fund.as_str(),
                    row.date.as_str(),
                    row.total_holdings_btc,
                    row.source.as_str(),
                    row.is_estimated(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("IBIT", "2026-12-21", 698_461.0, REPORTED, false),
                ("FBTC", "2026-12-21", 167_816.0, ESTIMATED, true),
                (
                    "TBIT",
                    "2026-12-15",
                    27_096.0,
                    "ark_holdings_csv+carried",
                    false
                ),
                (
                    "BTCW",
                    "2026-12-18",
                    5.0,
                    "cryptoetf_estimated+carried",
                    true
                ),
            ]
        );
        assert_eq!(rows[0].total_aum_usd, 1_396_922.0);
        assert!(holdings(None, &[]).is_empty());
    }

    #[test]
    fn new_york_closes_an_hour_earlier_in_summer() {
        let closes = |date: &str| {
            let session = Session {
                date: date.parse().unwrap(),
                total: 0.0,
                funds: BTreeMap::new(),
                later_days: 0,
            };
            session.closes_at().unwrap().to_string()
        };
        assert_eq!(closes("2026-12-21"), "2026-12-21T21:00:00Z");
        assert_eq!(closes("2026-07-01"), "2026-07-01T20:00:00Z");
    }

    #[test]
    fn balances_are_valued_at_one_price() {
        let mut rows = [
            stored("IBIT", "2026-12-21", 3.0, ""),
            stored("GBTC", "2026-12-21", 2.0, ""),
        ];
        value_at(&mut rows, 10.5);
        assert_eq!(rows.map(|row| row.total_aum_usd), [32.0, 21.0]);
    }

    #[test]
    fn the_largest_flows_are_the_furthest_from_zero() {
        let rows = |flows: &[(&str, f64)]| -> Vec<EtfFund> {
            flows
                .iter()
                .map(|(fund, usd)| EtfFund {
                    net_flow_usd: *usd,
                    ..stored(fund, "2026-12-21", 1.0, "")
                })
                .collect()
        };
        let named = |fund: &str| Some(fund.to_owned());
        let both = rows(&[("A", 1.0), ("B", 5.0), ("C", 5.0), ("D", -1.0), ("E", -2.0)]);
        assert_eq!(largest(&both), (named("B"), named("E")));
        assert_eq!(
            largest(&rows(&[("A", 0.0), ("B", 5.0)])),
            (named("B"), None)
        );
    }
}
