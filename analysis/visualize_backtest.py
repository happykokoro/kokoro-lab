#!/usr/bin/env python3
"""
Backtest visualization suite for Kokoro Alpha Lab.
Reads backtest output (JSON/JSONL) and generates multi-panel analysis charts.

Usage:
    python visualize_backtest.py --input backtest_results.json --output charts/
    python visualize_backtest.py --api http://localhost:4100  # fetch from running lab
"""
import argparse
import json
import os
import sys
from pathlib import Path

try:
    import matplotlib.pyplot as plt
    import numpy as np
    import pandas as pd
    import requests
    import seaborn as sns
    from scipy.stats import norm
except ImportError as e:
    print(f"Missing dependency: {e}. Install with: pip install matplotlib numpy pandas requests seaborn scipy", file=sys.stderr)
    sys.exit(1)

plt.style.use("dark_background")

DEFAULT_API = "http://localhost:4100"


def load_backtest_data(input_path: str = None, api_url: str = None) -> dict:
    """Load backtest results from file or API."""
    if input_path:
        with open(input_path) as f:
            return json.load(f)
    if api_url:
        resp = requests.get(f"{api_url}/api/equity-curve", timeout=10)
        resp.raise_for_status()
        equity = resp.json()

        resp2 = requests.get(f"{api_url}/api/factors", timeout=10)
        resp2.raise_for_status()
        factors = resp2.json()

        resp3 = requests.get(f"{api_url}/api/positions/summary", timeout=10)
        resp3.raise_for_status()
        summary = resp3.json()

        resp4 = requests.get(f"{api_url}/api/signals", timeout=10)
        resp4.raise_for_status()
        signals = resp4.json()

        return {
            "equity_curve": equity,
            "factors": factors,
            "positions_summary": summary,
            "signals": signals,
        }
    raise ValueError("Provide --input or --api")


def extract_equity_series(data: dict) -> pd.DataFrame:
    """Build equity curve DataFrame from backtest data."""
    curve = data.get("equity_curve", data.get("equity", []))
    if isinstance(curve, list) and curve:
        df = pd.DataFrame(curve)
        if "timestamp" in df.columns:
            df["datetime"] = pd.to_datetime(df["timestamp"], unit="s")
        elif "time" in df.columns:
            df["datetime"] = pd.to_datetime(df["time"], unit="s")
        if "value" in df.columns:
            df["equity"] = df["value"]
        elif "balance" in df.columns:
            df["equity"] = df["balance"]
        return df
    # Flat dict with positions — synthesize from trades
    positions = data.get("positions", [])
    if positions:
        rows = []
        cumulative = 0.0
        for p in positions:
            pnl = p.get("pnl_sol", p.get("pnl", 0))
            cumulative += pnl
            ts = p.get("close_time", p.get("entry_time", 0))
            rows.append({"timestamp": ts, "equity": cumulative, "pnl": pnl})
        df = pd.DataFrame(rows)
        if "timestamp" in df.columns:
            df["datetime"] = pd.to_datetime(df["timestamp"], unit="s")
        return df
    return pd.DataFrame()


def compute_metrics(equity: pd.Series, periods_per_year: float = 365 * 24) -> dict:
    """Compute Sharpe, Sortino, max drawdown, win rate from equity series."""
    if len(equity) < 2:
        return {}
    returns = equity.pct_change().dropna()
    if returns.std() == 0:
        return {"sharpe": 0, "sortino": 0, "max_drawdown": 0, "win_rate": 0}

    sharpe = returns.mean() / returns.std() * np.sqrt(periods_per_year)
    downside = returns[returns < 0]
    sortino = (returns.mean() / downside.std() * np.sqrt(periods_per_year)
               if len(downside) > 0 and downside.std() > 0 else 0)

    cummax = equity.cummax()
    drawdown = (equity - cummax) / cummax
    max_dd = drawdown.min()

    win_rate = (returns > 0).sum() / len(returns) if len(returns) > 0 else 0

    return {
        "sharpe": sharpe,
        "sortino": sortino,
        "max_drawdown": max_dd,
        "win_rate": win_rate,
        "total_return": (equity.iloc[-1] / equity.iloc[0] - 1) if equity.iloc[0] != 0 else 0,
    }


def plot_equity_curve(df: pd.DataFrame, ax):
    """Equity curve with drawdown overlay."""
    if df.empty or "equity" not in df.columns:
        ax.text(0.5, 0.5, "No equity data", transform=ax.transAxes,
                ha="center", va="center", fontsize=12, color="gray")
        ax.set_title("Equity Curve")
        return

    x = df["datetime"] if "datetime" in df.columns else df.index
    eq = df["equity"]

    ax.plot(x, eq, color="#00d4aa", linewidth=1.2, label="Equity")

    # Drawdown fill
    cummax = eq.cummax()
    drawdown = (eq - cummax) / cummax
    ax2 = ax.twinx()
    ax2.fill_between(x, drawdown, 0, alpha=0.3, color="#ff4444", label="Drawdown")
    ax2.set_ylabel("Drawdown", color="#ff4444")
    ax2.set_ylim(drawdown.min() * 1.5 if drawdown.min() < 0 else -0.1, 0.05)

    ax.set_ylabel("Equity")
    ax.set_title("Equity Curve with Drawdown")
    ax.legend(loc="upper left")


