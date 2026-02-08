#!/usr/bin/env python3
"""Fetch historical SOL/USDT from Binance and generate price + swap events.

Uses Binance kline data to derive synthetic swap events from taker buy/sell
volume and trade count. This produces replay JSONL files that activate the
microstructure indicators (order flow, whale detection, cluster detection).

Usage:
    # Feb 12-13, 2026 at 1s intervals (full swap data)
    python3 scripts/fetch-sol-with-swaps.py \
        --start "2026-02-12 00:00" --end "2026-02-14 00:00" \
        --interval 1s --output /tmp/sol-feb12-13-swaps.jsonl

    # Same period at 1m intervals (faster, fewer events)
    python3 scripts/fetch-sol-with-swaps.py \
        --start "2026-02-12 00:00" --end "2026-02-14 00:00" \
        --interval 1m --output /tmp/sol-feb12-13-1m-swaps.jsonl
"""

import argparse
import hashlib
import json
import math
import random
import sys
import time
import urllib.request
from datetime import datetime, timezone

BINANCE_KLINES = "https://api.binance.com/api/v3/klines"
VALID_INTERVALS = ["1s", "1m", "3m", "5m", "15m", "30m", "1h"]
MAX_LIMIT = 1000
SOL_MINT = "So11111111111111111111111111111111111111112"
TOKEN_MINT = "SOL"


def fetch_klines(symbol, interval, start_ms, end_ms):
    url = (
        f"{BINANCE_KLINES}?symbol={symbol}&interval={interval}"
        f"&startTime={start_ms}&endTime={end_ms}&limit={MAX_LIMIT}"
    )
    req = urllib.request.Request(url, headers={"User-Agent": "lab-swap-fetch/1.0"})
    with urllib.request.urlopen(req, timeout=15) as resp:
        return json.loads(resp.read())


def interval_to_ms(interval):
    unit = interval[-1]
    val = int(interval[:-1])
    if unit == "s":
        return val * 1000
    elif unit == "m":
        return val * 60 * 1000
    elif unit == "h":
        return val * 3600 * 1000
    raise ValueError(f"Unknown interval: {interval}")


def parse_datetime(s):
    """Parse 'YYYY-MM-DD HH:MM' as UTC timestamp in ms."""
    dt = datetime.strptime(s, "%Y-%m-%d %H:%M").replace(tzinfo=timezone.utc)
    return int(dt.timestamp() * 1000)


def deterministic_wallet(seed):
    """Generate a deterministic wallet-like hash from a seed."""
    h = hashlib.md5(str(seed).encode()).hexdigest()
    return f"sim_{h[:16]}"


def generate_swap_events(kline, interval_ms, token_mint):
    """Generate synthetic swap events from a single Binance kline.

    Each kline has:
      [0] open_time, [1] open, [2] high, [3] low, [4] close, [5] volume,
      [6] close_time, [7] quote_volume, [8] trade_count,
      [9] taker_buy_base_vol, [10] taker_buy_quote_vol

    We use taker_buy_base_vol vs total volume to split buy/sell,
    and trade_count to determine how many individual swap events to generate.
    """
    open_time_ms = int(kline[0])
    close_time_ms = int(kline[6])
    open_price = float(kline[1])
    high = float(kline[2])
    low = float(kline[3])
    close_price = float(kline[4])
    total_volume = float(kline[5])  # base asset volume (SOL)
    trade_count = int(kline[8])
    taker_buy_vol = float(kline[9])  # SOL volume from buyers
    taker_sell_vol = total_volume - taker_buy_vol

    if trade_count == 0 or total_volume < 0.01:
        return []

    # For 1s klines: use actual trade count (usually 1-20)
    # For 1m klines: sample down to keep events manageable
    if interval_ms <= 1000:
        num_events = min(trade_count, 30)  # cap at 30 per second
    elif interval_ms <= 60000:
        num_events = min(trade_count, 100)  # cap at 100 per minute
    else:
        num_events = min(trade_count, 200)

    if num_events == 0:
        return []

    # Determine buy/sell split
    buy_ratio = taker_buy_vol / total_volume if total_volume > 0 else 0.5
    num_buys = round(num_events * buy_ratio)
    num_sells = num_events - num_buys

    # Average volume per trade
    avg_buy_vol = taker_buy_vol / max(num_buys, 1)
    avg_sell_vol = taker_sell_vol / max(num_sells, 1)

    events = []
    # Use a seeded RNG for reproducibility
    rng = random.Random(open_time_ms)

    # Generate individual swap events spread across the candle interval
    for i in range(num_events):
        # Spread timestamps across the candle
        frac = i / max(num_events - 1, 1)
        ts_ms = open_time_ms + int(frac * (close_time_ms - open_time_ms))
        ts = ts_ms // 1000

        is_buy = i < num_buys

        # Add volume variance: log-normal distribution for realistic trade sizes
        # This creates occasional "whale" trades (3-10x average)
        base_vol = avg_buy_vol if is_buy else avg_sell_vol
        vol_multiplier = math.exp(rng.gauss(0, 0.8))
        volume_sol = base_vol * vol_multiplier
        volume_sol = max(volume_sol, 0.01)  # floor at 0.01 SOL

        # Interpolate price within candle range
        price = open_price + frac * (close_price - open_price)
        # Add noise within high-low range
        price += rng.uniform(low - open_price, high - open_price) * 0.3
        price = max(price, low * 0.999)
        price = min(price, high * 1.001)

        action = "Buy" if is_buy else "Sell"
        amount_in = volume_sol if is_buy else volume_sol * price
        amount_out = volume_sol * price if is_buy else volume_sol

        wallet = deterministic_wallet(f"{ts_ms}_{i}")
        sig = hashlib.sha256(f"{ts_ms}_{i}_{action}".encode()).hexdigest()[:64]

        event = {
            "event_type": "swap",
            "timestamp": ts,
            "payload": {
                "signature": sig,
                "wallet": wallet,
                "wallet_nickname": None,
                "timestamp": ts,
                "dex": "Jupiter",
                "action": action,
                "token_in": {
                    "mint": SOL_MINT if is_buy else token_mint,
                    "symbol": "SOL" if is_buy else "SOL",
                    "decimals": 9,
                },
                "token_out": {
                    "mint": token_mint if is_buy else SOL_MINT,
                    "symbol": "SOL" if is_buy else "SOL",
                    "decimals": 9,
                },
                "amount_in": round(amount_in, 6),
                "amount_out": round(amount_out, 6),
            },
        }
        events.append(event)

    return events


