#!/usr/bin/env python3
"""Fetch historical SOL/USDT prices from Binance and write replay JSONL.

Usage:
    # Last 24 hours at 1-minute intervals (~1440 ticks)
    python3 scripts/fetch-historical-sol.py --hours 24 --interval 1m --output /tmp/sol-24h.jsonl

    # Last 7 days at 5-minute intervals (~2016 ticks)
    python3 scripts/fetch-historical-sol.py --hours 168 --interval 5m --output /tmp/sol-7d.jsonl

    # Last 24 hours at 1-second intervals (~86400 ticks, multiple API calls)
    python3 scripts/fetch-historical-sol.py --hours 24 --interval 1s --output /tmp/sol-24h-1s.jsonl
"""

import argparse
import json
import sys
import time
import urllib.request

BINANCE_KLINES = "https://api.binance.com/api/v3/klines"
# Binance kline intervals
VALID_INTERVALS = ["1s", "1m", "3m", "5m", "15m", "30m", "1h"]
MAX_LIMIT = 1000  # Binance max per request


def fetch_klines(symbol, interval, start_ms, end_ms):
    """Fetch klines from Binance. Returns list of [open_time, open, high, low, close, ...]."""
    url = f"{BINANCE_KLINES}?symbol={symbol}&interval={interval}&startTime={start_ms}&endTime={end_ms}&limit={MAX_LIMIT}"
    req = urllib.request.Request(url, headers={"User-Agent": "lab-historical/1.0"})
    with urllib.request.urlopen(req, timeout=10) as resp:
        return json.loads(resp.read())


def interval_to_ms(interval):
    """Convert Binance interval string to milliseconds."""
    unit = interval[-1]
    val = int(interval[:-1])
    if unit == "s":
        return val * 1000
    elif unit == "m":
        return val * 60 * 1000
    elif unit == "h":
        return val * 3600 * 1000
    raise ValueError(f"Unknown interval: {interval}")


def main():
    parser = argparse.ArgumentParser(description="Fetch historical SOL prices from Binance")
    parser.add_argument("--hours", type=float, default=24, help="Hours of history to fetch (default: 24)")
    parser.add_argument("--interval", type=str, default="1m", choices=VALID_INTERVALS, help="Candle interval (default: 1m)")
    parser.add_argument("--output", type=str, default="/tmp/sol-historical.jsonl", help="Output JSONL file")
    parser.add_argument("--token-mint", type=str, default="SOL", help="Token mint label (default: SOL)")
    args = parser.parse_args()

    end_ms = int(time.time() * 1000)
    start_ms = end_ms - int(args.hours * 3600 * 1000)
    interval_ms = interval_to_ms(args.interval)
    expected_candles = int((end_ms - start_ms) / interval_ms)

    print(f"Fetching SOL/USDT: {args.hours}h of {args.interval} candles (~{expected_candles} ticks)", file=sys.stderr)

    all_klines = []
    cursor = start_ms
    batch = 0

    while cursor < end_ms:
        batch += 1
        klines = fetch_klines("SOLUSDT", args.interval, cursor, end_ms)
        if not klines:
            break
        all_klines.extend(klines)
        last_open_time = klines[-1][0]
        cursor = last_open_time + interval_ms
        print(f"\r  batch {batch}: {len(all_klines)} candles fetched", end="", file=sys.stderr)
        if len(klines) < MAX_LIMIT:
            break
        time.sleep(0.2)  # rate limit courtesy

    print(file=sys.stderr)

    # Write JSONL: use close price and close time for each candle
    count = 0
    with open(args.output, "w") as f:
        for k in all_klines:
            # k = [open_time, open, high, low, close, volume, close_time,
            #      quote_volume, trade_count, taker_buy_base_vol, taker_buy_quote_vol, ...]
            ts = int(k[6] / 1000)  # close_time in seconds
            price = float(k[4])     # close price
            event = {
                "event_type": "price",
                "timestamp": ts,
                "payload": {
                    "token_mint": args.token_mint,
                    "price": price,
                    "timestamp": ts,
                    "open": float(k[1]),
                    "high": float(k[2]),
                    "low": float(k[3]),
                    "volume": float(k[5]),
                    "quote_volume": float(k[7]),
                    "trade_count": int(k[8]),
                    "taker_buy_volume": float(k[9]),
                },
            }
            f.write(json.dumps(event) + "\n")
            count += 1

    print(f"Done: {count} price events written to {args.output}", file=sys.stderr)
    print(f"Time range: {time.strftime('%Y-%m-%d %H:%M', time.localtime(all_klines[0][0]/1000))} → {time.strftime('%Y-%m-%d %H:%M', time.localtime(all_klines[-1][0]/1000))}", file=sys.stderr)


if __name__ == "__main__":
    main()
