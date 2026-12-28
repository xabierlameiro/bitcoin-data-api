"""Writes full.json and gaps.json: invented items in the shape the collectors store.

No figure or headline here was published by anyone. Both files are set on
2026-12-22 and come out the same on every run.
"""

import json
import random
import uuid
from datetime import date, datetime, timedelta, timezone
from pathlib import Path

NOW = datetime(2026, 12, 22, 15, 0, tzinfo=timezone.utc)
FUNDS = {
    "IBIT": (700_000, "blackrock_holdings_csv"),
    "FBTC": (180_000, "fidelity_research_quote"),
    "GBTC": (150_000, "bitbo_etf_tracker"),
    "BITB": (40_000, "bitwise_fund_page"),
    "ARKB": (30_000, "av_etf_profile"),
}
PUBLISHERS = ["CNBC", "NewsBTC", "Kitco", "investingLive", "Seeking Alpha"]


def stamp(moment):
    return moment.strftime("%Y-%m-%dT%H:%M:%S.000Z")


def daily_bars(rng):
    bars, close = [], 40_000.0
    for age in range(600, 0, -1):
        opened = close
        close = round(close * (1 + rng.gauss(0.001, 0.02)), 2)
        day = NOW.date() - timedelta(days=age)
        bars.append({
            "symbol": "BTCUSD", "date": str(day), "timestamp": f"{day}T00:00:00.000Z",
            "open": opened, "close": close,
            "high": round(max(opened, close) * 1.01, 2),
            "low": round(min(opened, close) * 0.99, 2),
            "volume": round(rng.uniform(1e4, 5e4), 3),
        })
    return bars


def price(spot):
    return {
        "symbol": "BTCUSD", "timestamp": stamp(NOW), "source": "coingecko",
        "price_usd": spot, "market_cap_usd": spot * 20_100_000, "volume_24h_usd": 31_234_567_890,
        "price_change_24h_pct": -1.237, "price_change_7d_pct": 4.318, "price_change_30d_pct": -7.904,
        "cvd_24h_btc": -1843.25,
    }


def dollar_index(moment, value):
    days = [moment.date() - timedelta(days=back) for back in range(4, -1, -1)]
    return {
        "date": str(days[-1]), "value": value, "change_1d": -0.46, "change_pct_1d": -0.471,
        "source": "ecb_rates_fed_weights",
        "history": [{"date": str(day), "value": round(value + 0.46 * back, 2)}
                    for back, day in zip(range(4, -1, -1), days)],
    }


def macro(rng, moment):
    return {
        "indicator": "COMPOSITE", "snapshot_at": stamp(moment),
        "fed_funds": {"date": str(moment.date() - timedelta(days=1)), "target_rate_lower": 3.25,
                      "target_rate_upper": 3.5, "effective_rate": 3.38, "source": "new_york_fed"},
        "m2": {"date": "2026-11-01", "value_billions_usd": 22_812.4, "yoy_change_pct": 4.87,
               "mom_change_pct": 0.3, "source": "federal_reserve_h6"},
        "cpi": {"date": "2026-11-01", "index_value": 331.2, "yoy_change_pct": 2.94,
                "mom_change_pct": 0.2, "series_id": "CUSR0000SA0"},
        "dollar_index": dollar_index(moment, round(98 + rng.gauss(0, 0.6), 3)),
        "gold": {"date": str(moment.date()), "price_usd_oz": 4_123.4, "source": "national_bank_of_ukraine"},
        "ten_yr_yield": {"date": str(moment.date() - timedelta(days=1)), "yield_pct": 4.61,
                         "change_1d": 0.02, "series_id": "treasury_par_10y"},
        "fed_net_liquidity": {"fed_balance_sheet_bil": 6_600.5, "reverse_repo_bil": 10.2,
                              "tga_bil": 850.3, "net_liquidity_bil": round(5_740 + rng.gauss(0, 20), 1),
                              "change_7d_bil": -131.7, "change_7d_pct": -2.24, "as_of_date": "2026-12-16"},
        "dollar_btc_correlation_30d": -0.273,
    }