def main():
    parser = argparse.ArgumentParser(
        description="Fetch historical SOL prices + generate swap events"
    )
    parser.add_argument(
        "--start",
        type=str,
        required=True,
        help="Start time UTC 'YYYY-MM-DD HH:MM'",
    )
    parser.add_argument(
        "--end", type=str, required=True, help="End time UTC 'YYYY-MM-DD HH:MM'"
    )
    parser.add_argument(
        "--interval",
        type=str,
        default="1m",
        choices=VALID_INTERVALS,
        help="Candle interval (default: 1m)",
    )
    parser.add_argument(
        "--output",
        type=str,
        default="/tmp/sol-swaps.jsonl",
        help="Output JSONL file",
    )
    parser.add_argument(
        "--token-mint",
        type=str,
        default="SOL",
        help="Token mint label (default: SOL)",
    )
    parser.add_argument(
        "--swap-density",
        type=float,
        default=1.0,
        help="Swap event density multiplier (default: 1.0)",
    )
    args = parser.parse_args()

    start_ms = parse_datetime(args.start)
    end_ms = parse_datetime(args.end)
    interval_ms = interval_to_ms(args.interval)
    expected = int((end_ms - start_ms) / interval_ms)

    start_str = args.start
    end_str = args.end
    print(
        f"Fetching SOL/USDT: {start_str} → {end_str}, {args.interval} candles (~{expected} ticks)",
        file=sys.stderr,
    )

    # Fetch all klines
    all_klines = []
    cursor = start_ms
    batch = 0

    while cursor < end_ms:
        batch += 1
        try:
            klines = fetch_klines("SOLUSDT", args.interval, cursor, end_ms)
        except Exception as e:
            print(f"\n  Error fetching batch {batch}: {e}", file=sys.stderr)
            time.sleep(2)
            continue

        if not klines:
            break
        all_klines.extend(klines)
        last_open_time = klines[-1][0]
        cursor = last_open_time + interval_ms
        print(
            f"\r  batch {batch}: {len(all_klines)} candles fetched",
            end="",
            file=sys.stderr,
        )
        if len(klines) < MAX_LIMIT:
            break
        time.sleep(0.2)

    print(file=sys.stderr)

    if not all_klines:
        print("No data fetched!", file=sys.stderr)
        sys.exit(1)

    # Write interleaved price + swap events
    price_count = 0
    swap_count = 0
    total_volume = 0.0

    with open(args.output, "w") as f:
        for k in all_klines:
            ts = int(k[6]) // 1000  # close_time in seconds
            price = float(k[4])  # close price

            # Write price event
            price_event = {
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
            f.write(json.dumps(price_event) + "\n")
            price_count += 1

            # Generate and write swap events
            swaps = generate_swap_events(k, interval_ms, args.token_mint)
            for swap in swaps:
                f.write(json.dumps(swap) + "\n")
                swap_count += 1
                vol = swap["payload"]["amount_in"]
                total_volume += vol

    print(f"Done: {price_count} price + {swap_count} swap events", file=sys.stderr)
    print(f"Total swap volume: {total_volume:.1f} SOL", file=sys.stderr)
    print(
        f"Time range: {time.strftime('%Y-%m-%d %H:%M UTC', time.gmtime(all_klines[0][0]/1000))} "
        f"→ {time.strftime('%Y-%m-%d %H:%M UTC', time.gmtime(all_klines[-1][6]/1000))}",
        file=sys.stderr,
    )
    print(f"Output: {args.output}", file=sys.stderr)


if __name__ == "__main__":
    main()
