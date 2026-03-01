"""Trend detection analysis: price+direction overlay, velocity/acceleration, regime timeline."""
import sys

import matplotlib.pyplot as plt
import numpy as np
import pandas as pd

from load_results import load_detail_log


def plot_price_direction(df: pd.DataFrame, ax=None):
    """Price with direction overlay (green=up, red=down)."""
    if ax is None:
        _, ax = plt.subplots(figsize=(12, 4))
    ax.plot(df["datetime"], df["price"], color="gray", alpha=0.5, linewidth=0.8, label="Price")
    if "filtered_price" in df.columns:
        ax.plot(df["datetime"], df["filtered_price"], color="blue", linewidth=1, label="Filtered")
    if "direction" in df.columns:
        for _, row in df.iterrows():
            if row.get("direction") == "Buy":
                ax.axvspan(row["datetime"], row["datetime"], color="green", alpha=0.02)
            elif row.get("direction") == "Sell":
                ax.axvspan(row["datetime"], row["datetime"], color="red", alpha=0.02)
    ax.set_ylabel("Price")
    ax.set_title("Price + Direction Overlay")
    ax.legend(loc="upper left")


def plot_velocity_acceleration(df: pd.DataFrame, ax=None):
    """Trend velocity and acceleration time series."""
    if ax is None:
        _, ax = plt.subplots(figsize=(12, 3))
    if "trend_velocity" in df.columns:
        ax.plot(df["datetime"], df["trend_velocity"], label="Trend velocity", color="blue")
    if "trend_acceleration" in df.columns:
        ax2 = ax.twinx()
        ax2.plot(df["datetime"], df["trend_acceleration"], label="Acceleration",
                 color="orange", alpha=0.7)
        ax2.set_ylabel("Acceleration", color="orange")
    ax.axhline(y=0, color="black", linestyle="--", linewidth=0.5)
    ax.set_ylabel("Velocity")
    ax.set_title("Trend Velocity & Acceleration")
    ax.legend(loc="upper left")


def plot_regime_timeline(df: pd.DataFrame, ax=None):
    """Regime classification over time."""
    if "regime" not in df.columns:
        return
    if ax is None:
        _, ax = plt.subplots(figsize=(12, 2))
    regime_colors = {
        "Trending": "green",
        "Ranging": "blue",
        "Volatile": "red",
        "Unknown": "gray",
    }
    for _, row in df.iterrows():
        regime = str(row.get("regime", "Unknown"))
        color = regime_colors.get(regime, "gray")
        ax.axvspan(row["datetime"], row["datetime"], color=color, alpha=0.3)
    # Legend
    from matplotlib.patches import Patch
    legend_elements = [Patch(facecolor=c, alpha=0.5, label=r)
                       for r, c in regime_colors.items()]
    ax.legend(handles=legend_elements, loc="upper right", ncol=4)
    ax.set_title("Market Regime Timeline")
    ax.set_yticks([])


def plot_confidence_calibration(df: pd.DataFrame, ax=None):
    """Trend confidence over time with regime change markers."""
    if ax is None:
        _, ax = plt.subplots(figsize=(12, 3))
    if "trend_confidence" in df.columns:
        ax.plot(df["datetime"], df["trend_confidence"], color="purple", label="Trend confidence")
    if "confidence" in df.columns:
        ax.plot(df["datetime"], df["confidence"], color="green", alpha=0.7, label="Combined confidence")
    if "regime_change" in df.columns:
        rc_ticks = df[df["regime_change"] == True]
        if not rc_ticks.empty:
            ax.scatter(rc_ticks["datetime"], rc_ticks.get("confidence", [0.5] * len(rc_ticks)),
                       color="red", marker="v", s=50, label="Regime change", zorder=5)
    ax.set_ylim(0, 1)
    ax.set_ylabel("Confidence")
    ax.set_title("Confidence Calibration")
    ax.legend()


def main():
    if len(sys.argv) < 2:
        print("Usage: python plot_trend.py <detail.jsonl>")
        sys.exit(1)

    df = load_detail_log(sys.argv[1])
    if df.empty:
        print("No data to plot")
        sys.exit(1)

    fig, axes = plt.subplots(4, 1, figsize=(14, 14), sharex=True)
    fig.suptitle("Trend Detection Analysis", fontsize=14)

    plot_price_direction(df, axes[0])
    plot_velocity_acceleration(df, axes[1])
    plot_regime_timeline(df, axes[2])
    plot_confidence_calibration(df, axes[3])

    plt.tight_layout()
    plt.savefig("trend_analysis.png", dpi=150)
    print("Saved trend_analysis.png")
    plt.show()


if __name__ == "__main__":
    main()
