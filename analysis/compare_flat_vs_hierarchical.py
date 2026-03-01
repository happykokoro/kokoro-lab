"""A/B comparison: enhanced-filters (flat) vs hierarchical-filters."""
import sys

import matplotlib.pyplot as plt
import numpy as np
import pandas as pd

from load_results import load_replay_json, extract_factor_results, horizon_accuracy_table


def compare_direction_accuracy(flat_results: dict, hier_results: dict, ax=None):
    """Side-by-side direction accuracy by horizon."""
    if ax is None:
        _, ax = plt.subplots(figsize=(10, 5))

    flat_table = horizon_accuracy_table(flat_results, "enhanced-filters")
    hier_table = horizon_accuracy_table(hier_results, "hierarchical-filters")

    horizons = ["30s", "60s", "300s", "3600s"]
    x = np.arange(len(horizons))
    width = 0.35

    flat_vals = []
    hier_vals = []
    for h in horizons:
        flat_row = flat_table[flat_table["horizon"] == h]
        flat_vals.append(flat_row["direction_accuracy"].values[0] if not flat_row.empty else 0)
        hier_row = hier_table[hier_table["horizon"] == h]
        hier_vals.append(hier_row["direction_accuracy"].values[0] if not hier_row.empty else 0)

    bars1 = ax.bar(x - width / 2, flat_vals, width, label="Enhanced (flat)", color="steelblue")
    bars2 = ax.bar(x + width / 2, hier_vals, width, label="Hierarchical", color="coral")

    ax.set_xticks(x)
    ax.set_xticklabels(horizons)
    ax.set_ylabel("Direction Accuracy")
    ax.set_title("Direction Accuracy — Flat vs Hierarchical")
    ax.set_ylim(0, 1)
    ax.legend()

    for bar, val in zip(bars1, flat_vals):
        ax.text(bar.get_x() + bar.get_width() / 2, bar.get_height() + 0.02,
                f"{val:.0%}", ha="center", va="bottom", fontsize=9)
    for bar, val in zip(bars2, hier_vals):
        ax.text(bar.get_x() + bar.get_width() / 2, bar.get_height() + 0.02,
                f"{val:.0%}", ha="center", va="bottom", fontsize=9)


def compare_mae(flat_results: dict, hier_results: dict, ax=None):
    """MAE comparison bars by horizon."""
    if ax is None:
        _, ax = plt.subplots(figsize=(10, 5))

    flat_table = horizon_accuracy_table(flat_results, "enhanced-filters")
    hier_table = horizon_accuracy_table(hier_results, "hierarchical-filters")

    horizons = ["30s", "60s", "300s", "3600s"]
    x = np.arange(len(horizons))
    width = 0.35

    flat_vals = []
    hier_vals = []
    for h in horizons:
        flat_row = flat_table[flat_table["horizon"] == h]
        flat_vals.append(flat_row["mae"].values[0] if not flat_row.empty else 0)
        hier_row = hier_table[hier_table["horizon"] == h]
        hier_vals.append(hier_row["mae"].values[0] if not hier_row.empty else 0)

    ax.bar(x - width / 2, flat_vals, width, label="Enhanced (flat)", color="steelblue")
    ax.bar(x + width / 2, hier_vals, width, label="Hierarchical", color="coral")

    ax.set_xticks(x)
    ax.set_xticklabels(horizons)
    ax.set_ylabel("MAE")
    ax.set_title("Mean Absolute Error — Flat vs Hierarchical")
    ax.legend()


def compare_summary(flat_results: dict, hier_results: dict, ax=None):
    """Text summary comparison."""
    if ax is None:
        _, ax = plt.subplots(figsize=(8, 4))

    flat = extract_factor_results(flat_results, "enhanced-filters")
    hier = extract_factor_results(hier_results, "hierarchical-filters")

    lines = ["Metric                  | Flat      | Hierarchical"]
    lines.append("-" * 55)
    if flat and hier:
        lines.append(f"Signals                 | {flat.get('signals', 0):>9} | {hier.get('signals', 0):>12}")
        lines.append(f"Direction Accuracy      | {flat.get('direction_accuracy', 0):>8.1%} | {hier.get('direction_accuracy', 0):>11.1%}")
        lines.append(f"MAE                     | {flat.get('mae', 0):>9.4f} | {hier.get('mae', 0):>12.4f}")
        lines.append(f"Predictions             | {flat.get('predictions', 0):>9} | {hier.get('predictions', 0):>12}")

    text = "\n".join(lines)
    ax.text(0.05, 0.5, text, transform=ax.transAxes, fontsize=10,
            fontfamily="monospace", va="center",
            bbox=dict(boxstyle="round", facecolor="lightyellow", alpha=0.8))
    ax.set_title("Summary Comparison")
    ax.axis("off")


def main():
    if len(sys.argv) < 3:
        print("Usage: python compare_flat_vs_hierarchical.py <flat_results.json> <hier_results.json>")
        print("  Generate with: cargo run -p lab -- --replay data.jsonl --output-json > results.json")
        sys.exit(1)

    flat_results = load_replay_json(sys.argv[1])
    hier_results = load_replay_json(sys.argv[2])

    fig, axes = plt.subplots(2, 2, figsize=(14, 10))
    fig.suptitle("Flat vs Hierarchical Filter Comparison", fontsize=14)

    compare_direction_accuracy(flat_results, hier_results, axes[0, 0])
    compare_mae(flat_results, hier_results, axes[0, 1])
    compare_summary(flat_results, hier_results, axes[1, 0])

    # Calibration comparison
    flat_table = horizon_accuracy_table(flat_results, "enhanced-filters")
    hier_table = horizon_accuracy_table(hier_results, "hierarchical-filters")
    horizons = ["30s", "60s", "300s", "3600s"]
    x = np.arange(len(horizons))
    width = 0.35
    flat_cal = [flat_table[flat_table["horizon"] == h]["calibration"].values[0]
                if not flat_table[flat_table["horizon"] == h].empty else 0 for h in horizons]
    hier_cal = [hier_table[hier_table["horizon"] == h]["calibration"].values[0]
                if not hier_table[hier_table["horizon"] == h].empty else 0 for h in horizons]
    axes[1, 1].bar(x - width / 2, flat_cal, width, label="Flat", color="steelblue")
    axes[1, 1].bar(x + width / 2, hier_cal, width, label="Hierarchical", color="coral")
    axes[1, 1].set_xticks(x)
    axes[1, 1].set_xticklabels(horizons)
    axes[1, 1].set_ylabel("Calibration")
    axes[1, 1].set_title("Calibration (% within bounds)")
    axes[1, 1].legend()

    plt.tight_layout()
    plt.savefig("comparison.png", dpi=150)
    print("Saved comparison.png")
    plt.show()


if __name__ == "__main__":
    main()
