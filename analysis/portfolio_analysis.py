#!/usr/bin/env python3
"""
Portfolio analysis for Kokoro Alpha Lab positions.
Connects to Lab API and generates risk/return analysis.

Usage:
    python portfolio_analysis.py --api http://localhost:4100
    python portfolio_analysis.py --input positions.json --output charts/
"""
import argparse
import json
import os
import sys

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


def load_positions(input_path: str = None, api_url: str = None) -> dict:
    """Load positions and related data from file or API."""
    if input_path:
        with open(input_path) as f:
            data = json.load(f)
        if isinstance(data, list):
            return {"positions": data}
        return data

    if api_url:
        result = {}

        for key, endpoint in [("positions", "/api/positions"),
                               ("summary", "/api/positions/summary"),
                               ("factors", "/api/factors"),
                               ("equity_curve", "/api/equity-curve"),
                               ("correlation", "/api/correlation")]:
            try:
                resp = requests.get(f"{api_url}{endpoint}", timeout=10)
                if resp.status_code == 200:
                    result[key] = resp.json()
            except Exception:
                pass
        return result

    raise ValueError("Provide --input or --api")


def build_returns_matrix(positions: list) -> pd.DataFrame:
    """Build a returns matrix from position history (token x time)."""
    by_token = {}
    for p in positions:
        token = p.get("token", p.get("token_mint", "unknown"))
        pnl = p.get("pnl_sol", p.get("pnl", 0))
        entry = p.get("entry_price", 1)
        ts = p.get("close_time", p.get("entry_time", 0))
        ret = pnl / entry if entry > 0 else 0
        if token not in by_token:
            by_token[token] = []
        by_token[token].append({"timestamp": ts, "return": ret})

    if not by_token:
        return pd.DataFrame()

    frames = {}
    for token, records in by_token.items():
        df = pd.DataFrame(records).sort_values("timestamp")
        frames[token] = df.set_index("timestamp")["return"]

    return pd.DataFrame(frames).fillna(0)


def compute_var(returns: pd.Series, confidence: float = 0.95) -> dict:
    """Compute Value at Risk (historical and parametric)."""
    if returns.empty:
        return {"historical": 0, "parametric": 0}

    # Historical VaR
    hist_var = np.percentile(returns, (1 - confidence) * 100)

    # Parametric VaR (assumes normal)
    mu = returns.mean()
    sigma = returns.std()
    param_var = mu + sigma * norm.ppf(1 - confidence) if sigma > 0 else 0

    return {"historical": hist_var, "parametric": param_var}


def compute_expected_shortfall(returns: pd.Series, confidence: float = 0.95) -> float:
    """Compute Expected Shortfall (CVaR)."""
    if returns.empty:
        return 0
    var = np.percentile(returns, (1 - confidence) * 100)
    tail = returns[returns <= var]
    return tail.mean() if len(tail) > 0 else var


def compute_beta(portfolio_returns: pd.Series, market_returns: pd.Series) -> float:
    """Compute portfolio beta vs market."""
    if portfolio_returns.empty or market_returns.empty:
        return 0
    # Align series
    aligned = pd.concat([portfolio_returns, market_returns], axis=1).dropna()
    if len(aligned) < 2:
        return 0
    cov = np.cov(aligned.iloc[:, 0], aligned.iloc[:, 1])
    market_var = cov[1, 1]
    return cov[0, 1] / market_var if market_var > 0 else 0


def kelly_criterion(win_rate: float, avg_win: float, avg_loss: float) -> float:
    """Kelly criterion for position sizing. Returns fraction of capital to risk."""
    if avg_loss == 0 or avg_win == 0:
        return 0
    b = avg_win / abs(avg_loss)
    p = win_rate
    q = 1 - p
    kelly = (b * p - q) / b
    return max(0, kelly)  # never recommend negative sizing


def plot_correlation_heatmap(returns_matrix: pd.DataFrame, ax):
    """Correlation matrix heatmap of position returns."""
    if returns_matrix.empty or returns_matrix.shape[1] < 2:
        ax.text(0.5, 0.5, "Need >= 2 tokens for correlation",
                transform=ax.transAxes, ha="center", va="center", color="gray")
        ax.set_title("Return Correlation Matrix")
        return

    corr = returns_matrix.corr()
    sns.heatmap(corr, annot=True, fmt=".2f", cmap="RdYlGn", center=0,
                ax=ax, linewidths=0.5, vmin=-1, vmax=1,
                cbar_kws={"label": "Correlation"})
    ax.set_title("Return Correlation Matrix")


