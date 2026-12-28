# Signal verdicts

## Purpose

When a figure is good or bad for the price, and how seven of them become one
direction.

| Signal                    | Weight | Bullish      | Bearish     |
| ------------------------- | ------ | ------------ | ----------- |
| ETF flow, 7 days          | 25     | above 0 BTC  | below 0 BTC |
| Dollar index, 1 day       | 20     | below -0.4%  | above 0.4%  |
| MVRV                      | 15     | below 1      | above 3.7   |
| Exchange netflow, 7 days  | 15     | below 0 BTC  | above 0 BTC |
| Fed net liquidity, 7 days | 10     | above 2%     | below -2%   |
| US M2, 12 months          | 10     | above 3%     | below 0%    |
| Funding rate, 8 hours     | 5      | below -0.01% | above 0.05% |

## Requirements

### Requirement: Seven signals with fixed weights

The confluence SHALL be made of the seven signals of the table above, with those
weights. Between its two limits, and on them, a signal SHALL be neutral.

#### Scenario: A quiet day for the dollar

- **WHEN** the dollar index moves 0.4% in a day
- **THEN** its signal SHALL be neutral

### Requirement: Only signals with data vote

The score SHALL be the weight of the bullish signals less that of the bearish
ones, over the weight of the signals that had data. It SHALL say how many had.

#### Scenario: Exchange flows are withheld

- **WHEN** six of the seven signals have data
- **THEN** the score SHALL be taken over 85 and not over 100
- **AND** the confluence SHALL say 6 of 7

#### Scenario: No signal has data

- **WHEN** none of the seven has data
- **THEN** the direction SHALL be neutral, 0 of 7

### Requirement: The direction needs more than 30%

The direction SHALL be bullish above 30% of the weight that voted, bearish below
-30% and neutral otherwise. Weights SHALL be added as whole numbers, so that two
equal scores never fall on different sides.

#### Scenario: Exactly 30%

- **WHEN** the score is 30 out of 100, whichever signals make it
- **THEN** the direction SHALL be neutral

### Requirement: High confluence agrees with the direction

High confluence SHALL need a bullish or bearish direction and at least four
signals on its side.

#### Scenario: Four bullish signals and a neutral direction

- **WHEN** four signals are bullish but the direction is neutral
- **THEN** there SHALL be no high confluence

### Requirement: The trend score leaves out what is missing

The trend score SHALL be the weighted mean, from 0 to 100, of the components that
have data. None SHALL be filled in with a middle value.

#### Scenario: Two of six components

- **WHEN** only momentum and ETF flow have data and both are at their lowest
- **THEN** the score SHALL be 0

### Requirement: A verdict needs enough evidence

The bias of the news SHALL need eight classified headlines among the ten newest
and 60% of them on one side.

#### Scenario: Five headlines classified

- **WHEN** five of the ten have been classified
- **THEN** the counts SHALL be shown without a verdict

### Requirement: The halving calendar has no verdict

The position in the halving cycle SHALL be shown as days and progress only.

#### Scenario: Late in the cycle

- **WHEN** 975 days have passed since the last halving
- **THEN** the days SHALL be shown with no verdict
