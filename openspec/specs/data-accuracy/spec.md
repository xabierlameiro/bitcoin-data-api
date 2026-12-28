# Data accuracy

## Purpose

How a figure is worked out so that it means what its label says, and when it is
withheld.

## Requirements

### Requirement: A window is measured in time

A change or a sum over a period SHALL use the observations that fall in it by
date, never a number of rows.

#### Scenario: Seven days of ETF flows

- **WHEN** seven stored sessions span nine days
- **THEN** only the sessions of the seven days up to the newest one with a flow
  SHALL be added

#### Scenario: Part of the week is missing

- **WHEN** fewer than four sessions of those seven days are stored
- **THEN** the flow of the week SHALL be unavailable for insufficient history

#### Scenario: A change over twelve months

- **WHEN** the month a year before the latest one was never published
- **THEN** the newest month that has its pair SHALL be used, with its date

### Requirement: Exchange flows have to be plausible

A daily netflow over 2% of the exchange reserve SHALL be taken as an error of the
source. The 7-day netflow and the reserve SHALL then be withheld until that day
leaves the week.

#### Scenario: A backfilled day

- **WHEN** a day of the week shows 100,000 BTC leaving a reserve of 2,600,000
- **THEN** both SHALL be unavailable as implausible, and the signal SHALL not vote

### Requirement: Old figures are not current ones

Every figure SHALL be checked against the longest age of its kind when the
document is built. Past it, it SHALL be unavailable as `stale` and SHALL not vote.

| Figure                                  | Longest age |
| --------------------------------------- | ----------- |
| Price                                   | 2 hours     |
| Mempool, mining, funding, options       | 6 hours     |
| Stablecoins                             | 6 hours     |
| Forecast                                | 48 hours    |
| Headlines                               | 72 hours    |
| Fear & Greed                            | 2 days      |
| Daily closes, valuation, exchange flows | 3 days      |
| Liquidations                            | 3 days      |
| Exchange rates of the dollar index      | 6 days      |
| ETF flows                               | 7 days      |
| Fed funds, 10-year yield, gold          | 10 days     |
| ETF balances                            | 14 days     |
| Fed balance sheet                       | 21 days     |
| M2, CPI                                 | 100 days    |

#### Scenario: A collector stops

- **WHEN** the newest MVRV is four days old
- **THEN** it SHALL be unavailable as `stale`, whatever the tables hold

#### Scenario: A figure made from others

- **WHEN** the newest daily close is four days old
- **THEN** no average or correlation SHALL be worked out from the closes

#### Scenario: Only one source stops

- **WHEN** the price is three hours old and the rest is on time
- **THEN** only the figures of the price SHALL be `stale`

### Requirement: A year is a year

The high and the low of one year SHALL need 365 daily closes. An average SHALL
need closes of consecutive days.

#### Scenario: A day is missing

- **WHEN** there is no close of a day in the last 111
- **THEN** the 111-day average SHALL be unavailable

### Requirement: An outage does not leave a hole

What a source still gives of the days that were not collected SHALL be stored when
it answers again, each day under its own date: the daily closes, the MVRV and the
exchange flows. A day already stored SHALL stay as it is.

#### Scenario: Two days without collectors

- **WHEN** nothing ran on 19 and 20 December and Coin Metrics has both days
- **THEN** the next run SHALL store the MVRV of the 19th and of the 20th

### Requirement: An indicator follows its definition

An indicator with a known name SHALL be worked out as published: RSI with
Wilder's smoothing, the Pi Cycle and the hash ribbon with simple averages, the
yearly inflation with the index that is not seasonally adjusted, a correlation on
daily returns paired by date. Without enough history it SHALL be unavailable.

#### Scenario: Too few daily closes

- **WHEN** there are fewer closes than an average needs
- **THEN** it SHALL be unavailable for insufficient history

### Requirement: A derived figure has to be possible

A derived figure outside the range it can take SHALL be withheld.

#### Scenario: The Puell multiple

- **WHEN** it comes out below 0.05 or above 20
- **THEN** it SHALL be unavailable

### Requirement: A renamed fund is one fund

A fund SHALL be read under its current ticker, whichever one the source or a
stored item uses.

#### Scenario: Before the rename

- **WHEN** a stored row says ARKB
- **THEN** it SHALL be read as TBIT
