//! Two releases that are only published as pages: H.4.1, the balance sheet of
//! every Thursday, and H.6, the money supply of every month. A page that is not
//! laid out as expected gives no figure, never one from another row.

use domain::collected::MoneySupply;
use domain::liquidity::WeeklyBalance;
use jiff::ToSpan;
use jiff::civil::Date;
use reqwest::Client;

use crate::html::{number, tables};
use crate::{SourceError, page};

const BASE_URL: &str = "https://www.federalreserve.gov/releases";

type Rows = [Vec<String>];

fn cell(rows: &Rows, row: usize, column: usize) -> &str {
    rows.get(row)
        .and_then(|row| row.get(column))
        .map_or("", String::as_str)
}

/// `Dec 16, 2026`, after what the header says before it.
fn date_after(text: &str, label: &str) -> Option<Date> {
    Date::strptime("%b %d, %Y", text.strip_prefix(label)?.trim()).ok()
}

/// The figure and its change in a week, from the only row with that name.
fn figures(rows: &Rows, name: &str, column: usize) -> Option<(f64, f64)> {
    let mut named = rows
        .iter()
        .filter(|row| row.first().is_some_and(|first| first == name));
    let (row, None) = (named.next()?, named.next()) else {
        return None;
    };
    Some((number(row.get(column)?)?, number(row.get(column + 1)?)?))
}

/// The account of the Treasury also has its level of the Wednesday, further down
/// the page. The mean of the week is the one FRED carries, and the one stored so
/// far.
pub fn weekly_balance(release: &str) -> Result<WeeklyBalance, SourceError> {
    let tables = tables(release);
    let cash = tables.iter().find_map(|rows| {
        if cell(rows, 0, 1) != "Averages of daily figures" {
            return None;
        }
        let as_of = date_after(cell(rows, 1, 0), "Week ended")?;
        let before = date_after(cell(rows, 2, 0), "")?;
        Some((
            as_of,
            before,
            figures(rows, "U.S. Treasury, General Account", 1)?,
        ))
    });
    let assets = tables.iter().find_map(|rows| {
        if cell(rows, 0, 1) != "Eliminations from consolidation" {
            return None;
        }
        let as_of = date_after(cell(rows, 0, 2), "Wednesday")?;
        let before = date_after(cell(rows, 2, 0), "")?;
        Some((as_of, before, figures(rows, "Total assets", 2)?))
    });
    let (Some(cash), Some(assets)) = (cash, assets) else {
        return Err(SourceError::Unusable("H.4.1 has another layout"));
    };
    let (as_of, before, (treasury_cash, treasury_cash_change)) = cash;
    let (assets_as_of, assets_before, (assets, assets_change)) = assets;
    if (as_of, before) != (assets_as_of, assets_before)
        || before.checked_add(7.days()).ok() != Some(as_of)
    {
        return Err(SourceError::Unusable("H.4.1 does not compare two weeks"));
    }
    if assets <= 0.0 || treasury_cash < 0.0 {
        return Err(SourceError::Unusable("a balance is negative"));
    }
    Ok(WeeklyBalance {
        as_of,
        assets,
        assets_change,
        treasury_cash,
        treasury_cash_change,
    })
}

/// `Sept. 2026`, `May 2026`.
fn month(text: &str) -> Option<Date> {
    let (name, year) = text.split_once(' ')?;
    Date::strptime("%b %d %Y", format!("{} 1 {year}", name.get(..3)?)).ok()
}

/// Seasonally adjusted. The page has 17 months, enough for the year before.
pub fn money_supply(release: &str) -> Result<MoneySupply, SourceError> {
    let tables = tables(release);
    let rows = tables
        .iter()
        .find(|rows| {
            cell(rows, 0, 0) == "Date"
                && cell(rows, 0, 1) == "Seasonally adjusted"
                && cell(rows, 1, 0).starts_with("M1")
                && cell(rows, 1, 1).starts_with("M2")
        })
        .ok_or(SourceError::Unusable("H.6 has another layout"))?;
    let months: Vec<(Date, f64)> = rows
        .iter()
        .filter_map(|row| Some((month(row.first()?)?, number(row.get(2)?)?)))
        .filter(|(_, billions)| *billions > 0.0)
        .collect();
    let last = months.iter().max_by_key(|(month, _)| *month);
    let earlier = |months_ago: i32| {
        let wanted = last?.0.checked_sub(months_ago.months()).ok()?;
        months
            .iter()
            .find(|(month, _)| *month == wanted)
            .map(|(_, billions)| *billions)
    };
    let (Some((date, billions)), Some(month_ago), Some(year_ago)) = (last, earlier(1), earlier(12))
    else {
        return Err(SourceError::Unusable("H.6 lacks a month to compare with"));
    };
    Ok(MoneySupply {
        date: date.to_string(),
        value_billions_usd: *billions,
        yoy_change_pct: (billions - year_ago) / year_ago * 100.0,
        mom_change_pct: (billions - month_ago) / month_ago * 100.0,
        source: "federal_reserve_h6".to_owned(),
    })
}

