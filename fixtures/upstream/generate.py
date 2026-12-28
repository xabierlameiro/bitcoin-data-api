"""Writes what the upstreams of each domain would answer. Invented."""

import json
import math
import random
from datetime import date, datetime, timedelta, timezone
from pathlib import Path
from statistics import NormalDist

random.seed(20261222)
DAY = 1_797_811_200_000  # 2026-12-21T00:00:00Z
FIVE_MINUTES = 300_000
NOW_MS = 1_797_951_875_507  # The moment the tests run at.


def candle(opened: int, length: int, volume: float, taker_buys: float) -> list:
    low, high = 44_100.5, 46_890.13
    return [
        opened,
        "46012.40000000",
        f"{high:.8f}",
        f"{low:.8f}",
        "44870.55000000",
        f"{volume:.3f}",
        opened + length - 1,
        "912345678.12",
        180,
        f"{taker_buys:.3f}",
        "456123987.45",
        "0",
    ]


def futures() -> list:
    candles = []
    for index in range(288):
        volume = random.uniform(80, 900)
        opened = DAY + 180 * FIVE_MINUTES + index * FIVE_MINUTES
        candles.append(
            candle(opened, FIVE_MINUTES, volume, volume * random.uniform(0.4, 0.58))
        )
    return candles


def price() -> dict:
    return {
        "coingecko": {
            "id": "bitcoin",
            "market_data": {
                "current_price": {"usd": 44_871, "eur": 41_975},
                "market_cap": {"usd": 903_271_442_619},
                "total_volume": {"usd": 23_117_904_551},
                "price_change_percentage_24h": -1.13482,
                "price_change_percentage_7d": 0.07359,
                "price_change_percentage_30d": -25.4158,
            },
        },
        "futures": futures(),
        "spot": [
            candle(DAY, 86_400_000, 20_757.33871, 10_120.5),
            candle(DAY + 86_400_000, 86_400_000, 9_001.2, 4_400.1),
        ],
    }


def valuation() -> list:
    rows = []
    for index in range(90):
        flow_in = random.uniform(15_000, 32_000)
        day = date(2026, 9, 23) + timedelta(days=index)
        rows.append(
            {
                "asset": "btc",
                "time": f"{day}T00:00:00.000000000Z",
                "CapMVRVCur": f"{1.6 - index * 0.007 + random.uniform(-0.05, 0.05):.18f}",
                "FlowInExNtv": f"{flow_in:.8f}",
                "FlowOutExNtv": f"{flow_in + random.uniform(-9_000, 9_000):.8f}",
                "SplyExNtv": f"{2_712_345.678 - index * 310:.8f}",
            }
        )
    # Not every figure of the last day is out yet.
    del rows[-1]["FlowOutExNtv"]
    return rows


def onchain() -> dict:
    hash_rates = [
        1.02e21 + 9e19 * math.sin(index / 40) + random.uniform(-6e19, 6e19)
        for index in range(365)
    ]
    return {
        "/api/mempool": {"count": 90_457, "vsize": 39_247_313, "total_fee": 5_843_100},
        "/api/v1/fees/precise": {
            "fastestFee": 1,
            "halfHourFee": 0.5,
            "hourFee": 0.201,
            "economyFee": 0.2,
            "minimumFee": 0.1,
        },
        "/api/v1/mining/hashrate/3d": {
            "currentHashrate": 866108764234209300000,
            "currentDifficulty": 134676186573113.9,
        },
        "/api/v1/difficulty-adjustment": {
            "difficultyChange": -4.863451654326201,
            "remainingBlocks": 576,
            "nextRetargetHeight": 981_792,
        },
        "/api/v1/mining/hashrate/1y": {
            "hashrates": [
                {"timestamp": 1_766_448_000 + index * 86_400, "avgHashrate": rate}
                for index, rate in enumerate(hash_rates)
            ]
        },
        "/api/v1/mining/reward-stats/144": {"totalReward": "45374217018"},
        "/api/v1/mining/blocks/rewards/1y": [
            {
                "avgRewards": random.randint(312_600_000, 316_000_000),
                "USD": random.randint(44_000, 98_000),
            }
            for _ in range(320)
        ],
        "/v4/timeseries/asset-metrics": {"data": valuation()},
        "/api/v3/simple/price": {
            "tether": {"usd_market_cap": 170034390224.8618},
            "usd-coin": {"usd_market_cap": 69008612992.98584},
            "bitcoin": {"usd_market_cap": 911721813321.0809},
        },
        # Not an answer: the stored closes, oldest first.
        "closes": [round(random.uniform(44_000, 98_000), 2) for _ in range(365)],
    }