def onchain(rng, moment):
    return {
        "metric": "MEMPOOL", "timestamp": stamp(moment), "source": "mempool_space",
        "pending_tx_count": 48_231, "total_fees_btc": 0.41873, "mempool_size_mb": 27.46,
        "min_fee_sat_vb": 1, "fee_rate_25th_percentile_sat_vb": 1.6,
        "fee_rate_50th_percentile_sat_vb": 2.7, "fee_rate_75th_percentile_sat_vb": 4.1,
        "fee_rate_fastest_sat_vb": 6.2, "hash_rate_th_s": 1_043_210_000, "difficulty": 1.4873e14,
        "difficulty_retarget_pct": -6.12, "block_height": 981_404,
        "hash_ribbon_ema_30": 1021.4, "hash_ribbon_ema_60": 1033.9, "hash_ribbon_signal": "bearish",
        "puell_multiple": 0.83, "mvrv": round(1.42 + rng.gauss(0, 0.04), 4), "mvrv_z_score": -0.61,
        "exchange_reserve_btc": 2_612_345.6, "exchange_netflow_24h_btc": round(rng.gauss(-900, 3_000), 2),
        "exchange_netflow_7d_btc": -8_412.7, "ssr": 6.83,
        "usdt_market_cap_usd": 187_300_000_000, "usdc_market_cap_usd": 76_400_000_000,
        "realized_price_sth_proxy": 71_234.5, "realized_price_lth_proxy": 68_432.1,
        "coinmetrics_as_of": str(moment.date() - timedelta(days=1)),
        "coinmetrics_status": "ok", "exchange_flow_status": "ok",
    }


def sessions(rng):
    rows, day = [], date(2026, 9, 28)
    while day <= date(2026, 12, 18):
        if day.weekday() < 5:
            flows = []
            for fund, (held, source) in FUNDS.items():
                btc = round(rng.gauss(0, held / 400), 2)
                flows.append({
                    "fund": fund, "date": str(day - timedelta(days=1)), "net_flow_btc": btc,
                    "net_flow_usd": round(btc * 75_000, 2), "total_holdings_btc": held,
                    "total_aum_usd": held * 75_000, "source": source,
                })
            unlisted = 412.5
            rows.append({
                "entity": "ETF_AGGREGATE", "date": str(day), "flows": flows,
                "total_net_flow_btc": round(sum(f["net_flow_btc"] for f in flows) + unlisted, 2),
                "total_net_flow_usd": round(sum(f["net_flow_usd"] for f in flows) + unlisted * 75_000, 2),
                "total_holdings_btc": sum(held for held, _ in FUNDS.values()),
                "flow_source_status": "tftc_dataset", "collected_on": stamp(NOW),
                "liquidations_long_24h_usd": 243_100_000, "liquidations_short_24h_usd": 87_650_000,
                "liquidations_total_24h_usd": 330_750_000,
            })
        day += timedelta(days=1)
    return rows


def funding(rng, moment):
    rate = round(rng.gauss(0.006, 0.004), 6)
    return {
        "exchange": "binance", "symbol": "BTCUSDT", "timestamp": stamp(moment), "source": "binance",
        "funding_rate": rate / 100, "funding_rate_pct": rate, "annualized_rate_pct": round(rate * 3 * 365, 4),
        "next_funding_at": "2026-12-22T16:00:00.000Z",
    }


def options():
    return {
        "exchange": "binance_options", "timestamp": stamp(NOW), "source": "binance",
        "implied_volatility_30d": 47.31, "skew_25d_1m_pct": -4.12,
    }


def deribit_options():
    """As the Node collector stores them."""
    return {
        "exchange": "deribit", "timestamp": stamp(NOW), "source": "deribit", "dvol_30d": None,
        "skew_25d_1m_pct": -4.12, "max_pain_price_usd": 80_000, "max_pain_expiry": "2026-12-25",
        "put_call_ratio": 0.64, "underlying_price_usd": 75_100,
    }


def headlines(rng):
    items = []
    for index in range(14):
        published = NOW - timedelta(hours=index * 3 + 1)
        key = str(uuid.UUID(int=rng.getrandbits(128), version=4))
        items.append({
            "id": key, "title": f"Invented headline number {index + 1}",
            "source_name": PUBLISHERS[index % len(PUBLISHERS)],
            "source_url": f"https://example.com/news/{index + 1}",
            "published_at": stamp(published), "fetched_at": stamp(NOW), "tags": [], "language": "en",
            "classification": {
                "news_item_id": key, "sentiment": "bearish" if index % 3 else "bullish",
                "sentiment_score": 0.1, "confidence": 0.8, "category": "Other", "themes": [],
                "summary": "Invented.", "model_id": "example", "classified_at": stamp(NOW),
            },
        })
    return items