def plot_returns_distribution(df: pd.DataFrame, ax):
    """Returns distribution with fitted normal overlay."""
    if df.empty or "equity" not in df.columns:
        ax.set_title("Returns Distribution")
        return

    returns = df["equity"].pct_change().dropna()
    if returns.empty:
        return

    ax.hist(returns, bins=50, density=True, alpha=0.7, color="#00d4aa", edgecolor="none")

    # Fitted normal
    mu, sigma = returns.mean(), returns.std()
    if sigma > 0:
        x = np.linspace(returns.min(), returns.max(), 100)
        ax.plot(x, norm.pdf(x, mu, sigma), color="#ff8800", linewidth=1.5, label="Normal fit")

    ax.axvline(x=mu, color="#ffffff", linestyle="--", linewidth=0.8, alpha=0.5)
    ax.set_xlabel("Return")
    ax.set_ylabel("Density")
    ax.set_title("Returns Distribution")
    ax.legend()


def plot_rolling_sharpe(df: pd.DataFrame, ax, window: int = 30):
    """Rolling Sharpe ratio."""
    if df.empty or "equity" not in df.columns:
        ax.set_title(f"Rolling Sharpe ({window}-period)")
        return

    returns = df["equity"].pct_change().dropna()
    if len(returns) < window:
        ax.text(0.5, 0.5, f"Need >= {window} periods", transform=ax.transAxes,
                ha="center", va="center", color="gray")
        ax.set_title(f"Rolling Sharpe ({window}-period)")
        return

    rolling_mean = returns.rolling(window).mean()
    rolling_std = returns.rolling(window).std()
    rolling_sharpe = (rolling_mean / rolling_std * np.sqrt(window)).dropna()

    x = df["datetime"].iloc[len(df) - len(rolling_sharpe):] if "datetime" in df.columns else rolling_sharpe.index
    ax.plot(x, rolling_sharpe.values, color="#00aaff", linewidth=1)
    ax.axhline(y=0, color="#ffffff", linestyle="--", linewidth=0.5, alpha=0.3)
    ax.axhline(y=1, color="#00ff00", linestyle=":", linewidth=0.5, alpha=0.3)
    ax.axhline(y=-1, color="#ff0000", linestyle=":", linewidth=0.5, alpha=0.3)
    ax.fill_between(x, rolling_sharpe.values, 0, alpha=0.1,
                     color="#00aaff" if rolling_sharpe.mean() >= 0 else "#ff4444")
    ax.set_ylabel("Sharpe Ratio")
    ax.set_title(f"Rolling Sharpe Ratio ({window}-period)")


def plot_factor_attribution(data: dict, ax):
    """Per-factor P&L contribution bar chart."""
    factors = data.get("factors", [])
    if not factors:
        ax.text(0.5, 0.5, "No factor data", transform=ax.transAxes,
                ha="center", va="center", color="gray")
        ax.set_title("Factor Attribution")
        return

    names = []
    pnls = []
    for f in factors:
        name = f.get("name", "unknown")
        pnl = f.get("pnl_sol", f.get("pnl", f.get("total_pnl", 0)))
        names.append(name)
        pnls.append(pnl)

    colors = ["#00d4aa" if p >= 0 else "#ff4444" for p in pnls]
    bars = ax.barh(names, pnls, color=colors, edgecolor="none", height=0.6)
    ax.axvline(x=0, color="#ffffff", linewidth=0.5, alpha=0.3)
    ax.set_xlabel("P&L (SOL)")
    ax.set_title("Factor Attribution (P&L)")

    for bar, val in zip(bars, pnls):
        x_pos = bar.get_width() + (0.01 if val >= 0 else -0.01)
        ax.text(x_pos, bar.get_y() + bar.get_height() / 2,
                f"{val:.4f}", va="center", ha="left" if val >= 0 else "right", fontsize=8)


