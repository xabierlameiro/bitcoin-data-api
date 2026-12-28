//! Leaves out what the model says against its own figures: it once gave
//! "negative ETF flows" as the reason for a fall on a day they were positive.
//!
//! Only the direction is checked, never the amount. A wrong amount is untidy; a
//! wrong direction turns the call around. A sentence that can be read two ways
//! stays.

use crate::prediction::{Context, Forecast};

const NEGATIVE: [&str; 8] = [
    "negative",
    "outflow",
    "outflows",
    "withdrawal",
    "withdrawals",
    "leaving",
    "exiting",
    "distribution",
];
const POSITIVE: [&str; 7] = [
    "positive",
    "inflow",
    "inflows",
    "deposit",
    "deposits",
    "entering",
    "accumulation",
];
/// The figures are of a day, so what is said of longer is not checked.
const LONGER: [&str; 15] = [
    "weekly",
    "week",
    "7d",
    "7-day",
    "7 day",
    "seven day",
    "seven-day",
    "monthly",
    "month",
    "30d",
    "30-day",
    "ytd",
    "annualis",
    "annualiz",
    "yearly",
];
/// With one of these, a word may mean its opposite.
const NEGATIONS: [&str; 17] = [
    "no", "not", "without", "never", "neither", "nor", "lack", "lacking", "absence", "zero",
    "isn't", "aren't", "wasn't", "weren't", "hasn't", "haven't", "ended",
];
/// Where a sentence can go on to another figure. The comma has its space: the one
/// of `1,307` ends nothing.
const BREAKS: [&str; 14] = [
    ", ",
    "; ",
    " and ",
    " but ",
    " while ",
    " whereas ",
    " although ",
    " though ",
    " despite ",
    " amid ",
    " against ",
    " with ",
    " as ",
    " — ",
];
const DAILY: [&str; 5] = ["24h", "24-hour", "daily", "session", "1d"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    In,
    Out,
}

fn way(value: f64) -> Way {
    if value > 0.0 { Way::In } else { Way::Out }
}

/// A figure whose sign means something.
struct Metric {
    name: &'static str,
    aliases: &'static [&'static str],
    value: f64,
    week: Option<f64>,
}

fn metrics(context: &Context) -> Vec<Metric> {
    let metric = |name, aliases, value: Option<f64>, week| {
        value.filter(|value| *value != 0.0).map(|value| Metric {
            name,
            aliases,
            value,
            week,
        })
    };
    [
        metric(
            "etf_net_flow_btc",
            &["etf flow", "etf net flow", "etf inflow", "etf outflow"],
            context.etf_net_flow_btc,
            context.etf_net_flow_7d_btc,
        ),
        metric(
            "exchange_netflow_24h_btc",
            &[
                "exchange netflow",
                "exchange flow",
                "exchange inflow",
                "exchange outflow",
            ],
            context.exchange_netflow_24h_btc,
            None,
        ),
        // Not "funding" alone: money into the funds is another thing.
        metric(
            "funding_rate_pct",
            &["funding rate"],
            context.funding_rate_pct,
            None,
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn has(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| text.contains(word))
}

fn is_denied(sentence: &str) -> bool {
    sentence
        .split(|next: char| !(next.is_alphanumeric() || matches!(next, '\'' | '’')))
        .any(|word| NEGATIONS.contains(&word.replace('’', "'").as_str()))
}

/// The parts that can each speak of another figure.
fn clauses(sentence: &str) -> Vec<&str> {
    BREAKS.iter().fold(vec![sentence], |parts, mark| {
        parts.iter().flat_map(|part| part.split(mark)).collect()
    })
}

/// The way a clause says, in words or with its first signed figure. None if they
/// disagree: one of them is about something else.
fn said(clause: &str) -> Option<Way> {
    let figure = signed_figure(clause);
    match (has(clause, &POSITIVE), has(clause, &NEGATIVE)) {
        (true, true) => None,
        (true, false) => (figure != Some(Way::Out)).then_some(Way::In),
        (false, true) => (figure != Some(Way::In)).then_some(Way::Out),
        (false, false) => figure,
    }
}

/// `-3054`, `+ $1,307.5`. Not the dash of a date, a range or a word.
fn signed_figure(sentence: &str) -> Option<Way> {
    sentence.char_indices().find_map(|(index, sign)| {
        if !matches!(sign, '+' | '-' | '−') {
            return None;
        }
        let before = &sentence[..index];
        let follows_text = before.ends_with(|last: char| last.is_alphanumeric() || last == '%');
        // `0.005% - 0.010%`
        let is_range = before
            .trim_end()
            .ends_with(|last: char| last.is_ascii_digit() || matches!(last, '%' | 'k'));
        if follows_text || is_range {
            return None;
        }
        let rest = &sentence[index + sign.len_utf8()..];
        let rest = rest.strip_prefix(char::is_whitespace).unwrap_or(rest);
        let rest = rest.strip_prefix('$').unwrap_or(rest);
        let is_figure = rest.starts_with(|next: char| next.is_ascii_digit());
        is_figure.then_some(if sign == '+' { Way::In } else { Way::Out })
    })
}

/// The metric whose figure goes the other way than the sentence says.
fn contradicted<'a>(sentence: &str, metrics: &'a [Metric]) -> Option<&'a Metric> {
    let sentence = sentence.to_lowercase();
    let says_both = has(&sentence, &POSITIVE) && has(&sentence, &NEGATIVE);
    if says_both || has(&sentence, &LONGER) || is_denied(&sentence) {
        return None;
    }
    // One that names no period can be about the week.
    let is_daily = has(&sentence, &DAILY);
    clauses(&sentence).into_iter().find_map(|clause| {
        let said = said(clause)?;
        metrics.iter().find(|metric| {
            let week = metric.week.filter(|_| !is_daily);
            has(clause, metric.aliases) && way(metric.value) != said && week.map(way) != Some(said)
        })
    })
}

