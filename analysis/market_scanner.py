#!/usr/bin/env python3
"""
Market scanner using pandas-ta for technical analysis.
Connects to Lab API to get price history and generates indicator reports.

Usage:
    python market_scanner.py --symbol SOL --timeframe 1h
    python market_scanner.py --symbol SOL --output report.html
    python market_scanner.py --input prices.jsonl --symbol SOL
"""
import argparse
import json
import os
import sys
from datetime import datetime

try:
    import matplotlib.pyplot as plt
    import numpy as np
    import pandas as pd
    import requests
except ImportError as e:
    print(f"Missing dependency: {e}. Install with: pip install matplotlib numpy pandas requests", file=sys.stderr)
    sys.exit(1)

try:
    import pandas_ta as ta
except ImportError:
    ta = None

plt.style.use("dark_background")

DEFAULT_API = "http://localhost:4100"


def fetch_ohlcv(api_url: str, symbol: str, timeframe: str = "1h") -> pd.DataFrame:
    """Fetch OHLCV data from Lab API."""
    # Try /api/price-history first, then /api/candles
    for endpoint in [f"/api/price-history?symbol={symbol}&timeframe={timeframe}",
                     f"/api/candles?symbol={symbol}&timeframe={timeframe}"]:
        try:
            resp = requests.get(f"{api_url}{endpoint}", timeout=10)
            if resp.status_code == 200:
                data = resp.json()
                candles = data if isinstance(data, list) else data.get("candles", data.get("data", []))
                if candles:
                    return _candles_to_df(candles)
        except Exception:
            continue

    print(f"Warning: could not fetch data from {api_url}", file=sys.stderr)
    return pd.DataFrame()


def load_ohlcv_file(path: str) -> pd.DataFrame:
    """Load OHLCV from JSONL file (lab replay format)."""
    records = []
    with open(path) as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            event = json.loads(line)
            payload = event.get("payload", event)
            records.append({
                "timestamp": event.get("timestamp", payload.get("timestamp", 0)),
                "open": payload.get("open", payload.get("price", 0)),
                "high": payload.get("high", payload.get("price", 0)),
                "low": payload.get("low", payload.get("price", 0)),
                "close": payload.get("price", payload.get("close", 0)),
                "volume": payload.get("volume", 0),
            })
    if not records:
        return pd.DataFrame()
    df = pd.DataFrame(records)
    df["datetime"] = pd.to_datetime(df["timestamp"], unit="s")
    df = df.sort_values("timestamp").reset_index(drop=True)
    return df


def _candles_to_df(candles: list) -> pd.DataFrame:
    """Convert API candle list to DataFrame."""
    df = pd.DataFrame(candles)
    for col in ["open", "high", "low", "close", "volume"]:
        if col in df.columns:
            df[col] = pd.to_numeric(df[col], errors="coerce")
    if "timestamp" in df.columns:
        df["datetime"] = pd.to_datetime(df["timestamp"], unit="s")
    elif "time" in df.columns:
        df["datetime"] = pd.to_datetime(df["time"], unit="s")
    return df


def compute_indicators(df: pd.DataFrame) -> pd.DataFrame:
    """Compute technical indicators using pandas-ta."""
    if ta is None:
        print("pandas-ta not installed. Install with: pip install pandas-ta", file=sys.stderr)
        sys.exit(1)

    close = df["close"]
    high = df["high"]
    low = df["low"]
    volume = df["volume"] if "volume" in df.columns else pd.Series(0, index=df.index)

    # Trend
    df["rsi"] = ta.rsi(close, length=14)
    macd = ta.macd(close, fast=12, slow=26, signal=9)
    if macd is not None:
        df = pd.concat([df, macd], axis=1)
    bb = ta.bbands(close, length=20, std=2)
    if bb is not None:
        df = pd.concat([df, bb], axis=1)
    df["atr"] = ta.atr(high, low, close, length=14)
    _adx = ta.adx(high, low, close, length=14)
    df["adx"] = _adx["ADX_14"] if _adx is not None else None

    # Momentum
    stoch_rsi = ta.stochrsi(close, length=14)
    if stoch_rsi is not None:
        df = pd.concat([df, stoch_rsi], axis=1)
    df["willr"] = ta.willr(high, low, close, length=14)
    df["cci"] = ta.cci(high, low, close, length=20)

    # Volume
    df["obv"] = ta.obv(close, volume)

    return df


