// Generated from schema/snapshot.v1.json by 'npm run types'. Do not edit.

export type Verdict = "bullish" | "bearish" | "neutral";
export type Signal = {
  id: SignalId;
  weight_pct: number;
} & Signal1;
export type SignalId =
  "etf_flow_7d" | "dollar_1d" | "mvrv" | "exchange_netflow_7d" | "fed_liquidity_7d" | "m2_yoy" | "funding_rate";
export type Signal1 =
  | {
      /**
       * Day or instant the figure refers to, not when it was fetched.
       */
      observed_at: string;
      source: SourceId;
      status: "measured";
      unit: Unit;
      value: number;
      verdict?: Verdict | null;
    }
  | {
      observed_at: string;
      source: SourceId;
      stands_in_for: StandsInFor;
      status: "proxy";
      unit: Unit;
      value: number;
    }
  | {
      reason: MissingReason;
      source: SourceId;
      status: "unavailable";
    };
export type SourceId =
  | "coingecko"
  | "binance"
  | "cryptoetf"
  | "coinmetrics"
  | "mempool_space"
  | "new_york_fed"
  | "federal_reserve"
  | "treasury"
  | "bls"
  | "ecb"
  | "national_bank_of_ukraine"
  | "coinalyze"
  | "alternative_me"
  /**
   * Finds the headlines. Each one is its outlet's.
   */
  | "gdelt"
  /**
   * Worked out here from other readings.
   */
  | "derived";
export type Unit =
  | "usd"
  | "usd_billions"
  | "usd_per_ounce"
  | "btc"
  | "percent"
  | "ratio"
  | "index"
  | "sat_per_vbyte"
  | "transactions"
  | "megabytes"
  | "exahash_per_second"
  | "difficulty"
  /**
   * Standard deviations from the metric's own mean.
   */
  | "sigma"
  /**
   * Points out of 100.
   */
  | "score";
/**
 * What a proxy stands in for.
 */
export type StandsInFor =
  | "short_term_holder_realized_price"
  | "long_term_holder_realized_price"
  /**
   * Net assets over the price, for a fund that does not publish its coins.
   */
  | "reported_holdings";
export type MissingReason =
  /**
   * The store could not be read, or held something unreadable.
   */
  | "read_failed"
  /**
   * Nothing has been collected yet, or this field was not.
   */
  | "not_collected"
  /**
   * The source did not answer when it was last asked.
   */
  | "source_unavailable"
  /**
   * The source answered with a figure that cannot be true.
   */
  | "implausible_source"
  /**
   * The last one stored is too old to pass for the current one.
   */
  | "stale"
  /**
   * The calculation needs a longer series than there is.
   */
  | "insufficient_history";
export type Reading =
  | {
      /**
       * Day or instant the figure refers to, not when it was fetched.
       */
      observed_at: string;
      source: SourceId;
      status: "measured";
      unit: Unit;
      value: number;
      verdict?: Verdict | null;
    }
  | {
      observed_at: string;
      source: SourceId;
      stands_in_for: StandsInFor;
      status: "proxy";
      unit: Unit;
      value: number;
    }
  | {
      reason: MissingReason;
      source: SourceId;
      status: "unavailable";
    };
/**
 * A part that is either there in full or not at all.
 */
export type ForecastSection =
  | (Forecast & {
      status: "available";
    })
  | {
      reason: MissingReason;
      status: "unavailable";
    };
/**
 * A part that is either there in full or not at all.
 */
export type TrackRecordSection =
  | (TrackRecord & {
      status: "available";
    })
  | {
      reason: MissingReason;
      status: "unavailable";
    };
/**
 * A part that is either there in full or not at all.
 */
export type TrendScoreSection =
  | (TrendScore & {
      status: "available";
    })
  | {
      reason: MissingReason;
      status: "unavailable";
    };
export type ComponentId =
  "price_momentum" | "etf_flow" | "fed_liquidity" | "exchange_supply" | "leverage" | "stablecoin_supply";
export type Tier = "strong_bull" | "bull" | "neutral" | "bear" | "strong_bear";