def plot_efficient_frontier(returns_matrix: pd.DataFrame, ax, n_portfolios: int = 2000):
    """Monte Carlo efficient frontier visualization."""
    if returns_matrix.empty or returns_matrix.shape[1] < 2:
        ax.text(0.5, 0.5, "Need >= 2 assets for frontier",
                transform=ax.transAxes, ha="center", va="center", color="gray")
        ax.set_title("Efficient Frontier")
        return

    mean_returns = returns_matrix.mean()
    cov_matrix = returns_matrix.cov()
    n_assets = len(mean_returns)

    results = np.zeros((3, n_portfolios))
    weights_record = []

    for i in range(n_portfolios):
        weights = np.random.dirichlet(np.ones(n_assets))
        port_return = np.dot(weights, mean_returns)
        port_std = np.sqrt(np.dot(weights.T, np.dot(cov_matrix, weights)))
        sharpe = port_return / port_std if port_std > 0 else 0
        results[0, i] = port_std
        results[1, i] = port_return
        results[2, i] = sharpe
        weights_record.append(weights)

    scatter = ax.scatter(results[0], results[1], c=results[2], cmap="viridis",
                          s=5, alpha=0.5, edgecolors="none")
    plt.colorbar(scatter, ax=ax, label="Sharpe Ratio")

    # Mark max Sharpe
    max_sharpe_idx = np.argmax(results[2])
    ax.scatter(results[0, max_sharpe_idx], results[1, max_sharpe_idx],
               marker="*", color="#ff8800", s=200, zorder=5, label="Max Sharpe")

    # Mark min volatility
    min_vol_idx = np.argmin(results[0])
    ax.scatter(results[0, min_vol_idx], results[1, min_vol_idx],
               marker="*", color="#00d4aa", s=200, zorder=5, label="Min Vol")

    ax.set_xlabel("Volatility (Std)")
    ax.set_ylabel("Return")
    ax.set_title("Efficient Frontier (Monte Carlo)")
    ax.legend(fontsize=8)


def plot_risk_decomposition(positions: list, ax):
    """Risk decomposition by position/factor."""
    if not positions:
        ax.text(0.5, 0.5, "No positions", transform=ax.transAxes,
                ha="center", va="center", color="gray")
        ax.set_title("Risk Decomposition")
        return

    # Group by token
    risk_by_token = {}
    for p in positions:
        token = p.get("token", p.get("token_mint", "unknown"))
        size = abs(p.get("size_sol", p.get("size", p.get("notional", 0))))
        risk_by_token[token] = risk_by_token.get(token, 0) + size

    if not risk_by_token:
        ax.set_title("Risk Decomposition")
        return

    total = sum(risk_by_token.values())
    if total == 0:
        ax.set_title("Risk Decomposition")
        return

    labels = list(risk_by_token.keys())
    sizes = [v / total for v in risk_by_token.values()]
    colors = plt.cm.Set2(np.linspace(0, 1, len(labels)))

    wedges, texts, autotexts = ax.pie(sizes, labels=labels, autopct="%1.1f%%",
                                       colors=colors, startangle=90)
    for t in texts + autotexts:
        t.set_fontsize(8)
    ax.set_title("Risk Decomposition by Token")


def plot_var_chart(portfolio_returns: pd.Series, ax, confidence: float = 0.95):
    """VaR and Expected Shortfall visualization."""
    if portfolio_returns.empty:
        ax.text(0.5, 0.5, "No return data", transform=ax.transAxes,
                ha="center", va="center", color="gray")
        ax.set_title("Value at Risk")
        return

    ax.hist(portfolio_returns, bins=40, density=True, alpha=0.7,
            color="#00aaff", edgecolor="none")

    var_data = compute_var(portfolio_returns, confidence)
    es = compute_expected_shortfall(portfolio_returns, confidence)

    ax.axvline(var_data["historical"], color="#ff4444", linewidth=1.5,
               linestyle="--", label=f"VaR ({confidence:.0%}): {var_data['historical']:.4f}")
    ax.axvline(es, color="#ff8800", linewidth=1.5,
               linestyle=":", label=f"ES ({confidence:.0%}): {es:.4f}")
    ax.axvline(var_data["parametric"], color="#ff44ff", linewidth=1,
               linestyle="-.", alpha=0.7, label=f"Parametric VaR: {var_data['parametric']:.4f}")

    ax.set_xlabel("Return")
    ax.set_ylabel("Density")
    ax.set_title(f"Value at Risk ({confidence:.0%} Confidence)")
    ax.legend(fontsize=8)