def rate_indicator(name: str, value: float, thresholds: dict) -> str:
    """Rate an indicator as BUY / SELL / NEUTRAL."""
    if value is None or np.isnan(value):
        return "N/A"
    buy_low = thresholds.get("buy_below")
    sell_high = thresholds.get("sell_above")
    if buy_low is not None and value < buy_low:
        return "BUY"
    if sell_high is not None and value > sell_high:
        return "SELL"
    return "NEUTRAL"


def generate_ratings(df: pd.DataFrame) -> list:
    """Generate buy/sell/neutral ratings for the latest bar."""
    if df.empty:
        return []
    last = df.iloc[-1]
    ratings = []

    indicator_rules = {
        "RSI(14)": ("rsi", {"buy_below": 30, "sell_above": 70}),
        "CCI(20)": ("cci", {"buy_below": -100, "sell_above": 100}),
        "Williams %R(14)": ("willr", {"buy_below": -80, "sell_above": -20}),
    }
    for label, (col, thresholds) in indicator_rules.items():
        val = last.get(col)
        if val is not None and not (isinstance(val, float) and np.isnan(val)):
            rating = rate_indicator(label, val, thresholds)
            ratings.append({"indicator": label, "value": f"{val:.2f}", "rating": rating})

    # MACD
    macd_val = last.get("MACD_12_26_9")
    macd_sig = last.get("MACDs_12_26_9")
    if macd_val is not None and macd_sig is not None:
        if not (np.isnan(macd_val) or np.isnan(macd_sig)):
            rating = "BUY" if macd_val > macd_sig else "SELL" if macd_val < macd_sig else "NEUTRAL"
            ratings.append({"indicator": "MACD(12,26,9)", "value": f"{macd_val:.4f}", "rating": rating})

    # Bollinger Bands
    bb_upper = last.get("BBU_20_2.0")
    bb_lower = last.get("BBL_20_2.0")
    close = last.get("close")
    if bb_upper is not None and bb_lower is not None and close is not None:
        if not (np.isnan(bb_upper) or np.isnan(bb_lower) or np.isnan(close)):
            if close < bb_lower:
                rating = "BUY"
            elif close > bb_upper:
                rating = "SELL"
            else:
                rating = "NEUTRAL"
            ratings.append({"indicator": "BB(20,2)", "value": f"{close:.4f}", "rating": rating})

    # ADX
    adx_val = last.get("adx")
    if adx_val is not None and not (isinstance(adx_val, float) and np.isnan(adx_val)):
        strength = "Strong" if adx_val > 25 else "Weak"
        ratings.append({"indicator": "ADX(14)", "value": f"{adx_val:.2f}", "rating": strength})

    # StochRSI
    stochrsi_k = last.get("STOCHRSIk_14_14_3_3")
    if stochrsi_k is not None and not (isinstance(stochrsi_k, float) and np.isnan(stochrsi_k)):
        rating = "BUY" if stochrsi_k < 20 else "SELL" if stochrsi_k > 80 else "NEUTRAL"
        ratings.append({"indicator": "StochRSI(14)", "value": f"{stochrsi_k:.2f}", "rating": rating})

    return ratings


def print_text_report(symbol: str, df: pd.DataFrame, ratings: list):
    """Print a text summary report."""
    if df.empty:
        print("No data available.")
        return
    last = df.iloc[-1]
    ts = last.get("datetime", "N/A")

    print(f"\n{'='*60}")
    print(f"  Market Scanner Report: {symbol}")
    print(f"  Timestamp: {ts}")
    print(f"  Close: {last['close']:.4f}")
    print(f"{'='*60}\n")

    if ratings:
        print(f"  {'Indicator':<20} {'Value':>10}  {'Rating':<10}")
        print(f"  {'-'*42}")
        for r in ratings:
            color = ""
            if r["rating"] == "BUY":
                color = "\033[92m"
            elif r["rating"] == "SELL":
                color = "\033[91m"
            reset = "\033[0m" if color else ""
            print(f"  {r['indicator']:<20} {r['value']:>10}  {color}{r['rating']:<10}{reset}")

    # Consensus
    buys = sum(1 for r in ratings if r["rating"] == "BUY")
    sells = sum(1 for r in ratings if r["rating"] == "SELL")
    total = buys + sells
    if total > 0:
        consensus = "BUY" if buys > sells else "SELL" if sells > buys else "NEUTRAL"
        print(f"\n  Consensus: {consensus} ({buys} buy / {sells} sell)")
    print()


