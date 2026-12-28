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

On-chain valuation and flows more than three days old SHALL be unavailable. A
monthly figure that cannot be read SHALL be replaced by the last one for up to
100 days, and a weekly one for up to 14, with its own date.

#### Scenario: The source stops

- **WHEN** the newest day of the source is four days old
- **THEN** MVRV SHALL be unavailable

### Requirement: An indicator follows its definition

An indicator with a known name SHALL be worked out as published: RSI with
Wilder's smoothing, the Pi Cycle with simple averages, a correlation on daily
returns paired by date. Without enough history it SHALL be unavailable.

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
