# bitcoin-data-api

Self-hosted Bitcoin data API in Rust: price, ETF flows, macro, on-chain and
derivatives in one JSON document. Every figure names its source, or says why it
is missing.

It feeds the Bitcoin window of
[xabierlameiro.com/bitcoin](https://xabierlameiro.com/bitcoin).

![The window: seven signals with their weight and verdict, one of them without data](docs/window.png)

The figures in the picture are invented. **None of this is financial advice.**

## Try it

You need Rust. No AWS account and no API key:

```bash
cargo run -p api -- --fixture fixtures/gaps.json
```

```bash
curl --oauth2-bearer local-development-token-not-a-secret http://127.0.0.1:8787/v1/snapshot
```

`gaps.json` is an invented day with sources down, and `full.json` one without
problems. A figure that is there and one that is not:

```json
{
  "mvrv": {
    "status": "measured",
    "value": 1.4023,
    "unit": "ratio",
    "verdict": "neutral",
    "observed_at": "2026-12-21",
    "source": "coinmetrics"
  },
  "exchange_netflow_7d": {
    "status": "unavailable",
    "reason": "implausible_source",
    "source": "coinmetrics"
  }
}
```

| Route              | Answer                                                    |
| ------------------ | --------------------------------------------------------- |
| `GET /v1/snapshot` | The document. Needs `Authorization: Bearer <token>`       |
| `GET /v1/health`   | 204. Says that the process is up, not that the data is in |

The contract is [`schema/snapshot.v1.json`](schema/snapshot.v1.json).

## How it works

```mermaid
flowchart LR
  S[Public sources] --> C[collector]
  B[Bedrock] <--> C
  C --> D[(DynamoDB)]
  D --> A[api]
  A --> J[One JSON document]
```

`collector` is a Lambda function that a schedule calls for each domain. It reads
the sources, checks what they say and stores it. Amazon Bedrock classifies the
headlines and makes the daily forecast. `api` is another one that reads the
tables and works out the document; it never calls a model. The only thing it
asks for outside is the Fear & Greed index.

| Crate       | Holds                                                          |
| ----------- | -------------------------------------------------------------- |
| `domain`    | What the figures mean: rules, indicators, the document. No I/O |
| `sources`   | One module per upstream: the request and what its answer means |
| `store`     | Reads from DynamoDB or from a fixture, and writes              |
| `api`       | HTTP, token, cache, Fear & Greed                               |
| `collector` | Reads the upstreams of one domain and stores the items         |

## What the numbers mean

A figure is `measured`, `proxy` (it stands in for one nobody publishes) or
`unavailable`. An unavailable one has no value and no verdict: missing data never
reads as neutral.

Seven signals make the verdict. Only the ones with data vote, and the document
says how many did.

| Signal                    | Weight | Bullish      | Bearish     |
| ------------------------- | ------ | ------------ | ----------- |
| ETF flow, 7 days          | 25     | above 0 BTC  | below 0 BTC |
| Dollar index, 1 day       | 20     | below -0.4%  | above 0.4%  |
| MVRV                      | 15     | below 1      | above 3.7   |
| Exchange netflow, 7 days  | 15     | below 0 BTC  | above 0 BTC |
| Fed net liquidity, 7 days | 10     | above 2%     | below -2%   |
| US M2, 12 months          | 10     | above 3%     | below 0%    |
| Funding rate, 8 hours     | 5      | below -0.01% | above 0.05% |

The weights and limits are a choice, not a finding. The rest of the rules are in
[`openspec/specs`](openspec/specs).

## The forecast

Once a day a language model is given the stored figures and gives a price for 7,
30 and 90 days. Each one is settled on its day, and the document carries the
record next to two baselines: always saying the same direction, and assuming that
the price does not move. In the author's copy it does not beat them so far.

## See what a collector reads

This asks the real sources and prints what it would store, without AWS and
without storing it:

```bash
cargo run -p collector -- price
```

The others are `onchain`, `options`, `macro`, `news` and `institutional`. What
needs a key or the stored history is left out, and the headlines are not
classified. `news` prints nothing when no outlet has written about Bitcoin in the
last half hour. Binance refuses some countries, and its figures are then missing.

The forecast is made from the tables, so it needs AWS. This prints what the model
would be asked, and does not ask it:

```bash
DYNAMODB_TABLE_PREFIX=btc cargo run -p collector -- prediction
```

## Deploy your own

There is no public feed and no key to ask for: the terms of the sources do not
allow sharing one. Run a copy, in your own AWS account and with your own keys.

It needs the AWS CLI, [Cargo Lambda](https://www.cargo-lambda.info) with Zig, access in Bedrock to the two models, and a region Binance
answers to. The default models are the ones for the EU; elsewhere, pass
`NewsModelId` and `PredictionModelId`.

Build both functions:

```bash
cargo lambda build --release --arm64 --output-format zip -p api -p collector
```

Create a bucket for the code, then the tables, roles, functions and schedules of
[`deploy/template.yaml`](deploy/template.yaml):

```bash
aws cloudformation package --template-file deploy/template.yaml --s3-bucket <bucket> --output-template-file target/packaged.yaml
```

```bash
aws cloudformation deploy --template-file target/packaged.yaml --stack-name btc --capabilities CAPABILITY_IAM
```

Put the keys in the secret `btc/api-keys`, as a map of names to values. None is
required: without one, its figure is unavailable.

| Key                 | For                      |
| ------------------- | ------------------------ |
| `COINALYZE_API_KEY` | Liquidations             |
| `BLS_API_KEY`       | More calls for the CPI   |
| `COINGECKO_API_KEY` | More calls for the price |

The token is in the secret `btc/api-token` and the address is in the stack's
outputs. Deleting the stack keeps the tables.

A new copy starts without history: the 200-day average needs 200 daily closes,
and the prediction record starts empty.

There is no deploy workflow yet. For one of your own without stored keys,
[`deploy/github-role.yaml`](deploy/github-role.yaml) has the role: only the main
branch of the repository you name can use it, and only to change the code of the
two functions.

```bash
aws cloudformation deploy --template-file deploy/github-role.yaml --stack-name btc-github --parameter-overrides Repository=<owner>/<name> --capabilities CAPABILITY_NAMED_IAM
```

## Sources and licences

| Source                                                                                                            | Used for                                                  |
| ----------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| [CoinGecko](https://www.coingecko.com)                                                                            | Price, market capitalisation                              |
| [Binance](https://www.binance.com)                                                                                | Candles, funding rate, volatility and skew of the options |
| [Deribit](https://www.deribit.com)                                                                                | Options figures stored before                             |
| [TFTC, with data provided by SoSoValue](https://www.tftc.io/bitcoin-etf-flows/)                                   | ETF flows stored before the switch to cryptoetf.today     |
| [cryptoetf.today](https://cryptoetf.today)                                                                        | ETF flows and balances                                    |
| [Coin Metrics Community](https://coinmetrics.io/community-network-data/)                                          | MVRV, exchange flows                                      |
| [mempool.space](https://mempool.space)                                                                            | Mempool, mining                                           |
| [Federal Reserve Bank of New York](https://www.newyorkfed.org/markets/reference-rates/effr)                       | Fed funds rate, balance sheet, repo                       |
| [Federal Reserve Board](https://www.federalreserve.gov/releases/)                                                 | M2, liquidity, weights of the dollar index                |
| [U.S. Treasury](https://home.treasury.gov)                                                                        | 10-year yield                                             |
| [U.S. Bureau of Labor Statistics](https://www.bls.gov/cpi/)                                                       | CPI                                                       |
| [European Central Bank](https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/) | Exchange rates of the dollar index                        |
| [National Bank of Ukraine](https://bank.gov.ua)                                                                   | Exchange rates of the dollar index                        |
| [Coinalyze](https://coinalyze.net)                                                                                | Liquidations                                              |
| [alternative.me](https://alternative.me/crypto/fear-and-greed-index/)                                             | Fear & Greed                                              |
| [The GDELT Project](https://www.gdeltproject.org)                                                                 | Headlines, each one of its outlet                         |
| [BlackRock](https://www.blackrock.com)                                                                            | ETF balances stored before it                             |
| [Bitwise](https://bitbetf.com)                                                                                    | ETF balances stored before it                             |
| [Fidelity](https://institutional.fidelity.com)                                                                    | ETF balances stored before it                             |
| [Bitbo](https://bitbo.io/treasuries/us-etfs/)                                                                     | ETF balances stored before it                             |
| [Alpha Vantage](https://www.alphavantage.co)                                                                      | ETF balances stored before December 2026                  |

cryptoetf.today, Coin Metrics and Binance allow only non-commercial use (the last two, CC BY-NC 4.0
and CC BY-NC-SA 4.0). BLS.gov cannot vouch for the data or analyses derived from
these data after the data have been retrieved from BLS.gov.

The code is [MIT](LICENSE). The data is not covered by it: each source keeps its
own terms, and whoever runs a copy has to follow them.

## Contribute

See [CONTRIBUTING.md](CONTRIBUTING.md). To report a security problem, see
[SECURITY.md](SECURITY.md).