def marked(listed: dict) -> dict:
    """The same contract as Binance gives it, with the price of its volatility."""
    _, expiry, strike, side = listed["instrument_name"].split("-")
    expires = datetime.strptime(expiry, "%d%b%y").replace(hour=8, tzinfo=timezone.utc)
    years = (expires.timestamp() - NOW_MS / 1000) / 86_400 / 365
    forward, strike, volatility = listed["underlying_price"], float(strike), listed["mark_iv"] / 100
    spread = volatility * math.sqrt(years)
    d1 = math.log(forward / strike) / spread + spread / 2
    cdf = NormalDist().cdf
    call = forward * cdf(d1) - strike * cdf(d1 - spread)
    price = call if side == "C" else call - forward + strike
    return {
        "symbol": f"BTC-{expires:%y%m%d}-{strike:.0f}-{side}",
        "markPrice": f"{price:.8f}",
        "markIV": f"{volatility:.8f}",
        "delta": f"{cdf(d1) - (side == 'P'):.8f}",
    }


def options() -> dict:
    book = []
    # Days with one digit, a daily expiry before the Friday, one month and beyond.
    for expiry, forward, days in (
        ("23DEC26", 45_460, 1),
        ("25DEC26", 45_466, 3),
        ("1JAN27", 45_490, 10),
        ("15JAN27", 45_540, 24),
        ("22JAN27", 45_570, 31),
        ("26MAR27", 45_780, 94),
    ):
        for strike in range(24_000, 82_000, 2_000 if days > 20 else 1_000):
            distance = math.log(strike / forward) / math.sqrt(days / 365)
            smile = 62 - 9 * distance + 4 * distance**2
            for side in "CP":
                book.append(
                    {
                        "instrument_name": f"BTC-{expiry}-{strike}-{side}",
                        "open_interest": round(random.expovariate(1 / 180), 1),
                        "mark_iv": round(smile + random.uniform(-0.4, 0.4), 2),
                        "underlying_price": forward + 0.25,
                    }
                )
    marks = [marked(listed) for listed in book]
    # The exchange lists them in no order, and some have no quote.
    random.shuffle(book)
    for listed in book[::40]:
        listed["mark_iv"] = 0.0
    return {
        "/fapi/v1/premiumIndex": {
            "symbol": "BTCUSDT",
            "markPrice": "45461.20000000",
            "indexPrice": "45480.11000000",
            "lastFundingRate": "0.00006749",
            "nextFundingTime": 1_797_984_000_000,
            "time": 1_797_951_875_003,
        },
        "/api/v2/public/get_volatility_index_data": {
            "result": {
                "data": [
                    [1_797_944_400_000, 63.78, 64.27, 63.78, 64.2],
                    [1_797_948_000_000, 64.2, 64.46, 64.18, 64.35],
                ]
            }
        },
        "/api/v2/public/get_book_summary_by_currency": {"result": book},
        "/api/v2/public/get_index_price": {"result": {"index_price": 45461.17}},
        "/eapi/v1/mark": marks,
    }


def table(rows: list) -> str:
    cells = ("".join(f"<td><p>&#xa0;<span>{cell}</span></p></td>" for cell in row) for row in rows)
    return "<table>" + "".join(f"<tr>{row}</tr>" for row in cells) + "</table>"


def signed(value: int) -> str:
    return f"{'-' if value < 0 else '+'}</span><span>&#xa0; {abs(value):,}"