def generate_html_report(symbol: str, df: pd.DataFrame, ratings: list) -> str:
    """Generate an HTML report string."""
    if df.empty:
        return "<html><body><p>No data available.</p></body></html>"
    last = df.iloc[-1]
    ts = last.get("datetime", "N/A")

    rows_html = ""
    for r in ratings:
        color = "#00d4aa" if r["rating"] == "BUY" else "#ff4444" if r["rating"] == "SELL" else "#aaaaaa"
        rows_html += f'<tr><td>{r["indicator"]}</td><td>{r["value"]}</td><td style="color:{color};font-weight:bold">{r["rating"]}</td></tr>\n'

    buys = sum(1 for r in ratings if r["rating"] == "BUY")
    sells = sum(1 for r in ratings if r["rating"] == "SELL")
    consensus = "BUY" if buys > sells else "SELL" if sells > buys else "NEUTRAL"
    cons_color = "#00d4aa" if consensus == "BUY" else "#ff4444" if consensus == "SELL" else "#aaaaaa"

    return f"""<!DOCTYPE html>
<html>
<head>
<title>Market Scanner: {symbol}</title>
<style>
body {{ background: #1a1a2e; color: #e0e0e0; font-family: 'Courier New', monospace; padding: 2em; }}
h1 {{ color: #00d4aa; }}
table {{ border-collapse: collapse; width: 100%; max-width: 600px; }}
th, td {{ padding: 8px 12px; text-align: left; border-bottom: 1px solid #333; }}
th {{ color: #888; }}
.consensus {{ font-size: 1.4em; margin-top: 1em; color: {cons_color}; }}
</style>
</head>
<body>
<h1>Market Scanner: {symbol}</h1>
<p>Timestamp: {ts} | Close: {last['close']:.4f}</p>
<table>
<tr><th>Indicator</th><th>Value</th><th>Rating</th></tr>
{rows_html}
</table>
<p class="consensus">Consensus: {consensus} ({buys} buy / {sells} sell)</p>
</body>
</html>"""


def plot_chart(df: pd.DataFrame, symbol: str, output_dir: str):
    """Generate a multi-panel chart with price + indicators using mplfinance."""
    try:
        import mplfinance as mpf
    except ImportError:
        print("mplfinance not installed, falling back to matplotlib", file=sys.stderr)
        _plot_chart_fallback(df, symbol, output_dir)
        return

    if df.empty or "datetime" not in df.columns:
        return

    # mplfinance needs DatetimeIndex with specific column names
    mdf = df[["datetime", "open", "high", "low", "close", "volume"]].copy()
    mdf = mdf.set_index("datetime")
    mdf.columns = ["Open", "High", "Low", "Close", "Volume"]
    mdf.index.name = "Date"

    # Build add plots
    addplots = []
    if "rsi" in df.columns:
        rsi = df.set_index("datetime")["rsi"]
        addplots.append(mpf.make_addplot(rsi, panel=2, color="#00aaff", ylabel="RSI"))

    mc = mpf.make_marketcolors(up="#00d4aa", down="#ff4444", edge="inherit",
                                wick="inherit", volume="in")
    style = mpf.make_mpf_style(base_mpf_style="nightclouds", marketcolors=mc)

    out_path = os.path.join(output_dir, f"scanner_{symbol}.png")
    mpf.plot(mdf, type="candle", style=style, volume=True,
             addplot=addplots if addplots else None,
             title=f"{symbol} Technical Analysis",
             savefig=dict(fname=out_path, dpi=150))
    print(f"Saved chart: {out_path}")


