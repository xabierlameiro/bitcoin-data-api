//! Dates the readings depend on: trading sessions, expiries, halvings, the Fed.

use jiff::civil::{Date, Weekday, date};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan};

pub const LAST_HALVING_BLOCK: u64 = 840_000;
pub const NEXT_HALVING_BLOCK: u64 = 1_050_000;
const MINUTES_PER_BLOCK: u64 = 10;

/// Second day of each meeting, from federalreserve.gov. It is published as a
/// page, not a feed, so the list has to be renewed by hand.
const FOMC_DATES: [&str; 7] = [
    "2027-01-27",
    "2027-03-17",
    "2027-04-28",
    "2027-06-09",
    "2027-07-28",
    "2027-09-15",
    "2027-10-27",
];

pub const LAST_HALVING: Date = date(2024, 4, 20);

pub fn parse_instant(text: &str) -> Option<Timestamp> {
    text.parse().ok()
}

pub fn parse_day(text: &str) -> Option<Date> {
    text.get(..10)?.parse().ok()
}

pub fn utc_day(instant: Timestamp) -> Date {
    instant.to_zoned(TimeZone::UTC).date()
}

/// Whole days from one to the other, negative when `to` comes first.
pub fn days_between(from: Date, to: Date) -> i64 {
    to.duration_since(from).as_hours() / 24
}

pub fn next_fomc(today: Date) -> Option<&'static str> {
    FOMC_DATES
        .into_iter()
        .find(|date| parse_day(date).is_some_and(|date| date >= today))
}

/// The newest days with none missing between them. They come oldest first.
pub fn unbroken<T>(days: &[T], date: impl Fn(&T) -> Option<Date>) -> &[T] {
    let follows = |pair: &[T]| {
        let next = date(&pair[0]).and_then(|day| day.tomorrow().ok());
        next.is_some() && next == date(&pair[1])
    };
    let start = days
        .windows(2)
        .rposition(|pair| !follows(pair))
        .map_or(0, |gap| gap + 1);
    &days[start..]
}

/// Weekdays that have ended since `session`. Market holidays are not known here
/// and count as sessions.
pub fn sessions_behind(session: Date, today: Date) -> usize {
    session
        .series(1.day())
        .skip(1)
        .take_while(|day| *day < today)
        .filter(|day| !matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday))
        .count()
}

/// When the next halving falls: from the chain tip at ten minutes a block, or
/// from the last halving when the height is not known.
pub fn next_halving(height: Option<u64>, now: Timestamp) -> Timestamp {
    let last = LAST_HALVING
        .to_zoned(TimeZone::UTC)
        .map_or(now, |midnight| midnight.timestamp());
    let (from, block) = height.map_or((last, LAST_HALVING_BLOCK), |height| (now, height));
    let minutes = NEXT_HALVING_BLOCK.saturating_sub(block) * MINUTES_PER_BLOCK;
    from + SignedDuration::from_mins(i64::try_from(minutes).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Date {
        parse_day(text).unwrap()
    }

    #[test]
    fn a_missing_day_cuts_the_series() {
        let read = |days: &[&'static str]| unbroken(days, |day| parse_day(day)).to_vec();
        let whole = ["2026-12-30", "2026-12-31", "2027-01-01"];
        assert_eq!(read(&whole), whole);
        assert_eq!(
            read(&["2026-12-28", "2026-12-30", "2026-12-31"]),
            whole[..2]
        );
        assert_eq!(read(&["2026-12-30", "?", "2027-01-01"]), whole[2..]);
        assert!(read(&[]).is_empty());
    }

    #[test]
    fn a_weekend_is_not_a_missed_session() {
        assert_eq!(sessions_behind(day("2026-12-18"), day("2026-12-21")), 0);
        assert_eq!(sessions_behind(day("2026-12-18"), day("2026-12-22")), 1);
        assert_eq!(sessions_behind(day("2026-12-18"), day("2026-12-18")), 0);
    }

    #[test]
    fn the_halving_is_counted_from_the_tip() {
        let now = parse_instant("2026-09-27T00:00:00Z").unwrap();
        let days_to = |height| next_halving(height, now).duration_since(now).as_hours() / 24;
        assert_eq!(days_to(Some(968_853)), 563);
        assert_eq!(days_to(None), 568);
        assert_eq!(next_halving(Some(NEXT_HALVING_BLOCK + 1), now), now);
    }

    /// Depends on the day it runs, so it does not stop a change of something else.
    /// `.github/workflows/calendar.yml` runs it every month.
    #[test]
    #[ignore = "depends on today"]
    fn the_fed_calendar_has_runway() {
        let in_three_months = utc_day(Timestamp::now()) + 90.days();
        assert!(
            next_fomc(in_three_months).is_some(),
            "add the new FOMC dates"
        );
    }
}
