"""Accuracy analysis: direction heatmap, MAE over time, error distributions."""
import sys

import matplotlib.pyplot as plt
import numpy as np
import pandas as pd

from load_results import load_detail_log, load_replay_json, horizon_accuracy_table


def plot_direction_heatmap(results: dict, factor_name: str, ax=None):
    """Direction accuracy heatmap by horizon."""
    table = horizon_accuracy_table(results, factor_name)
    if table.empty:
        return
    if ax is None:
        _, ax = plt.subplots(figsize=(8, 3))
    horizons = table["horizon"].tolist()
    accuracies = table["direction_accuracy"].tolist()
    colors = plt.cm.RdYlGn([a for a in accuracies])
    bars = ax.barh(horizons, accuracies, color=colors)
    ax.set_xlim(0, 1)
    ax.set_xlabel("Direction Accuracy")
    ax.set_title(f"{factor_name} — Direction Accuracy by Horizon")
    for bar, acc in zip(bars, accuracies):
        ax.text(bar.get_width() + 0.02, bar.get_y() + bar.get_height() / 2,
                f"{acc:.1%}", va="center")


def plot_mae_over_time(detail_df: pd.DataFrame, ax=None):
    """MAE over time using rolling window on prediction errors."""
    if detail_df.empty or "predictions" not in detail_df.columns:
        return
    if ax is None:
        _, ax = plt.subplots(figsize=(10, 4))
    # We can only compute MAE where we have predictions and price
    # This is a proxy — actual MAE requires future price validation
    ax.set_title("Price tracking — filtered vs raw")
    if "filtered_price" in detail_df.columns:
        ax.plot(detail_df["datetime"], detail_df["price"], alpha=0.5, label="Raw price")
        ax.plot(detail_df["datetime"], detail_df["filtered_price"], label="Filtered price")
        ax.legend()
        ax.set_ylabel("Price")


def plot_error_distribution(results: dict, factor_name: str, ax=None):
    """MAE distribution by horizon."""
    table = horizon_accuracy_table(results, factor_name)
    if table.empty:
        return
    if ax is None:
        _, ax = plt.subplots(figsize=(8, 4))
    ax.bar(table["horizon"], table["mae"], color="steelblue")
    ax.set_ylabel("MAE")
    ax.set_title(f"{factor_name} — MAE by Horizon")


def main():
    if len(sys.argv) < 2:
        print("Usage: python plot_accuracy.py <results.json> [detail.jsonl] [factor_name]")
        sys.exit(1)

    results = load_replay_json(sys.argv[1])
    detail_df = load_detail_log(sys.argv[2]) if len(sys.argv) > 2 else pd.DataFrame()
    factor_name = sys.argv[3] if len(sys.argv) > 3 else "hierarchical-filters"

    fig, axes = plt.subplots(2, 2, figsize=(14, 10))
    fig.suptitle(f"Accuracy Analysis — {factor_name}", fontsize=14)

    plot_direction_heatmap(results, factor_name, axes[0, 0])
    plot_error_distribution(results, factor_name, axes[0, 1])

    if not detail_df.empty:
        plot_mae_over_time(detail_df, axes[1, 0])

    # Cumulative signal count
    factor_data = None
    for f in results.get("factors", []):
        if f["name"] == factor_name:
            factor_data = f
    if factor_data:
        info_text = (
            f"Signals: {factor_data.get('signals', 0)}\n"
            f"Direction Acc: {factor_data.get('direction_accuracy', 0):.1%}\n"
            f"MAE: {factor_data.get('mae', 0):.4f}\n"
            f"Predictions: {factor_data.get('predictions', 0)}"
        )
        axes[1, 1].text(0.5, 0.5, info_text, transform=axes[1, 1].transAxes,
                        ha="center", va="center", fontsize=12, fontfamily="monospace",
                        bbox=dict(boxstyle="round", facecolor="wheat", alpha=0.5))
        axes[1, 1].set_title("Summary")
        axes[1, 1].axis("off")

    plt.tight_layout()
    plt.savefig("accuracy_analysis.png", dpi=150)
    print("Saved accuracy_analysis.png")
    plt.show()


if __name__ == "__main__":
    main()