pub async fn fetch_weekly_balance(client: &Client) -> Result<WeeklyBalance, SourceError> {
    let url = format!("{BASE_URL}/h41/current/default.htm");
    weekly_balance(&page(client.get(url)).await?)
}

pub async fn fetch_money_supply(client: &Client) -> Result<MoneySupply, SourceError> {
    let url = format!("{BASE_URL}/h6/current/default.htm");
    money_supply(&page(client.get(url)).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASSETS: &str = "<table><tr><td>Assets</td><td>Eliminations from consolidation</td>
        <td>Wednesday<br>Dec 16, 2026</td><td>Change since</td></tr>
        <tr><td>Wednesday</td><td>Wednesday</td></tr>
        <tr><td>Dec 9, 2026</td><td>Dec 17, 2025</td></tr>
        <tr><td>Total assets</td><td>(0)</td><td>6,000,100</td><td>+ 6,500</td><td>- 1</td></tr></table>";
    const CASH: &str = "<table><tr><td>Credit</td><td>Averages of daily figures</td>
        <td>Wednesday<br>Dec 16, 2026</td></tr>
        <tr><td>Week ended<br>Dec 16, 2026</td><td>Change from week ended</td></tr>
        <tr><td>Dec 9, 2026</td><td>Dec 17, 2025</td></tr>
        <tr><td>U.S. Treasury, General Account</td><td>800,000</td><td>- 17,000</td><td>+ 1</td>
        <td>900,000</td></tr></table>";

    #[test]
    fn the_week_is_read_from_the_two_tables() {
        let week = weekly_balance(&format!("{CASH}{ASSETS}")).unwrap();
        assert_eq!(week.as_of.to_string(), "2026-12-16");
        assert_eq!((week.assets, week.assets_change), (6_000_100.0, 6_500.0));
        assert_eq!(
            (week.treasury_cash, week.treasury_cash_change),
            (800_000.0, -17_000.0)
        );
    }

    #[test]
    fn a_page_laid_out_differently_gives_no_balance() {
        let page = format!("{CASH}{ASSETS}");
        for (from, to) in [
            ("Total assets", "Total assets 1"),
            ("Averages of daily figures", "Levels"),
            ("Week ended<br>Dec 16", "Week ended<br>Dec 9"),
            ("Dec 9, 2026", "Dec 2, 2026"),
            ("6,000,100", "..."),
        ] {
            assert!(weekly_balance(&page.replace(from, to)).is_err(), "{from}");
        }
        let twice = page.replace(
            "<tr><td>Total assets",
            "<tr><td>Total assets</td><td></td><td>1</td><td>1</td></tr><tr><td>Total assets",
        );
        assert!(weekly_balance(&twice).is_err());
    }

    fn release(months: &[(&str, &str)]) -> String {
        let rows: String = months
            .iter()
            .map(|(month, value)| {
                format!("<tr><th>{month}</th><td>1.0</td><td>{value}</td><td>2.0</td></tr>")
            })
            .collect();
        format!(
            "<table><tr><th>Date</th><th>Seasonally adjusted</th><th>Not seasonally adjusted</th></tr>
             <tr><th>M1 <sup>1</sup></th><th>M2 <sup>2</sup></th></tr>{rows}</table>"
        )
    }

    #[test]
    fn the_months_to_compare_with_are_found_by_date() {
        let months = [
            ("Sept. 2025", "20,000.0"),
            ("May 2026", "1.0"),
            ("Aug. 2026", "20,900.0"),
            ("Sept. 2026", "21,000.0"),
        ];
        let supply = money_supply(&release(&months)).unwrap();
        assert_eq!(supply.date, "2026-09-01");
        assert_eq!(supply.yoy_change_pct, 5.0);
        assert!((supply.mom_change_pct - 0.478_468).abs() < 1e-6);
        assert!(money_supply(&release(&months[1..])).is_err());
        assert!(money_supply(&release(&months).replace("M2", "M3")).is_err());
    }
}
