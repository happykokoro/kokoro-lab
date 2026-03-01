"""Filter internals: dual filter comparison, conditioned vs unconditioned, H-inf robustness."""
import sys

import matplotlib.pyplot as plt
import numpy as np
import pandas as pd

from load_results import load_detail_log


def plot_dual_filter_price(df: pd.DataFrame, ax=None):
    """Compare raw price, filtered price, and their tracking."""
    if ax is None:
        _, ax = plt.subplots(figsize=(12, 4))
    ax.plot(df["datetime"], df["price"], alpha=0.4, label="Raw price", color="gray")
    if "filtered_price" in df.columns:
        ax.plot(df["datetime"], df["filtered_price"], label="Precision (H-inf)", color="blue")
    ax.set_ylabel("Price")
    ax.set_title("Price Tracking — Raw vs Precision Filter")
    ax.legend()


def plot_velocity_comparison(df: pd.DataFrame, ax=None):
    """Compare trend velocity, raw H-inf velocity, and conditioned velocity."""
    if ax is None:
        _, ax = plt.subplots(figsize=(12, 3))
    if "trend_velocity" in df.columns:
        ax.plot(df["datetime"], df["trend_velocity"], label="Trend velocity (slow)", color="green")
    if "raw_velocity" in df.columns:
        ax.plot(df["datetime"], df["raw_velocity"], label="H-inf velocity (raw)",
                color="gray", alpha=0.5)
    if "conditioned_velocity" in df.columns:
        ax.plot(df["datetime"], df["conditioned_velocity"], label="Conditioned velocity",
                color="blue", linewidth=1.5)
    ax.axhline(y=0, color="black", linestyle="--", linewidth=0.5)
    ax.set_ylabel("Velocity")
    ax.set_title("Velocity — Trend vs Precision vs Conditioned")
    ax.legend()


def plot_uncertainty(df: pd.DataFrame, ax=None):
    """Precision filter uncertainty over time."""
    if "precision_uncertainty" not in df.columns:
        return
    if ax is None:
        _, ax = plt.subplots(figsize=(12, 3))
    ax.fill_between(df["datetime"], 0, df["precision_uncertainty"],
                    alpha=0.3, color="orange", label="Precision uncertainty")
    ax.set_ylabel("Uncertainty")
    ax.set_title("H-inf Filter Uncertainty (Robustness Indicator)")
    ax.legend()


def plot_sign_age(df: pd.DataFrame, ax=None):
    """Velocity sign age — how long the trend has been consistent."""
    if "velocity_sign_age" not in df.columns:
        return
    if ax is None:
        _, ax = plt.subplots(figsize=(12, 2))
    ax.fill_between(df["datetime"], 0, df["velocity_sign_age"],
                    alpha=0.4, color="teal")
    ax.set_ylabel("Ticks")
    ax.set_title("Velocity Sign Age (Trend Consistency)")


def main():
    if len(sys.argv) < 2:
        print("Usage: python plot_filter_state.py <detail.jsonl>")
        sys.exit(1)

    df = load_detail_log(sys.argv[1])
    if df.empty:
        print("No data to plot")
        sys.exit(1)

    fig, axes = plt.subplots(4, 1, figsize=(14, 14), sharex=True)
    fig.suptitle("Filter Internals", fontsize=14)

    plot_dual_filter_price(df, axes[0])
    plot_velocity_comparison(df, axes[1])
    plot_uncertainty(df, axes[2])
    plot_sign_age(df, axes[3])

    plt.tight_layout()
    plt.savefig("filter_state.png", dpi=150)
    print("Saved filter_state.png")
    plt.show()


if __name__ == "__main__":
    main()
