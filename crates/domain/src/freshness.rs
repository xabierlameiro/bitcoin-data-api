//! How old a figure can be and still pass for the current one. It is checked when
//! the document is built: a collector that stops leaves its last item behind.

use jiff::{SignedDuration, Timestamp};

use crate::calendar::{days_between, parse_day, parse_instant, utc_day};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaxAge {
    /// For a figure dated by its instant.
    Hours(i64),
    /// For a figure dated by its day, counted on the calendar.
    Days(i64),
}

use MaxAge::{Days, Hours};

/// Collected every five minutes.
pub const PRICE: MaxAge = Hours(2);
/// Collected every hour.
pub const HOURLY: MaxAge = Hours(6);
/// Published for the day before: closes, on-chain valuation, liquidations.
pub const DAY_BEFORE: MaxAge = Days(3);
pub const FEAR_AND_GREED: MaxAge = Days(2);
/// The ECB sets no rates from Good Friday to Easter Monday.
pub const EXCHANGE_RATES: MaxAge = Days(6);
/// Fed funds, the 10-year yield and gold, with their holidays.
pub const DAILY_RATE: MaxAge = Days(10);
pub const ETF_SESSION: MaxAge = Days(7);
/// The last balance read is kept when a source fails.
pub const ETF_BALANCE: MaxAge = Days(14);
/// Wednesday's figures, out on Thursday. Around Christmas they were 12 days old.
pub const WEEKLY: MaxAge = Days(21);
/// Dated the first of the month they are about.
pub const MONTHLY: MaxAge = Days(100);
pub const FORECAST: MaxAge = Hours(48);
pub const HEADLINE: MaxAge = Hours(72);

impl MaxAge {
    /// A date that cannot be read is not a recent one.
    pub fn allows(self, observed_at: &str, now: Timestamp) -> bool {
        match self {
            Hours(hours) => parse_instant(observed_at)
                .is_some_and(|at| now.duration_since(at) <= SignedDuration::from_hours(hours)),
            Days(days) => {
                parse_day(observed_at).is_some_and(|day| days_between(day, utc_day(now)) <= days)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_itself_is_still_recent() {
        let now = "2026-12-22T15:00:00Z".parse().unwrap();
        for (limit, observed_at, is_recent) in [
            (Hours(2), "2026-12-22T13:00:00.000Z", true),
            (Hours(2), "2026-12-22T12:59:59.000Z", false),
            (Days(3), "2026-12-19", true),
            (Days(3), "2026-12-18", false),
            // An instant counts by its day.
            (Days(3), "2026-12-19T00:00:00.000Z", true),
            // Nobody publishes tomorrow, but an ECB date can be ahead of UTC.
            (Days(3), "2026-12-23", true),
            (Days(3), "last week", false),
            (Hours(2), "2026-12-22", false),
        ] {
            assert_eq!(limit.allows(observed_at, now), is_recent, "{observed_at}");
        }
    }
}