def macro() -> dict:
    """The same figures as each publisher gives them and as FRED does."""
    week, before = date(2026, 12, 16), date(2026, 12, 9)
    assets, assets_change = 6_612_347, -8_459
    cash, cash_change = 791_238, 23_571
    long_date = "%b %d, %Y"
    header = [f"Wednesday<br>{week:{long_date}}", "Change since"]
    days = ["Wednesday", "Wednesday"], [f"{before:{long_date}}", "Dec 17, 2025"]
    h41 = table(
        [
            ["Credit", "Averages of daily figures", header[0]],
            [f"Week ended<br>{week:{long_date}}", "Change from week ended"],
            days[1],
            ["U.S. Treasury, General Account", f"{cash:,}", signed(cash_change), signed(5), "901,002"],
        ]
    ) + table(
        [
            ["Assets", "Eliminations from consolidation", *header],
            *days,
            ["Total assets", "(0)", f"{assets:,}", signed(assets_change), signed(7)],
        ]
    )

    names = "Jan. Feb. Mar. Apr. May June July Aug. Sept. Oct. Nov. Dec.".split()
    months = [date(2025 + (6 + index) // 12, (6 + index) % 12 + 1, 1) for index in range(17)]
    money = [round(21_400 * 1.0047**index + random.uniform(-20, 20), 1) for index in range(17)]
    h6 = table(
        [
            ["Date", "Seasonally adjusted", "Not seasonally adjusted"],
            ["M1 <sup>1</sup>", "M2 <sup>2</sup>", "Monetary base"],
            *(
                [f"{names[month.month - 1]} {month.year}", "18,000.1", f"{value:,}", "2,400.2"]
                for month, value in zip(months, money)
            ),
        ]
    )

    prices = {month: round(321.4 * 1.0026**index, 3) for index, month in enumerate(months)}
    del prices[date(2025, 10, 1)]  # Never published.
    yields = [
        (date(2026, 12, 21) - timedelta(days=back), round(random.uniform(4.4, 4.9), 2))
        for back in (0, 3, 4, 5, 6)
    ]
    parked = [
        (date(2026, 12, 22) - timedelta(days=back), random.randint(150_000_000, 21_000_000_000))
        for back in range(24)
        if (date(2026, 12, 22) - timedelta(days=back)).weekday() < 5
    ]
    dollar = [100.0]
    for _ in range(63):
        dollar.append(round(dollar[-1] * random.uniform(0.993, 1.007), 4))
    sessions = [date(2026, 12, 22) - timedelta(days=back) for back in range(90, -1, -1)]
    sessions = [day for day in sessions if day.weekday() < 5][-64:]

    def fred(rows: list) -> dict:
        return {"observations": [{"date": str(day), "value": str(value)} for day, value in rows]}

    return {
        "h41": h41,
        "h6": h6,
        "effr": {
            "refRates": [
                {
                    "effectiveDate": "2026-12-21",
                    "type": "EFFR",
                    "percentRate": 3.89,
                    "targetRateFrom": 3.75,
                    "targetRateTo": 4.0,
                }
            ]
        },
        "reverserepo": {
            "repo": {
                "operations": [
                    {"operationDate": str(day), "note": "", "totalAmtAccepted": amount}
                    for day, amount in parked
                ]
            }
        },
        "treasury": 'Date,"1 Mo","10 Yr","30 Yr"\n'
        + "".join(f"{day:%m/%d/%Y},4.31,{value},5.4\n" for day, value in yields),
        "bls": {
            "status": "REQUEST_SUCCEEDED",
            "Results": {
                "series": [
                    {
                        "data": [
                            {
                                "year": str(month.year),
                                "period": f"M{month.month:02}",
                                "value": str(prices.get(month, "-")),
                            }
                            for month in reversed(months)
                        ]
                    }
                ]
            },
        },
        "fred": {
            "DFEDTARL": fred([("2026-12-22", 3.75)] * 2),
            "DFEDTARU": fred([("2026-12-22", 4.0)] * 2),
            "EFFR": fred([("2026-12-22", "."), ("2026-12-21", 3.89)]),
            "M2SL": fred(list(zip(months, money))[:2:-1]),
            "CPIAUCSL": fred([(month, prices.get(month, ".")) for month in reversed(months)]),
            "DGS10": fred(yields),
            "WALCL": fred([(week, assets), (before, assets - assets_change)]),
            "WTREGEN": fred([(week, cash), (before, cash - cash_change)]),
            "RRPONTSYD": fred([(day, amount / 1e9) for day, amount in parked]),
        },
        # Not answers: a dollar series and the stored closes, oldest first.
        "dollar": [[str(day), value] for day, value in zip(sessions, dollar)],
        "closes": [
            [str(date(2026, 12, 21) - timedelta(days=back)), round(random.uniform(44_000, 98_000), 2)]
            for back in range(99, -1, -1)
        ],
    }


def news() -> dict:
    """A feed with more entries than are kept, and what the model says of each."""
    published = datetime(2026, 12, 22, 14, 50, 11, tzinfo=timezone.utc)
    entries, scores = [], []
    for index in range(23):
        title = f"Bitcoin headline {index}: up {random.randint(1, 9)}% in “thin” trading – S&P flat"
        link = f"https://news.example/{index}?utm_source=rss_feed&utm_medium=rss"
        if index % 2:
            title = f"<![CDATA[{title}]]>"
        else:
            title = title.replace("S&P", "stocks")
        entries.append(
            f"<item>\n<title>{title}</title>\n"
            f"<pubDate>{published:%a, %d %b %Y %H:%M:%S} +0000</pubDate>\n"
            f"<link><![CDATA[{link}]]></link>\n"
            "<description><![CDATA[<p>Never stored.</p>]]></description>\n</item>"
        )
        published -= timedelta(seconds=random.randint(600, 30_000))
        sentiment = random.choice(["bullish", "bearish", "neutral"])
        sign = {"bullish": 1, "bearish": -1, "neutral": 0}[sentiment]
        scores.append(
            {
                "sentiment": sentiment,
                "sentiment_score": sign * random.randint(1, 9) / 10,
                "confidence": random.randint(5, 9) / 10,
                "category": random.choice(["Macro", "On-chain", "Institutional", "Other"]),
                "themes": ["Theme one", "Theme two"][: random.randint(1, 2)],
                "summary": f"What happened, {index}.",
            }
        )
    channel = "<title>News</title><link>https://news.example</link>"
    feed = f'<?xml version="1.0"?><rss><channel>{channel}{"".join(entries)}</channel></rss>'
    return {"feed": feed, "scores": scores[:20]}


def tool_answer(answer: dict) -> str:
    """As the MCP server sends it."""
    result = {"content": [{"type": "text", "text": json.dumps(answer)}]}
    return f"event: message\ndata: {json.dumps({'result': result, 'jsonrpc': '2.0', 'id': 1})}\n\n"


def minute(opened: datetime, price: float) -> list:
    start = int(opened.timestamp() * 1000)
    text = f"{price:.2f}"
    return [start, text, text, text, text, "1.0", start + 59_999, text, 1, "0.5", text, "0"]


def institutional() -> dict:
    """What the old collector reads and, with the same flows, what the new one does."""
    funds = {
        "IBIT": 698_460.8496, "FBTC": 168_861.3, "GBTC": 115_971.4, "BTC": 61_820.7,
        "BITB": 33_572.1, "ARKB": 27_095.8, "HODL": 14_024.2, "MSBT": 0,
        "BRRR": 5_810.9, "EZBC": 5_399.0, "BTCO": 4_950.4, "BTCW": 2_027.3,
    }  # fmt: skip
    copied = {**funds, "IBIT": 700_745.6}
    rows = "".join(
        f'<tr><td data-title="Symbol">{fund}:NYSE</td><!-- <a>News</a></td> -->'
        f'<td class="x" data-title="BTC">{held:,.1f}</td>'
        f'<td data-title="Value">${held * 44_000:,.0f}</td></tr>\n'
        for fund, held in copied.items()
    )
    flows = {fund: round(random.uniform(-9e7, 9e7), 2) for fund in funds}
    flows |= {"HODL": 0, "BTCW": None}
    reported = [
        {"ticker": fund, "netFlowUsdM": round((flow or 0) / 1e6, 1)} for fund, flow in flows.items()
    ]
    total = round(sum(flow or 0 for flow in flows.values()) / 1e6, 1)
    markets = [f"BTCUSDT_PERP.{index}" for index in range(27)]
    day = DAY // 1000

    def held(fund: str, balance: int, source: str) -> dict:
        return {
            "fund": fund,
            "date": "2026-12-18",
            "net_flow_btc": 12.5,
            "net_flow_usd": 550_000,
            "total_holdings_btc": balance,
            "total_aum_usd": balance * 44_000,
            "source": source,
        }

    return {
        "blackrock": 'iShares Bitcoin Trust ETF\nFund Holdings as of,"Dec 21, 2026"\n\n'
        "Ticker,Name,Market Value,Weight (%),Units,Market Currency\n"
        '"BTC","BITCOIN","31,564,249,021.69","100.00","698,460.84960","BTC"\n',
        "bitwise": "<a>Holdings</a><h2>Holdings</h2><p>Data as of:</p><p>12/22/2026</p>"
        "<th>Name<i>Sort</i></th><i>Sort</i><th>Ticker<i>Sort</i></th>"
        "<th>Asset in Trust<i>Sort</i></th><th>Market Value<i>Sort</i></th>"
        "<td>BITCOIN</td><td>BTC</td><td>32,596.36</td><td>$1,503,002,453.36</td>",
        "bitbo": '<th data-title="BTC"># of BTC</th>'
        f'<td data-title="BTC">{sum(copied.values()):,.1f}</td>'
        '<td class="td-last-updated" data-title="Last Updated">\n December 22, 2026 </td>'
        f'<th data-title="Symbol">Symbol:Exchange</th><th data-title="BTC"># of BTC</th>{rows}',
        "tftc": {
            "days": [
                {
                    "date": "2026-12-21",
                    "netFlowUsd": round(sum(flow or 0 for flow in flows.values()), 2),
                    "btcCloseUsd": 44_672,
                    "perEtfUsd": flows,
                },
                {"date": "2026-12-22", "netFlowUsd": None, "btcCloseUsd": 46_984},
            ]
        },
        "flows": tool_answer(
            {
                "days": [
                    {"date": "2026-12-21", "totalUsdM": total, "funds": reported},
                    {
                        "date": "2026-12-22",
                        "totalUsdM": -30.5,
                        "funds": [{**reported[0], "netFlowUsdM": None}, *reported[1:]],
                    },
                ]
            }
        ),
        "close": [minute(datetime(2026, 12, 21, 21, tzinfo=timezone.utc), 44_672)],
        "balances": tool_answer(
            {
                "assets": [
                    {
                        "asset": "BTC",
                        "coins": sum(funds.values()),
                        "netAssetsUsd": sum(funds.values()) * 46_000,
                        "funds": [
                            {
                                "ticker": fund,
                                "coins": held or None,
                                "coinsBasis": "estimated" if fund == "FBTC" else "reported",
                                "date": "2026-12-21",
                            }
                            for fund, held in funds.items()
                        ],
                    }
                ]
            }
        ),
        "price": {"symbol": "BTCUSDT", "price": "47116.50000000"},
        "markets": [
            {"symbol": symbol, "base_asset": "BTC", "is_perpetual": True} for symbol in markets
        ]
        + [{"symbol": "BTCUSDT.Z", "base_asset": "BTC", "is_perpetual": False}],
        "liquidations": {
            symbol: {
                "symbol": symbol,
                "history": [
                    {"t": day, "l": random.uniform(0, 5e6), "s": random.uniform(0, 5e6)},
                    {"t": day + 86_400, "l": 1.5, "s": 2.5},
                ],
            }
            for symbol in markets
        },
        # Not an answer: the funds of the last item stored.
        "stored": [
            held("FBTC", 168_990, "fidelity_research_quote"),
            held("MSBT", 11_709, "bitbo_etf_tracker"),
        ],
    }


for name, answers in (
    ("price", price()),
    ("onchain", onchain()),
    ("options", options()),
    ("macro", macro()),
    ("news", news()),
    ("institutional", institutional()),
):
    path = Path(__file__).with_name(f"{name}.json")
    path.write_text(json.dumps(answers, separators=(",", ":")) + "\n")