def plot_monthly_returns_heatmap(df: pd.DataFrame, ax):
    """Monthly returns heatmap (calendar style)."""
    if df.empty or "equity" not in df.columns or "datetime" not in df.columns:
        ax.set_title("Monthly Returns Heatmap")
        return

    df = df.copy()
    df["return"] = df["equity"].pct_change()
    df["year"] = df["datetime"].dt.year
    df["month"] = df["datetime"].dt.month

    monthly = df.groupby(["year", "month"])["return"].sum().reset_index()
    if monthly.empty:
        ax.text(0.5, 0.5, "Insufficient data", transform=ax.transAxes,
                ha="center", va="center", color="gray")
        ax.set_title("Monthly Returns Heatmap")
        return

    pivot = monthly.pivot(index="year", columns="month", values="return")
    pivot.columns = ["Jan", "Feb", "Mar", "Apr", "May", "Jun",
                     "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][:len(pivot.columns)]

    sns.heatmap(pivot, annot=True, fmt=".1%", cmap="RdYlGn", center=0,
                ax=ax, linewidths=0.5, cbar_kws={"label": "Return"})
    ax.set_title("Monthly Returns Heatmap")
    ax.set_ylabel("Year")


def plot_signal_scatter(data: dict, ax):
    """Signal confidence vs actual return scatter."""
    signals = data.get("signals", [])
    positions = data.get("positions", [])

    # Try to match signals to position outcomes
    if positions:
        confs = []
        rets = []
        for p in positions:
            conf = p.get("confidence", p.get("entry_confidence", None))
            pnl = p.get("pnl_sol", p.get("pnl", None))
            entry = p.get("entry_price", 1)
            if conf is not None and pnl is not None and entry > 0:
                confs.append(conf)
                rets.append(pnl / entry)
        if confs:
            colors = ["#00d4aa" if r >= 0 else "#ff4444" for r in rets]
            ax.scatter(confs, rets, c=colors, alpha=0.6, s=20, edgecolors="none")
            ax.axhline(y=0, color="#ffffff", linestyle="--", linewidth=0.5, alpha=0.3)
            ax.set_xlabel("Signal Confidence")
            ax.set_ylabel("Actual Return")
            ax.set_title("Confidence vs Actual Return")
            return

    # Fallback: plot signals with confidence
    if signals:
        confs = [s.get("confidence", 0) for s in signals if "confidence" in s]
        if confs:
            ax.hist(confs, bins=30, color="#00aaff", alpha=0.7, edgecolor="none")
            ax.set_xlabel("Confidence")
            ax.set_ylabel("Count")
            ax.set_title("Signal Confidence Distribution")
            return

    ax.text(0.5, 0.5, "No signal/position data", transform=ax.transAxes,
            ha="center", va="center", color="gray")
    ax.set_title("Confidence vs Return")


def main():
    parser = argparse.ArgumentParser(description="Backtest visualization for Kokoro Alpha Lab")
    parser.add_argument("--input", type=str, help="Path to backtest results JSON file")
    parser.add_argument("--api", type=str, help=f"Lab API URL (default: {DEFAULT_API})")
    parser.add_argument("--output", type=str, default=".", help="Output directory for charts (default: .)")
    parser.add_argument("--sharpe-window", type=int, default=30, help="Rolling Sharpe window (default: 30)")
    args = parser.parse_args()

    if not args.input and not args.api:
        print("Provide --input <file.json> or --api <url>")
        print(f"Example: python {sys.argv[0]} --api {DEFAULT_API}")
        sys.exit(1)

    try:
        data = load_backtest_data(args.input, args.api)
    except Exception as e:
        print(f"Error loading data: {e}", file=sys.stderr)
        sys.exit(1)

    equity_df = extract_equity_series(data)
    metrics = compute_metrics(equity_df["equity"]) if not equity_df.empty and "equity" in equity_df.columns else {}

    os.makedirs(args.output, exist_ok=True)

    # 6-panel figure
    fig, axes = plt.subplots(3, 2, figsize=(16, 18))
    fig.suptitle("Backtest Analysis", fontsize=16, color="white", y=0.98)

    plot_equity_curve(equity_df, axes[0, 0])
    plot_returns_distribution(equity_df, axes[0, 1])
    plot_rolling_sharpe(equity_df, axes[1, 0], window=args.sharpe_window)
    plot_factor_attribution(data, axes[1, 1])
    plot_monthly_returns_heatmap(equity_df, axes[2, 0])
    plot_signal_scatter(data, axes[2, 1])

    # Metrics annotation
    if metrics:
        text = (
            f"Sharpe: {metrics.get('sharpe', 0):.2f}  |  "
            f"Sortino: {metrics.get('sortino', 0):.2f}  |  "
            f"Max DD: {metrics.get('max_drawdown', 0):.1%}  |  "
            f"Win Rate: {metrics.get('win_rate', 0):.1%}  |  "
            f"Total Return: {metrics.get('total_return', 0):.2%}"
        )
        fig.text(0.5, 0.01, text, ha="center", fontsize=10, color="#aaaaaa",
                 fontfamily="monospace")

    plt.tight_layout(rect=[0, 0.03, 1, 0.96])
    out_path = os.path.join(args.output, "backtest_analysis.png")
    plt.savefig(out_path, dpi=150, facecolor=fig.get_facecolor())
    print(f"Saved {out_path}")
    plt.show()


if __name__ == "__main__":
    main()