/// A sentence that says the opposite of a figure.
#[derive(Debug, Clone, PartialEq)]
pub struct Contradiction {
    pub sentence: String,
    pub metric: &'static str,
    pub value: f64,
}

/// Takes out the sentences that do not hold, unless none does: then it is the
/// check that has misread them. All of them are returned.
fn check(sentences: &mut Vec<String>, metrics: &[Metric]) -> Vec<Contradiction> {
    let (mut kept, mut found) = (Vec::new(), Vec::new());
    for sentence in sentences.iter() {
        match contradicted(sentence, metrics) {
            Some(metric) => found.push(Contradiction {
                sentence: sentence.clone(),
                metric: metric.name,
                value: metric.value,
            }),
            None => kept.push(sentence.clone()),
        }
    }
    if !kept.is_empty() {
        *sentences = kept;
    }
    found
}

/// Leaves in the forecast only what holds, and returns the rest.
pub fn check_forecast(forecast: &mut Forecast, context: &Context) -> Vec<Contradiction> {
    let metrics = metrics(context);
    let mut found = check(&mut forecast.key_signals, &metrics);
    found.append(&mut check(&mut forecast.risks, &metrics));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> Context {
        Context {
            etf_net_flow_btc: Some(1_307.0),
            etf_net_flow_7d_btc: Some(-9_000.0),
            exchange_netflow_24h_btc: Some(-879.0),
            funding_rate_pct: Some(0.0085),
            price_change_7d_pct: 5.0,
            ..Context::default()
        }
    }

    fn holds(sentence: &str) -> bool {
        contradicted(sentence, &metrics(&context())).is_none()
    }

    #[test]
    fn the_opposite_of_a_figure_does_not_hold() {
        for sentence in [
            "Negative ETF flows of -3054 BTC/24h indicating institutional distribution",
            "ETF outflow in the latest session",
            "Exchange inflows of 879 BTC",
            "Exchange netflow at +879 BTC",
            "Exchange flow: + $5M",
            "Negative funding rate",
            "Price up 2% while ETF flow of -1,307 BTC in the session",
        ] {
            assert!(!holds(sentence), "{sentence}");
        }
    }

    #[test]
    fn what_cannot_be_judged_holds() {
        for sentence in [
            "MVRV sits between 1.3 and 1.6",
            "ETF flow of 1,250 BTC",
            "24h price change of -2.90% despite ETF flow of +1,307 BTC",
            "Price momentum is negative while the funding rate sits at 0.0085%",
            "Negative price action before an ETF flow of +1,307 BTC",
            "ETF inflows, the strongest in the past 90 days",
            "ETF outflows weigh on the price",
            "Weekly exchange inflows near 12,450 BTC",
            "Funding rate annualises to -9.3%",
            "ETF creation funding turned negative",
            "ETF inflows against exchange outflows",
            "Exchange netflow of −879 BTC",
            "Exchange flow in the 45-50k range",
            "ETF flow for the session of 2026-12-18 was 1,307 BTC",
            "No ETF outflows in the latest session",
            "Funding rate holds in a 0.005% - 0.010% band",
            "Exchange netflow shows no sign of accumulation",
            "ETF flow hasn’t turned negative in the latest session",
            "",
        ] {
            assert!(holds(sentence), "{sentence}");
        }
    }

    #[test]
    fn a_figure_not_given_cannot_be_contradicted() {
        let none = metrics(&Context {
            etf_net_flow_btc: Some(0.0),
            ..Context::default()
        });
        assert!(contradicted("ETF outflows today", &none).is_none());
        assert!(contradicted("Exchange inflows today", &none).is_none());
    }

    #[test]
    fn the_order_is_kept_and_none_left_is_all_kept() {
        const WRONG: &str = "Negative funding rate";
        let left = |sentences: &[&str]| {
            let mut sentences = sentences.iter().map(|text| (*text).to_owned()).collect();
            let found = check(&mut sentences, &metrics(&context()));
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].sentence, WRONG);
            sentences
        };
        assert_eq!(left(&["b", WRONG, "a"]), ["b", "a"]);
        assert_eq!(left(&[WRONG]), [WRONG]);
    }
}