export interface BitcoinSnapshot {
  confluence: Confluence;
  cycle: Cycle;
  derivatives: Derivatives;
  generated_at: string;
  history: History;
  institutional: Institutional;
  macro: Economy;
  news: News;
  onchain: Onchain;
  prediction: Prediction;
  price: Price;
  schema_version: number;
  sources: SourceCredit[];
  technical: Technical;
  trend: TrendScoreSection;
}
export interface Confluence {
  /**
   * Signals on the side of the verdict.
   */
  agreeing: number;
  /**
   * Weighted score without its sign, out of 100.
   */
  conviction_pct: number;
  /**
   * Null when the signals with data hold less than half of the weight.
   */
  direction: Verdict | null;
  /**
   * Signals that had data.
   */
  informed: number;
  /**
   * At least four signals on the side of the verdict.
   */
  is_high: boolean;
  signals: Signal[];
  total: number;
}
export interface Cycle {
  days_since_halving: number;
  days_to_halving: number;
  last_halving: string;
  last_halving_block: number;
  /**
   * Null once the list of meetings runs out.
   */
  next_fomc: string | null;
  /**
   * Estimated at ten minutes a block.
   */
  next_halving: string;
  next_halving_block: number;
  progress_pct: number;
  /**
   * Above the lowest daily close of the last 365 days.
   */
  rise_from_low: Reading;
}
export interface Derivatives {
  funding_annualised: Reading;
  funding_rate: Reading;
  implied_volatility_30d: Reading;
  next_funding_at: string | null;
  skew_25d_1m: Reading;
}
/**
 * A null series could not be read.
 */
