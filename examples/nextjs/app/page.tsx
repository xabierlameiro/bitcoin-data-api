import { connection } from "next/server";
import { getSnapshot, type MissingReason } from "@/lib/snapshot";
import type {
  BitcoinSnapshot,
  Reading,
  Signal,
  SignalId,
  StandsInFor,
  Unit,
} from "@/lib/snapshot.gen";

// Each Record is exhaustive: a new value in the schema fails the type check.
const reasons: Record<MissingReason, string> = {
  read_failed: "the stored figure could not be read",
  not_collected: "not collected yet",
  source_unavailable: "the source did not answer",
  implausible_source: "the source sent an impossible figure",
  stale: "the last figure is too old",
  insufficient_history: "not enough history to calculate it",
};

const units: Record<Unit, (amount: string) => string> = {
  usd: (n) => `$${n}`,
  usd_billions: (n) => `$${n} billion`,
  usd_per_ounce: (n) => `$${n} per ounce`,
  btc: (n) => `${n} BTC`,
  percent: (n) => `${n}%`,
  ratio: (n) => n,
  index: (n) => n,
  sat_per_vbyte: (n) => `${n} sat/vB`,
  transactions: (n) => `${n} transactions`,
  megabytes: (n) => `${n} MB`,
  exahash_per_second: (n) => `${n} EH/s`,
  difficulty: (n) => n,
  sigma: (n) => `${n} standard deviations`,
  score: (n) => `${n} out of 100`,
};

const proxies: Record<StandsInFor, string> = {
  short_term_holder_realized_price: "short-term holder realised price",
  long_term_holder_realized_price: "long-term holder realised price",
  reported_holdings: "reported holdings",
};

const signalNames: Record<SignalId, string> = {
  etf_flow_7d: "ETF flow, 7 days",
  dollar_1d: "Dollar, 1 day",
  mvrv: "MVRV",
  exchange_netflow_7d: "Exchange net flow, 7 days",
  fed_liquidity_7d: "Fed liquidity, 7 days",
  m2_yoy: "M2, year on year",
  funding_rate: "Funding rate",
};

const number = new Intl.NumberFormat("en-US", { maximumFractionDigits: 2 });
const signed = new Intl.NumberFormat("en-US", {
  maximumFractionDigits: 2,
  signDisplay: "exceptZero",
});

function Missing({ reason }: { reason: MissingReason }) {
  return (
    <>
      <span aria-hidden="true">— </span>
      <span className="note">Not available: {reasons[reason]}</span>
    </>
  );
}

function Figure({ reading, format = number }: { reading: Reading; format?: Intl.NumberFormat }) {
  if (reading.status === "unavailable") {
    return <Missing reason={reading.reason} />;
  }
  return (
    <>
      {units[reading.unit](format.format(reading.value))}
      <span className="note">
        {" "}
        {reading.status === "proxy" && `stand-in for ${proxies[reading.stands_in_for]}, `}
        as of <time dateTime={reading.observed_at}>{reading.observed_at.slice(0, 10)}</time>
      </span>
    </>
  );
}

function SignalResult({ signal }: { signal: Signal }) {
  switch (signal.status) {
    case "unavailable":
      return <Missing reason={signal.reason} />;
    case "proxy":
      return <>No verdict (stand-in figure)</>;
    case "measured":
      return <>{signal.verdict ?? "No verdict"}</>;
  }
}

function Confluence({ confluence }: { confluence: BitcoinSnapshot["confluence"] }) {
  const { direction, agreeing, informed, total, signals } = confluence;
  return (
    <section aria-labelledby="confluence">
      <h2 id="confluence">Confluence</h2>
      {direction === null ? (
        <p>
          <strong>No verdict.</strong> Only {informed} of {total} signals had data, with less than
          half of the weight.
        </p>
      ) : (
        <p>
          <strong className="verdict">{direction}</strong>: {agreeing} of {total} signals agree,{" "}
          {informed} had data.
        </p>
      )}
      <table>
        <thead>
          <tr>
            <th scope="col">Signal</th>
            <th scope="col">Weight</th>
            <th scope="col">Verdict</th>
          </tr>
        </thead>
        <tbody>
          {signals.map((signal) => (
            <tr key={signal.id}>
              <th scope="row">{signalNames[signal.id]}</th>
              <td>{signal.weight_pct}%</td>
              <td>
                <SignalResult signal={signal} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

function Snapshot({ snapshot }: { snapshot: BitcoinSnapshot }) {
  const { price, onchain, derivatives, technical, news } = snapshot;
  const figures: [string, Reading][] = [
    ["MVRV", onchain.mvrv],
    ["Exchange net flow, 7 days", onchain.exchange_netflow_7d],
    ["Funding, annualised", derivatives.funding_annualised],
    ["RSI, 14 days", technical.rsi_14d],
    ["Pi Cycle level", technical.pi_cycle_level],
    ["Fear and greed", news.fear_and_greed],
  ];

  return (
    <>
      <p className="note">
        Generated at <time dateTime={snapshot.generated_at}>{snapshot.generated_at}</time>
      </p>

      <section aria-labelledby="price">
        <h2 id="price">Price</h2>
        <dl>
          <dt>Spot</dt>
          <dd className="spot">
            <Figure reading={price.spot} />
          </dd>
          <dt>Change in 24 hours</dt>
          <dd>
            <Figure reading={price.change_24h} format={signed} />
          </dd>
        </dl>
      </section>

      <Confluence confluence={snapshot.confluence} />

      <section aria-labelledby="figures">
        <h2 id="figures">Figures</h2>
        <dl>
          {figures.map(([label, reading]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>
                <Figure reading={reading} />
              </dd>
            </div>
          ))}
        </dl>
      </section>

      <footer>
        <h2>Sources</h2>
        <ul>
          {snapshot.sources.map((source) => (
            <li key={source.id}>
              <a href={source.url}>{source.name}</a>
              {source.license !== null && (
                <>
                  {", "}
                  {source.license_url !== null ? (
                    <a href={source.license_url}>{source.license}</a>
                  ) : (
                    source.license
                  )}
                </>
              )}
              {source.notice !== null && <p className="note">{source.notice}</p>}
            </li>
          ))}
        </ul>
      </footer>
    </>
  );
}

export default async function Page() {
  // Render per request, so the build does not need the API. The fetch is still cached.
  await connection();
  const snapshot = await getSnapshot();

  return (
    <main>
      <h1>Bitcoin snapshot</h1>
      {snapshot === null ? (
        <p>The figures are not available right now. Try again in a few minutes.</p>
      ) : (
        <Snapshot snapshot={snapshot} />
      )}
      <p>This is not financial advice.</p>
    </main>
  );
}
