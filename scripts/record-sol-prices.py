#!/usr/bin/env python3
"""Record real SOL/USD prices to a JSONL file for replay testing.

Usage:
    python3 scripts/record-sol-prices.py --duration 7200 --interval 15 --output /tmp/sol-real.jsonl

Fetches SOL/USD from CoinGecko public API (no key needed) at regular intervals
and writes replay-compatible JSONL events.
"""

import argparse
import json
import sys
import time
import urllib.request
import urllib.error

COINGECKO_URL = "https://api.coingecko.com/api/v3/simple/price?ids=solana&vs_currencies=usd"
JUPITER_URL = "https://api.jup.ag/price/v2?ids=So11111111111111111111111111111111111111112"


def fetch_sol_price():
    """Fetch SOL/USD price, trying Jupiter first then CoinGecko."""
    # Try Jupiter (Solana-native, more responsive)
    try:
        req = urllib.request.Request(JUPITER_URL, headers={"User-Agent": "lab-recorder/1.0"})
        with urllib.request.urlopen(req, timeout=5) as resp:
            data = json.loads(resp.read())
            price = float(data["data"]["So11111111111111111111111111111111111111112"]["price"])
            return price
    except Exception:
        pass

    # Fallback: CoinGecko
    try:
        req = urllib.request.Request(COINGECKO_URL, headers={"User-Agent": "lab-recorder/1.0"})
        with urllib.request.urlopen(req, timeout=5) as resp:
            data = json.loads(resp.read())
            return float(data["solana"]["usd"])
    except Exception as e:
        print(f"  warning: both APIs failed: {e}", file=sys.stderr)
        return None


def main():
    parser = argparse.ArgumentParser(description="Record real SOL prices for replay testing")
    parser.add_argument("--duration", type=int, default=7200, help="Recording duration in seconds (default: 7200 = 2h)")
    parser.add_argument("--interval", type=int, default=15, help="Seconds between price fetches (default: 15)")
    parser.add_argument("--output", type=str, default="/tmp/sol-real.jsonl", help="Output JSONL file path")
    parser.add_argument("--token-mint", type=str, default="SOL", help="Token mint label (default: SOL)")
    args = parser.parse_args()

    print(f"Recording SOL prices: interval={args.interval}s, duration={args.duration}s ({args.duration/3600:.1f}h)", file=sys.stderr)
    print(f"Output: {args.output}", file=sys.stderr)

    start = time.time()
    count = 0
    errors = 0

    with open(args.output, "w") as f:
        while time.time() - start < args.duration:
            price = fetch_sol_price()
            ts = int(time.time())

            if price is not None:
                event = {
                    "event_type": "price",
                    "timestamp": ts,
                    "payload": {
                        "token_mint": args.token_mint,
                        "price": price,
                        "timestamp": ts,
                    },
                }
                f.write(json.dumps(event) + "\n")
                f.flush()
                count += 1
                elapsed = time.time() - start
                remaining = args.duration - elapsed
                print(f"\r  [{count}] ${price:.2f} | {elapsed:.0f}s elapsed, {remaining:.0f}s remaining", end="", file=sys.stderr)
            else:
                errors += 1

            time.sleep(args.interval)

    elapsed = time.time() - start
    print(f"\nDone: {count} prices recorded in {elapsed:.0f}s ({errors} errors). File: {args.output}", file=sys.stderr)


if __name__ == "__main__":
    main()
