"""Shared data loading utilities for analysis scripts."""
import json
import sys
from pathlib import Path

import numpy as np
import pandas as pd


def load_replay_json(path: str) -> dict:
    """Load replay results from --output-json output."""
    with open(path) as f:
        return json.load(f)


def load_detail_log(path: str) -> pd.DataFrame:
    """Load per-tick detail log JSONL into a DataFrame."""
    records = []
    with open(path) as f:
        for line in f:
            line = line.strip()
            if line:
                records.append(json.loads(line))
    if not records:
        print(f"Warning: no records in {path}", file=sys.stderr)
        return pd.DataFrame()
    df = pd.DataFrame(records)
    if "timestamp" in df.columns:
        df["datetime"] = pd.to_datetime(df["timestamp"], unit="s")
        df = df.sort_values("timestamp").reset_index(drop=True)
    return df


def extract_predictions(df: pd.DataFrame) -> pd.DataFrame:
    """Expand predictions column into separate rows per horizon."""
    rows = []
    for _, row in df.iterrows():
        if "predictions" not in row or not isinstance(row["predictions"], list):
            continue
        for pred in row["predictions"]:
            rows.append({
                "timestamp": row["timestamp"],
                "price": row["price"],
                "horizon_secs": pred["horizon_secs"],
                "predicted_price": pred["predicted_price"],
                "bound_low": pred["bounds"][0],
                "bound_high": pred["bounds"][1],
            })
    return pd.DataFrame(rows)


def extract_factor_results(results: dict, factor_name: str) -> dict | None:
    """Extract a specific factor's scorecard from replay results."""
    for f in results.get("factors", []):
        if f["name"] == factor_name:
            return f
    return None


def horizon_accuracy_table(results: dict, factor_name: str) -> pd.DataFrame:
    """Build horizon accuracy DataFrame from replay results."""
    factor = extract_factor_results(results, factor_name)
    if not factor:
        return pd.DataFrame()
    ha = factor.get("horizon_accuracy", {})
    rows = []
    for horizon, metrics in ha.items():
        rows.append({
            "horizon": horizon,
            "total": metrics.get("total", 0),
            "direction_accuracy": metrics.get("direction", 0),
            "mae": metrics.get("mae", 0),
            "calibration": metrics.get("calibration", 0),
        })
    return pd.DataFrame(rows)
