//! What the Federal Reserve leaves in the market: its assets, less the cash
//! parked with it overnight, less the Treasury's account.

use jiff::ToSpan;
use jiff::civil::Date;

use crate::collected::FedLiquidity;
use crate::indicators::round2;

/// The assets are the level of a Wednesday; the account, the mean of the week
/// that ends that day. In millions, as published.
#[derive(Debug, Clone, PartialEq)]
pub struct WeeklyBalance {
    pub as_of: Date,
    pub assets: f64,
    pub assets_change: f64,
    pub treasury_cash: f64,
    pub treasury_cash_change: f64,
}

/// `reverse_repo` in billions, in any order. All of it is read on the date of
/// the weekly release, so a fresher figure for one of the three does not pass
/// for a move of the total.
pub fn net_liquidity(week: &WeeklyBalance, reverse_repo: &[(Date, f64)]) -> Option<FedLiquidity> {
    let parked = |day: Date| {
        reverse_repo
            .iter()
            .filter(|(date, _)| *date <= day)
            .max_by_key(|(date, _)| *date)
            .map(|(_, billions)| *billions)
    };
    let net = |assets: f64, parked: f64, cash: f64| round2(assets / 1e3 - parked - cash / 1e3);

    let now = parked(week.as_of)?;
    let level = net(week.assets, now, week.treasury_cash);
    let change = parked(week.as_of.checked_sub(7.days()).ok()?).map(|before| {
        let previous = net(
            week.assets - week.assets_change,
            before,
            week.treasury_cash - week.treasury_cash_change,
        );
        (round2(level - previous), previous)
    });
    Some(FedLiquidity {
        fed_balance_sheet_bil: round2(week.assets / 1e3),
        reverse_repo_bil: now,
        tga_bil: round2(week.treasury_cash / 1e3),
        net_liquidity_bil: level,
        change_7d_bil: change.map(|(change, _)| change),
        change_7d_pct: change
            .filter(|(_, previous)| *previous != 0.0)
            .map(|(change, previous)| round2(change / previous.abs() * 100.0)),
        as_of_date: week.as_of.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn week() -> WeeklyBalance {
        WeeklyBalance {
            as_of: date(2026, 12, 16),
            assets: 6_000_000.0,
            assets_change: 5_000.0,
            treasury_cash: 800_000.0,
            treasury_cash_change: -10_000.0,
        }
    }

    #[test]
    fn both_ends_are_read_on_the_dates_of_the_release() {
        let reading = net_liquidity(
            &week(),
            &[
                (date(2026, 12, 17), 90.0),
                (date(2026, 12, 16), 10.0),
                (date(2026, 12, 8), 2.0),
            ],
        )
        .unwrap();
        assert_eq!(reading.net_liquidity_bil, 5_190.0);
        // 6000 - 10 - 800 against 5995 - 2 - 810.
        assert_eq!(reading.change_7d_bil, Some(7.0));
        assert_eq!(reading.change_7d_pct, Some(0.14));
        assert_eq!(reading.as_of_date, "2026-12-16");
    }

    #[test]
    fn without_the_week_before_there_is_no_change() {
        let reading = net_liquidity(&week(), &[(date(2026, 12, 15), 10.0)]).unwrap();
        assert_eq!(reading.reverse_repo_bil, 10.0);
        assert_eq!(reading.change_7d_bil, None);
        assert_eq!(net_liquidity(&week(), &[(date(2026, 12, 17), 1.0)]), None);
    }
}
