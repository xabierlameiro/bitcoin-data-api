# Data provenance

## Purpose

What a figure says about where it comes from, and what happens when there is
none.

## Requirements

### Requirement: Missing is never neutral

A reading SHALL be measured, a proxy or unavailable. One that could not be
collected SHALL carry a reason and SHALL NOT carry a value or a verdict.

#### Scenario: A source does not answer

- **WHEN** the ETF flows of the newest session could not be read
- **THEN** the flow SHALL be unavailable, with its source
- **AND** it SHALL NOT read as 0 BTC

#### Scenario: A real zero

- **WHEN** a source reports zero
- **THEN** the reading SHALL be measured, with value 0

### Requirement: The date is that of the observation

Every reading SHALL show the day or time it refers to, not the one it was
collected at. One made of several SHALL show the day they all refer to.

#### Scenario: Flows published late

- **WHEN** the flows of Friday 18 December are collected on Tuesday 22
- **THEN** their date SHALL be 18 December

#### Scenario: Fed liquidity

- **WHEN** the balance sheet is of a Wednesday and the reverse repo is newer
- **THEN** both SHALL be taken for that Wednesday, and that SHALL be the date

### Requirement: A copy is dated by what it copies

A balance read from a page that copies the fund sponsors SHALL carry the date of
the session it belongs to, worked out from the largest fund a sponsor answered
for.

#### Scenario: The tracker is a session behind

- **WHEN** the tracker's balance for that fund is not the sponsor's
- **THEN** its rows SHALL be dated the weekday before

### Requirement: A stand-in says so

A figure that approximates another SHALL be marked as a proxy and name what it
stands in for. One that is worked out here SHALL NOT use the name of a published
index.

#### Scenario: The dollar index

- **WHEN** our index against seven currencies is shown
- **THEN** it SHALL NOT be called DXY

### Requirement: An old balance keeps its date

When neither a fund's sponsor nor the tracker answers, its last stored balance
SHALL be used with its own date, so that the total does not leave the fund out.

#### Scenario: One fund not read

- **WHEN** eleven of twelve funds were read
- **THEN** the total SHALL include the twelfth
- **AND** the total SHALL be dated by the oldest balance in it