def predictions(rng, bars):
    closes = {bar["date"]: bar["close"] for bar in bars}
    items = []
    for age in range(120, -1, -1):
        # A day with two runs, to see that only the last one counts.
        for hour in (9, 14) if age == 40 else (14,):
            made = (NOW - timedelta(days=age)).replace(hour=hour, minute=30)
            base = closes.get(str(made.date()), bars[-1]["close"])
            targets = []
            for days in (7, 30, 90):
                move = rng.gauss(0, 0.03)
                target = round(base * (1 + move), 2)
                targets.append({
                    "timeframe_days": days, "target_price_usd": target,
                    "low_bound_usd": round(target * 0.95, 2), "high_bound_usd": round(target * 1.05, 2),
                    "confidence": 0.62,
                    "direction": "neutral" if abs(move) < 0.005 else "bullish" if move > 0 else "bearish",
                })
            items.append({
                "pk": "PREDICTION", "id": str(uuid.UUID(int=rng.getrandbits(128), version=4)),
                "created_at": stamp(made), "data_snapshot_at": stamp(made - timedelta(minutes=30)),
                "baseline_price_usd": base, "price_targets": targets, "prompt_version": "v1.0.0",
                "rationale": "Invented.", "key_signals": ["An invented signal"], "risks": ["An invented risk"],
                "model": {"model_id": "example", "provider": "amazon", "model_name": "Example",
                          "max_tokens": 1000, "temperature": 0.2},
            })
    return items


def full():
    rng = random.Random(20261222)
    bars = daily_bars(rng)
    # Three readings a day are enough to see that the last one stands.
    moments = [NOW - timedelta(hours=8 * step) for step in range(30 * 3, -1, -1)]
    return {
        "price-snapshots": [price(round(bars[-1]["close"] * 1.012, 2))],
        "daily-ohlcv": bars,
        "macro-snapshots": [macro(rng, moment) for moment in moments],
        "onchain-snapshots": [onchain(rng, moment) for moment in moments],
        "institutional-snapshots": sessions(rng),
        "options-snapshots": [*(funding(rng, moment) for moment in moments), options()],
        "news-items": headlines(rng),
        "predictions": predictions(rng, bars),
    }


def gaps():
    """The same day with sources down, figures withheld and little history."""
    tables = full()
    tables["daily-ohlcv"] = tables["daily-ohlcv"][-120:]
    for table in ("macro-snapshots", "onchain-snapshots"):
        tables[table] = tables[table][-6:]
    del tables["price-snapshots"][0]["cvd_24h_btc"]
    latest = tables["macro-snapshots"][-1]
    latest["gold"] = None
    for field in ("dollar_index", "cpi", "fed_net_liquidity", "dollar_btc_correlation_30d"):
        del latest[field]
    latest = tables["onchain-snapshots"][-1]
    latest["exchange_flow_status"] = "withheld"
    for field in ("exchange_reserve_btc", "exchange_netflow_24h_btc", "exchange_netflow_7d_btc",
                  "block_height", "mvrv_z_score", "puell_multiple", "ssr", "fee_rate_fastest_sat_vb"):
        del latest[field]
    # A drain no exchange has had, from before the collector checked its figures.
    tables["onchain-snapshots"][-4]["exchange_netflow_24h_btc"] = -98_000
    for session in tables["institutional-snapshots"][-2:]:
        session["flow_source_status"] = "unavailable"
        session["total_net_flow_btc"] = session["total_net_flow_usd"] = 0
        for fund in session["flows"]:
            fund["net_flow_btc"] = fund["net_flow_usd"] = 0
    for field in ("liquidations_long_24h_usd", "liquidations_short_24h_usd", "liquidations_total_24h_usd"):
        del tables["institutional-snapshots"][-1][field]
    tables["options-snapshots"][-1] = deribit_options()
    for item in tables["news-items"][:4]:
        del item["classification"]
    tables["predictions"] = tables["predictions"][-3:]
    # Overtaken by the price, and against the confluence.
    for target in tables["predictions"][-1]["price_targets"]:
        target.update(target_price_usd=40_000, low_bound_usd=35_000, high_bound_usd=45_000, direction="bearish")
    return tables


def write(name, tables):
    lines = [
        f'  "{table}": [\n' + ",\n".join(f"    {json.dumps(item)}" for item in items) + "\n  ]"
        for table, items in tables.items()
    ]
    Path(__file__).with_name(name).write_text("{\n" + ",\n".join(lines) + "\n}\n")


if __name__ == "__main__":
    write("full.json", full())
    write("gaps.json", gaps())
