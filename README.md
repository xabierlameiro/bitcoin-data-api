# bitcoin-data-api

[![CI](https://github.com/xabierlameiro/bitcoin-data-api/actions/workflows/ci.yml/badge.svg)](https://github.com/xabierlameiro/bitcoin-data-api/actions/workflows/ci.yml)

Self-hosted Bitcoin data API in Rust, for AWS Lambda and DynamoDB or for one
machine with SQLite: price, ETF flows, macro, on-chain and derivatives in one JSON document. Every figure names
its source, or says why it is missing.

It feeds the Bitcoin window of
[xabierlameiro.com/bitcoin](https://xabierlameiro.com/bitcoin):

![The window: seven signals with their weight and verdict, three of them without data](docs/window.png)

The window belongs to that site and is not in this repository. The figures in the
picture are the made-up ones of `fixtures/gaps.json`. **None of this is financial
advice.**

## Try it

You need [Rust](https://rustup.rs). No AWS account and no API key. The first build
takes a few minutes:

```bash
cargo run -p api -- --fixture fixtures/gaps.json
```

```bash
curl --oauth2-bearer local-development-token-not-a-secret http://127.0.0.1:8787/v1/snapshot
```

`gaps.json` is a made-up day with sources down, and `full.json` one without
problems. Two figures of `onchain`, one that is there and one that is not:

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
[`examples/nextjs`](examples/nextjs) is a page that reads it, with the TypeScript
types made from that schema.

## How it works

```mermaid
flowchart LR
  S[Public sources] --> C[collector]
  B[Bedrock] <--> C
  C --> D[(DynamoDB or SQLite)]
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
| `store`     | DynamoDB, SQLite and the fixtures                              |
| `api`       | HTTP, token, cache, Fear & Greed                               |
| `collector` | Reads the upstreams of one domain and stores the items         |

## What the numbers mean

A figure is `measured`, `proxy` (it stands in for one nobody publishes) or
`unavailable`. An unavailable one has no value and no verdict: missing data never
reads as neutral. A figure that a collector stopped renewing becomes unavailable
too, after the time its kind can wait: two hours for the price, three days for the
MVRV.

Seven signals make the verdict. Only the ones with data vote, the document says
how many did, and with less than half of the weight there is no verdict.

| Signal                    | Weight | Bullish          | Bearish          |
| ------------------------- | ------ | ---------------- | ---------------- |
| ETF flow, 7 days          | 25     | above 2,000 BTC  | below -2,000 BTC |
| Dollar index, 1 day       | 20     | below -0.4%      | above 0.4%       |
| MVRV                      | 15     | below 1          | above 3.7        |
| Exchange netflow, 7 days  | 15     | below -2,000 BTC | above 2,000 BTC  |
| Fed net liquidity, 7 days | 10     | above 2%         | below -2%        |
| US M2, 12 months          | 10     | above 3%         | below 0%         |
| Funding rate, 8 hours     | 5      | below -0.01%     | above 0.05%      |

The weights and limits are a choice, not a finding. The rest of the rules are in
[`openspec/specs`](openspec/specs). Three figures are not what their name may
suggest:

- The dollar index is our own, against seven currencies. It is not the DXY.
- The stablecoin supply ratio counts only USDT and USDC.
- The Puell multiple includes the fees that miners earn.

## The forecast

Once a day a language model is given the stored figures and gives a price for 7,
30 and 90 days. Each one is settled on its day, and the document carries the
record next to two baselines: always saying the same direction, and assuming that
the price does not move. In the author's copy it has beaten neither so far, which
is the reason to show them.

## Run it on one machine

Without AWS, the collectors store in a SQLite file and the API reads it:

```bash
cargo run --release -p collector -- --database btc.sqlite price onchain options macro news institutional
```

```bash
API_TOKEN=<32 characters or more> cargo run --release -p api -- --database btc.sqlite
```

Something has to call the collectors. With cron, as often as the template does:

```cron
*/5 * * * *  collector --database btc.sqlite price
*/10 * * * * collector --database btc.sqlite news
0 * * * *    collector --database btc.sqlite onchain options macro
0 6,23 * * * collector --database btc.sqlite institutional
```

The API answers only on that machine, at `127.0.0.1:8787`. The keys of the sources
are environment variables, with the names of the table below. Two things need
Bedrock, and so AWS credentials: the classes of the headlines, with `NEWS_MODEL_ID`,
and the forecast, which is the domain `prediction`. Without them both are missing
and the rest is the same.

## See what a collector reads

This asks the real sources and prints what it would store, without AWS and
without storing it:

```bash
cargo run -p collector -- price
```

The others are `onchain`, `options`, `macro`, `news` and `institutional`. What
needs a key or the stored history is left out, and the headlines are not
classified. `news` prints nothing when no outlet has written about Bitcoin in the
last half hour. Binance refuses some countries, the United States among them, and
its figures are then missing.

The forecast is made from the tables, so it needs AWS. This prints what the model
would be asked, and does not ask it:

```bash
DYNAMODB_TABLE_PREFIX=btc cargo run -p collector -- prediction
```

To serve your tables from your machine, choose a token of 32 characters or more:

```bash
DYNAMODB_TABLE_PREFIX=btc API_TOKEN=<token> cargo run -p api
```

## Deploy your own

There is no public feed and no key to ask for: the terms of the sources do not
allow sharing one. Run a copy, in your own AWS account and with your own keys.

You need the AWS CLI, [Cargo Lambda](https://www.cargo-lambda.info) with Zig, access
in Bedrock to the two models, and a region Binance answers to, such as `eu-west-1`.
Outside the EU, change `InferenceArea`.

It costs about 2 to 5 dollars a month, an estimate from the author's copy: 0.80 for
the two secrets, most of the rest for the model, and cents for the tables and the
functions.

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

Put the keys in the secret `btc/api-keys`, as a map of names to values. All are
optional, and only the liquidations need theirs. No source without a key covers the
whole market and allows showing it, and the total of one exchange would pass for
that of all.

| Key                 | For                      |
| ------------------- | ------------------------ |
| `COINALYZE_API_KEY` | Liquidations             |
| `BLS_API_KEY`       | More calls for the CPI   |
| `COINGECKO_API_KEY` | More calls for the price |

The address and the token of the API:

```bash
aws cloudformation describe-stacks --stack-name btc --query "Stacks[0].Outputs" --output table
```

```bash
aws secretsmanager get-secret-value --secret-id btc/api-token --query SecretString --output text
```

The first run of the price brings 999 daily closes, enough for every average, and
the one of the network 90 days of MVRV and exchange flows. The same runs fill in
what an outage leaves out. The rest of the history and the record of the forecast
start empty and grow with the schedules, so most figures take an hour to appear and the forecast a day.

These parameters of the template are off by default:

| Parameter        | For                                                              |
| ---------------- | ---------------------------------------------------------------- |
| `AlertEmail`     | A message when the functions fail or the month passes the budget |
| `MonthlyBudget`  | That budget, in dollars. 10 if you say nothing                   |
| `ApiConcurrency` | A ceiling on the calls served at once, and so on their cost      |

Deleting the stack keeps the tables, and their names stay taken. To deploy again,
delete them, or give the new stack another `Prefix`. The two secrets also keep their
names until their recovery window ends.

The CI can update the code after the checks pass on `main`, without stored keys.
[`deploy/github-role.yaml`](deploy/github-role.yaml) has the role for it: only the main
branch of the repository you name can use it, and only to change the code of the
two functions. The account needs GitHub's
[OIDC provider](https://docs.github.com/en/actions/how-tos/secure-your-work/security-harden-deployments/oidc-in-aws)
first.

```bash
aws cloudformation deploy --template-file deploy/github-role.yaml --stack-name btc-github --parameter-overrides Repository=<owner>/<name> --capabilities CAPABILITY_NAMED_IAM
```

Then, in the settings of your repository, put the `RoleArn` it gives in the secret
`DEPLOY_ROLE_ARN` and the region in the variable `AWS_REGION`. With another prefix,
also the variable `PREFIX`. Without them that job does not run.

## Sources and licences

| Source                                                                                                            | Used for                                                         |
| ----------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| [CoinGecko](https://www.coingecko.com)                                                                            | Price, market capitalisation, stablecoins                        |
| [Binance](https://www.binance.com)                                                                                | Candles, funding rate, volatility and skew of the options        |
| [cryptoetf.today](https://cryptoetf.today)                                                                        | ETF flows and balances                                           |
| [Coin Metrics Community](https://coinmetrics.io/community-network-data/)                                          | MVRV, exchange flows                                             |
| [mempool.space](https://mempool.space)                                                                            | Mempool, mining                                                  |
| [Federal Reserve Bank of New York](https://www.newyorkfed.org/markets/reference-rates/effr)                       | Fed funds rate, reverse repo                                     |
| [Federal Reserve Board](https://www.federalreserve.gov/releases/)                                                 | M2, balance sheet, Treasury account, weights of the dollar index |
| [U.S. Treasury](https://home.treasury.gov)                                                                        | 10-year yield                                                    |
| [U.S. Bureau of Labor Statistics](https://www.bls.gov/cpi/)                                                       | CPI                                                              |
| [European Central Bank](https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/) | Exchange rates of the dollar index                               |
| [National Bank of Ukraine](https://bank.gov.ua)                                                                   | Gold                                                             |
| [Coinalyze](https://coinalyze.net)                                                                                | Liquidations                                                     |
| [alternative.me](https://alternative.me/crypto/fear-and-greed-index/)                                             | Fear & Greed                                                     |
| [The GDELT Project](https://www.gdeltproject.org)                                                                 | Headlines, each one of its outlet                                |

Some of them ask for something in return, and the `sources` field of the document
carries it for whoever shows the figures:

- **cryptoetf.today** allows non-commercial use, with a link.
- **Coin Metrics** is [CC BY-NC 4.0](https://creativecommons.org/licenses/by-nc/4.0/)
  and **Binance** [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/).
  The figures here are worked out from theirs.
- Powered by CoinGecko.
- The Effective Federal Funds Rate is subject to the Terms of Use posted at
  newyorkfed.org. The New York Fed is not responsible for its publication here,
  does not sanction or endorse any particular republication, and has no liability
  for your use.
- BLS.gov cannot vouch for the data or analyses derived from these data after the
  data have been retrieved from BLS.gov.

The code is [MIT](LICENSE). The data is not covered by it: each source keeps its
own terms, and whoever runs a copy has to follow them.

## Contribute

See [CONTRIBUTING.md](CONTRIBUTING.md). To report a security problem, see
[SECURITY.md](SECURITY.md).