def print_portfolio_summary(positions: list, returns_matrix: pd.DataFrame):
    """Print portfolio summary to stdout."""
    print(f"\n{'='*60}")
    print(f"  Portfolio Analysis Summary")
    print(f"{'='*60}\n")

    # Position count
    open_positions = [p for p in positions if p.get("status", "open") == "open"]
    closed = [p for p in positions if p.get("status") == "closed"]
    print(f"  Positions: {len(open_positions)} open, {len(closed)} closed, {len(positions)} total")

    # P&L
    total_pnl = sum(p.get("pnl_sol", p.get("pnl", 0)) for p in positions)
    print(f"  Total P&L: {total_pnl:.6f} SOL")

    if returns_matrix.empty:
        print("\n  (Insufficient data for advanced metrics)\n")
        return

    portfolio_returns = returns_matrix.sum(axis=1)

    # VaR
    var_95 = compute_var(portfolio_returns, 0.95)
    es_95 = compute_expected_shortfall(portfolio_returns, 0.95)
    print(f"\n  VaR (95%):  Historical={var_95['historical']:.6f}  Parametric={var_95['parametric']:.6f}")
    print(f"  ES  (95%):  {es_95:.6f}")

    # Win rate + Kelly
    wins = [p for p in positions if p.get("pnl_sol", p.get("pnl", 0)) > 0]
    losses = [p for p in positions if p.get("pnl_sol", p.get("pnl", 0)) < 0]
    if positions:
        win_rate = len(wins) / len(positions)
        avg_win = np.mean([p.get("pnl_sol", p.get("pnl", 0)) for p in wins]) if wins else 0
        avg_loss = np.mean([abs(p.get("pnl_sol", p.get("pnl", 0))) for p in losses]) if losses else 0
        kelly = kelly_criterion(win_rate, avg_win, avg_loss)
        print(f"\n  Win Rate:   {win_rate:.1%} ({len(wins)}W / {len(losses)}L)")
        print(f"  Avg Win:    {avg_win:.6f} SOL")
        print(f"  Avg Loss:   {avg_loss:.6f} SOL")
        print(f"  Kelly %:    {kelly:.1%}")

    print()


def main():
    parser = argparse.ArgumentParser(description="Portfolio analysis for Kokoro Alpha Lab")
    parser.add_argument("--input", type=str, help="Path to positions JSON file")
    parser.add_argument("--api", type=str, help=f"Lab API URL (default: {DEFAULT_API})")
    parser.add_argument("--output", type=str, default=".", help="Output directory for charts")
    parser.add_argument("--confidence", type=float, default=0.95, help="VaR confidence level (default: 0.95)")
    args = parser.parse_args()

    if not args.input and not args.api:
        # Default to API
        args.api = DEFAULT_API

    try:
        data = load_positions(args.input, args.api)
    except Exception as e:
        print(f"Error loading data: {e}", file=sys.stderr)
        print(f"Ensure Lab is running at {args.api or DEFAULT_API} or provide --input", file=sys.stderr)
        sys.exit(1)

    positions = data.get("positions", [])
    if isinstance(positions, dict):
        # API might return {open: [...], closed: [...]}
        all_pos = positions.get("open", []) + positions.get("closed", [])
        positions = all_pos if all_pos else [positions]

    if not positions:
        print("No positions found.", file=sys.stderr)
        sys.exit(1)

    returns_matrix = build_returns_matrix(positions)
    portfolio_returns = returns_matrix.sum(axis=1) if not returns_matrix.empty else pd.Series(dtype=float)

    # Text summary
    print_portfolio_summary(positions, returns_matrix)

    # Charts
    os.makedirs(args.output, exist_ok=True)
    fig, axes = plt.subplots(2, 2, figsize=(14, 12))
    fig.suptitle("Portfolio Analysis", fontsize=16, color="white")

    plot_correlation_heatmap(returns_matrix, axes[0, 0])
    plot_efficient_frontier(returns_matrix, axes[0, 1])
    plot_risk_decomposition(positions, axes[1, 0])
    plot_var_chart(portfolio_returns, axes[1, 1], confidence=args.confidence)

    plt.tight_layout()
    out_path = os.path.join(args.output, "portfolio_analysis.png")
    plt.savefig(out_path, dpi=150, facecolor=fig.get_facecolor())
    print(f"Saved {out_path}")
    plt.show()


if __name__ == "__main__":
    main()