def _plot_chart_fallback(df: pd.DataFrame, symbol: str, output_dir: str):
    """Fallback chart using plain matplotlib when mplfinance is not available."""
    if df.empty:
        return

    fig, axes = plt.subplots(3, 1, figsize=(14, 10), sharex=True,
                              gridspec_kw={"height_ratios": [3, 1, 1]})
    fig.suptitle(f"{symbol} Technical Analysis", fontsize=14)
    x = df["datetime"] if "datetime" in df.columns else df.index

    # Price
    axes[0].plot(x, df["close"], color="#00d4aa", linewidth=1)
    if "BBU_20_2.0" in df.columns and "BBL_20_2.0" in df.columns:
        axes[0].plot(x, df["BBU_20_2.0"], color="#555555", linewidth=0.5, linestyle="--")
        axes[0].plot(x, df["BBL_20_2.0"], color="#555555", linewidth=0.5, linestyle="--")
        axes[0].fill_between(x, df["BBL_20_2.0"], df["BBU_20_2.0"], alpha=0.05, color="#ffffff")
    axes[0].set_ylabel("Price")

    # RSI
    if "rsi" in df.columns:
        axes[1].plot(x, df["rsi"], color="#00aaff", linewidth=1)
        axes[1].axhline(70, color="#ff4444", linewidth=0.5, linestyle="--")
        axes[1].axhline(30, color="#00d4aa", linewidth=0.5, linestyle="--")
        axes[1].set_ylabel("RSI")
        axes[1].set_ylim(0, 100)

    # MACD
    macd_col = "MACD_12_26_9"
    signal_col = "MACDs_12_26_9"
    hist_col = "MACDh_12_26_9"
    if macd_col in df.columns:
        axes[2].plot(x, df[macd_col], color="#00d4aa", linewidth=1, label="MACD")
        if signal_col in df.columns:
            axes[2].plot(x, df[signal_col], color="#ff8800", linewidth=1, label="Signal")
        if hist_col in df.columns:
            colors = ["#00d4aa" if v >= 0 else "#ff4444" for v in df[hist_col].fillna(0)]
            axes[2].bar(x, df[hist_col].fillna(0), color=colors, alpha=0.5, width=0.8)
        axes[2].set_ylabel("MACD")
        axes[2].legend(fontsize=8)

    plt.tight_layout()
    out_path = os.path.join(output_dir, f"scanner_{symbol}.png")
    plt.savefig(out_path, dpi=150, facecolor=fig.get_facecolor())
    print(f"Saved chart: {out_path}")


def main():
    parser = argparse.ArgumentParser(description="Market scanner with technical analysis")
    parser.add_argument("--symbol", type=str, default="SOL", help="Token symbol (default: SOL)")
    parser.add_argument("--timeframe", type=str, default="1h", help="Candle timeframe (default: 1h)")
    parser.add_argument("--api", type=str, default=DEFAULT_API, help=f"Lab API URL (default: {DEFAULT_API})")
    parser.add_argument("--input", type=str, help="Load OHLCV from JSONL file instead of API")
    parser.add_argument("--output", type=str, help="Output file (report.html or report.txt)")
    parser.add_argument("--chart-dir", type=str, default=".", help="Directory for chart PNG output")
    parser.add_argument("--no-chart", action="store_true", help="Skip chart generation")
    args = parser.parse_args()

    # Load data
    if args.input:
        df = load_ohlcv_file(args.input)
    else:
        df = fetch_ohlcv(args.api, args.symbol, args.timeframe)

    if df.empty:
        print("No data loaded. Provide --input <file> or ensure Lab API is running.", file=sys.stderr)
        sys.exit(1)

    print(f"Loaded {len(df)} candles for {args.symbol}", file=sys.stderr)

    # Compute indicators
    df = compute_indicators(df)
    ratings = generate_ratings(df)

    # Output
    if args.output and args.output.endswith(".html"):
        html = generate_html_report(args.symbol, df, ratings)
        with open(args.output, "w") as f:
            f.write(html)
        print(f"Saved HTML report: {args.output}")
    else:
        print_text_report(args.symbol, df, ratings)
        if args.output:
            # Save text report to file
            import io
            buf = io.StringIO()
            old_stdout = sys.stdout
            sys.stdout = buf
            print_text_report(args.symbol, df, ratings)
            sys.stdout = old_stdout
            with open(args.output, "w") as f:
                f.write(buf.getvalue())
            print(f"Saved text report: {args.output}")

    # Chart
    if not args.no_chart:
        os.makedirs(args.chart_dir, exist_ok=True)
        plot_chart(df, args.symbol, args.chart_dir)


if __name__ == "__main__":
    main()