export interface History {
  dollar_index: [string, number | null][] | null;
  etf_flow: [string, number | null][] | null;
  exchange_netflow: [string, number | null][] | null;
  /**
   * Published weekly. Each day carries the figure known on that day.
   */
  fed_liquidity: [string, number | null][] | null;
  funding_rate: [string, number | null][] | null;
  /**
   * Published monthly. Each day carries the figure known on that day.
   */
  m2_yoy: [string, number | null][] | null;
  mvrv: [string, number | null][] | null;
  price: [string, number | null][] | null;
}
export interface Institutional {
  /**
   * Largest holder first.
   */
  funds: Fund[];
  holdings: Reading;
  /**
   * Forced closes in BTC perpetuals over the previous UTC day.
   */
  liquidations_long: Reading;
  liquidations_short: Reading;
  liquidations_total: Reading;
  net_flow: Reading;
  net_flow_usd: Reading;
  /**
   * Flow in the source's total that no listed fund accounts for.
   */
  other_funds_flow: Reading;
  other_funds_flow_usd: Reading;
  /**
   * Trading session the flows belong to.
   */
  session: string | null;
  /**
   * Weekdays ended since that session. Market holidays count as sessions.
   */
  sessions_behind: number | null;
}
export interface Fund {
  flow: Reading;
  flow_usd: Reading;
  holdings: Reading;
  holdings_usd: Reading;
  ticker: string;
}
export interface Economy {
  cpi_yoy: Reading;
  /**
   * Daily returns over the last 30 sessions both traded.
   */
  dollar_btc_correlation: Reading;
  /**
   * Our own, against seven currencies. 2 January 2026 = 100.
   */
  dollar_index: Reading;
  dollar_index_change_1d: Reading;
  fed_effective: Reading;
  fed_target_high: Reading;
  fed_target_low: Reading;
  gold: Reading;
  m2: Reading;
  m2_yoy: Reading;
  net_liquidity: Reading;
  net_liquidity_change_7d: Reading;
  net_liquidity_change_7d_pct: Reading;
  ten_year_yield: Reading;
}
export interface News {
  /**
   * Null below eight classified headlines: too few to mean anything.
   */
  bias: Verdict | null;
  classified: number;
  fear_and_greed: Reading;
  headlines: Article[];
}
export interface Article {
  published_at: string;
  publisher: string;
  /**
   * Null when the headline has not been classified.
   */
  sentiment: Verdict | null;
  /**
   * Where it was found. Null when it was the outlet itself.
   */
  source: SourceId | null;
  title: string;
  url: string;
}
export interface Onchain {
  difficulty: Reading;
  exchange_netflow_1d: Reading;
  exchange_netflow_7d: Reading;
  exchange_reserve: Reading;
  fee_economy: Reading;
  fee_half_hour: Reading;
  fee_minimum: Reading;
  fee_next_block: Reading;
  fee_one_hour: Reading;
  hash_rate: Reading;
  hash_rate_sma_30d: Reading;
  hash_rate_sma_60d: Reading;
  mean_price_365d: Reading;
  mean_price_90d: Reading;
  mempool_fees: Reading;
  mempool_size: Reading;
  mvrv: Reading;
  /**
   * Distance from its own 90-day mean. Not the MVRV Z-Score.
   */
  mvrv_deviation: Reading;
  next_difficulty_change: Reading;
  nupl: Reading;
  pending_transactions: Reading;
  puell_multiple: Reading;
  stablecoin_supply_ratio: Reading;
  usdc_market_cap: Reading;
  usdt_market_cap: Reading;
}
export interface Prediction {
  latest: ForecastSection;
  record: TrackRecordSection;
}
export interface Forecast {
  /**
   * Written by the model, in English.
   */
  cited: string[];
  /**
   * The confluence points the other way.
   */
  contradicts_confluence: boolean;
  /**
   * Instant of the data the model was given.
   */
  data_from: string;
  direction: Verdict;
  /**
   * The price has already left the 7-day range.
   */
  is_overtaken: boolean;
  made_at: string;
  price_then_usd: number | null;
  /**
   * Written by the model, in English.
   */
  risks: string[];
  stated_confidence_pct: number;
  targets: Target[];
}
export interface Target {
  days: number;
  direction: Verdict;
  high_usd: number;
  low_usd: number;
  target_usd: number;
}
export interface TrackRecord {
  horizons: HorizonRecord[];
}
export interface HorizonRecord {
  days: number;
  /**
   * Null while no directional call has been settled.
   */
  direction: DirectionRecord | null;
  /**
   * How many of those settled do not overlap. A forecast of 90 days made every
   * day is mostly the one of the day before.
   */
  independent: number;
  predictions: number;
  /**
   * Null while nothing has been settled.
   */
  range: RangeRecord | null;
  settled: number;
}
export interface DirectionRecord {
  baseline_call: Verdict;
  /**
   * Always saying `baseline_call` over the same days: the way the price went
   * most often, which is known only afterwards. It is a high bar on purpose.
   */
  baseline_pct: number;
  /**
   * Never true with fewer than 30 calls.
   */
  beats_baseline: boolean;
  calls: number;
  right_pct: number;
}
export interface RangeRecord {
  band_width_pct: number;
  in_range_pct: number;
  /**
   * The miss of assuming that the price does not move.
   */
  no_change_miss_pct: number;
  stated_confidence_pct: number;
  target_miss_pct: number;
}
export interface Price {
  change_24h: Reading;
  change_30d: Reading;
  change_7d: Reading;
  high_1y: Reading;
  low_1y: Reading;
  market_cap: Reading;
  spot: Reading;
  volume_24h: Reading;
}
export interface SourceCredit {
  id: SourceId;
  /**
   * Null when the source has terms of its own and no licence with a name.
   */
  license: string | null;
  license_url: string | null;
  name: string;
  /**
   * What the source asks to be shown with its figures, in its words.
   */
  notice: string | null;
  url: string;
}
export interface Technical {
  ema_200d: Reading;
  macd_histogram: Reading;
  macd_line: Reading;
  macd_signal: Reading;
  /**
   * Twice the 350-day average. Its verdict is the Pi Cycle Top.
   */
  pi_cycle_level: Reading;
  rsi_14d: Reading;
  sma_111d: Reading;
  sma_350d: Reading;
  volume_delta_24h: Reading;
}
export interface TrendScore {
  components: Component[];
  score: number;
  tier: Tier;
}
export interface Component {
  id: ComponentId;
  /**
   * Null when the component had no data. It then has no weight either.
   */
  score: number | null;
  weight_pct: number;
}
