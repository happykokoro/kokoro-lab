#!/usr/bin/env python3
"""Analyze detail log from hierarchical filter replay to diagnose prediction accuracy.

Usage:
    python3 scripts/analyze-detail-log.py /tmp/detail-3d-1m.jsonl
"""

import json
import sys
import math
from collections import defaultdict


def main():
    if len(sys.argv) < 2:
        print("Usage: analyze-detail-log.py <detail.jsonl>", file=sys.stderr)
        sys.exit(1)

    path = sys.argv[1]
    events = []
    with open(path) as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            try:
                events.append(json.loads(line))
            except json.JSONDecodeError:
                continue

    print(f"Loaded {len(events)} events from {path}")

    # Only events with predictions (after warmup)
    pred_events = [e for e in events if "predictions" in e and e.get("predictions")]
    print(f"Events with predictions: {len(pred_events)}")

    if not pred_events:
        print("No prediction events found.")
        return

    # Build price lookup: timestamp -> price
    price_by_ts = {e["timestamp"]: e["price"] for e in events}
    timestamps = sorted(price_by_ts.keys())

    def price_at_offset(ts, offset_secs):
        """Find closest price to ts + offset_secs."""
        target = ts + offset_secs
        # Binary search for closest
        lo, hi = 0, len(timestamps) - 1
        while lo < hi:
            mid = (lo + hi) // 2
            if timestamps[mid] < target:
                lo = mid + 1
            else:
                hi = mid
        if lo > 0 and abs(timestamps[lo - 1] - target) < abs(timestamps[lo] - target):
            lo -= 1
        found_ts = timestamps[lo]
        if abs(found_ts - target) > offset_secs * 0.5:  # too far
            return None
        return price_by_ts[found_ts]

    # ── Analysis 1: Velocity vs actual direction ──
    print("\n" + "=" * 70)
    print("ANALYSIS 1: Velocity signal vs actual direction")
    print("=" * 70)
    horizons = [30, 60, 300, 3600]
    for h in horizons:
        correct = 0
        total = 0
        vel_magnitudes = []
        for e in pred_events:
            actual = price_at_offset(e["timestamp"], h)
            if actual is None:
                continue
            current = e["price"]
            vel = e.get("conditioned_velocity", 0)
            actual_dir = 1 if actual > current else (-1 if actual < current else 0)
            vel_dir = 1 if vel > 0 else (-1 if vel < 0 else 0)
            if actual_dir == 0:
                continue
            total += 1
            if vel_dir == actual_dir:
                correct += 1
            vel_magnitudes.append(abs(vel))
        acc = correct / total * 100 if total else 0
        avg_vel = sum(vel_magnitudes) / len(vel_magnitudes) if vel_magnitudes else 0
        print(f"  {h:>5}s: velocity direction accuracy = {acc:.1f}% ({correct}/{total}), avg |vel| = {avg_vel:.6f}")

    # ── Analysis 2: Prediction vs actual direction ──
    print("\n" + "=" * 70)
    print("ANALYSIS 2: Prediction (from generate_predictions) vs actual direction")
    print("=" * 70)
    for h in horizons:
        correct = 0
        total = 0
        for e in pred_events:
            actual = price_at_offset(e["timestamp"], h)
            if actual is None:
                continue
            current = e["price"]
            pred_list = e.get("predictions", [])
            pred = next((p for p in pred_list if p["horizon_secs"] == h), None)
            if pred is None:
                continue
            actual_dir = 1 if actual > current else (-1 if actual < current else 0)
            pred_dir = 1 if pred["predicted_price"] > current else (-1 if pred["predicted_price"] < current else 0)
            if actual_dir == 0:
                continue
            total += 1
            if pred_dir == actual_dir:
                correct += 1
        acc = correct / total * 100 if total else 0
        print(f"  {h:>5}s: prediction direction accuracy = {acc:.1f}% ({correct}/{total})")

    # ── Analysis 3: Velocity sign stability ──
    print("\n" + "=" * 70)
    print("ANALYSIS 3: Velocity sign age distribution")
    print("=" * 70)
    ages = [e.get("velocity_sign_age", 0) for e in pred_events]
    buckets = defaultdict(int)
    for a in ages:
        if a == 0:
            buckets["flip (0)"] += 1
        elif a <= 3:
            buckets["1-3"] += 1
        elif a <= 10:
            buckets["4-10"] += 1
        elif a <= 30:
            buckets["11-30"] += 1
        else:
            buckets["31+"] += 1
    total = len(ages)
    for k in ["flip (0)", "1-3", "4-10", "11-30", "31+"]:
        n = buckets[k]
        print(f"  {k:>10}: {n:>5} ({n/total*100:.1f}%)")

    # ── Analysis 4: Velocity accuracy BY sign age ──
    print("\n" + "=" * 70)
    print("ANALYSIS 4: 300s velocity direction accuracy BY velocity_sign_age")
    print("=" * 70)
    age_buckets = [(0, 0, "flip"), (1, 3, "1-3"), (4, 10, "4-10"), (11, 30, "11-30"), (31, 9999, "31+")]
    for lo, hi, label in age_buckets:
        correct = 0
        total = 0
        for e in pred_events:
            age = e.get("velocity_sign_age", 0)
            if age < lo or age > hi:
                continue
            actual = price_at_offset(e["timestamp"], 300)
            if actual is None:
                continue
            current = e["price"]
            vel = e.get("conditioned_velocity", 0)
            actual_dir = 1 if actual > current else (-1 if actual < current else 0)
            vel_dir = 1 if vel > 0 else (-1 if vel < 0 else 0)
            if actual_dir == 0:
                continue
            total += 1
            if vel_dir == actual_dir:
                correct += 1
        acc = correct / total * 100 if total else 0
        print(f"  age {label:>5}: {acc:.1f}% ({correct}/{total})")

    # ── Analysis 5: Regime breakdown ──
    print("\n" + "=" * 70)
    print("ANALYSIS 5: Direction accuracy by regime (300s horizon)")
    print("=" * 70)
    regime_stats = defaultdict(lambda: {"correct": 0, "total": 0})
    for e in pred_events:
        regime = e.get("regime", "Unknown")
        actual = price_at_offset(e["timestamp"], 300)
        if actual is None:
            continue
        current = e["price"]
        pred_list = e.get("predictions", [])
        pred = next((p for p in pred_list if p["horizon_secs"] == 300), None)
        if pred is None:
            continue
        actual_dir = 1 if actual > current else (-1 if actual < current else 0)
        pred_dir = 1 if pred["predicted_price"] > current else (-1 if pred["predicted_price"] < current else 0)
        if actual_dir == 0:
            continue
        regime_stats[regime]["total"] += 1
        if pred_dir == actual_dir:
            regime_stats[regime]["correct"] += 1
    for regime, stats in sorted(regime_stats.items()):
        acc = stats["correct"] / stats["total"] * 100 if stats["total"] else 0
        print(f"  {regime:>12}: {acc:.1f}% ({stats['correct']}/{stats['total']})")

    # ── Analysis 6: Hurst exponent distribution ──
    print("\n" + "=" * 70)
    print("ANALYSIS 6: Hurst exponent distribution")
    print("=" * 70)
    hursts = [e.get("statistical", {}).get("hurst_exponent", 0.5) for e in pred_events]
    h_buckets = defaultdict(int)
    for h in hursts:
        if h < 0.35:
            h_buckets["<0.35 (reverting)"] += 1
        elif h < 0.45:
            h_buckets["0.35-0.45"] += 1
        elif h < 0.55:
            h_buckets["0.45-0.55 (random)"] += 1
        elif h < 0.65:
            h_buckets["0.55-0.65"] += 1
        else:
            h_buckets[">=0.65 (trending)"] += 1
    h_total = len(hursts) or 1
    for k in ["<0.35 (reverting)", "0.35-0.45", "0.45-0.55 (random)", "0.55-0.65", ">=0.65 (trending)"]:
        n = h_buckets[k]
        print(f"  {k:>25}: {n:>5} ({n/h_total*100:.1f}%)")

    # ── Analysis 7: Filtered price vs raw price lag ──
    print("\n" + "=" * 70)
    print("ANALYSIS 7: Filter lag (filtered_price vs raw price)")
    print("=" * 70)
    lags = []
    for e in pred_events:
        fp = e.get("filtered_price", 0)
        rp = e.get("price", 0)
        if rp > 0:
            lags.append((fp - rp) / rp * 100)
    if lags:
        avg_lag = sum(lags) / len(lags)
        abs_lags = [abs(l) for l in lags]
        avg_abs_lag = sum(abs_lags) / len(abs_lags)
        max_lag = max(abs_lags)
        print(f"  Mean bias: {avg_lag:.4f}%")
        print(f"  Mean |lag|: {avg_abs_lag:.4f}%")
        print(f"  Max |lag|: {max_lag:.4f}%")

    # ── Analysis 8: Innovation gating frequency ──
    print("\n" + "=" * 70)
    print("ANALYSIS 8: Confidence and uncertainty stats")
    print("=" * 70)
    confs = [e.get("confidence", 0) for e in pred_events]
    uncs = [e.get("precision_uncertainty", 0) for e in pred_events]
    if confs:
        print(f"  Confidence: mean={sum(confs)/len(confs):.3f}, min={min(confs):.3f}, max={max(confs):.3f}")
    if uncs:
        print(f"  Uncertainty: mean={sum(uncs)/len(uncs):.3f}, min={min(uncs):.3f}, max={max(uncs):.3f}")

    # ── Analysis 9: Actual price change distribution at each horizon ──
    print("\n" + "=" * 70)
    print("ANALYSIS 9: Actual price change distribution (% of current price)")
    print("=" * 70)
    for h in horizons:
        changes = []
        for e in pred_events:
            actual = price_at_offset(e["timestamp"], h)
            if actual is None:
                continue
            change = (actual - e["price"]) / e["price"] * 100
            changes.append(change)
        if changes:
            changes.sort()
            n = len(changes)
            mean_ch = sum(changes) / n
            abs_changes = [abs(c) for c in changes]
            mean_abs = sum(abs_changes) / n
            median_abs = sorted(abs_changes)[n // 2]
            p10 = changes[int(n * 0.1)]
            p90 = changes[int(n * 0.9)]
            print(f"  {h:>5}s: mean={mean_ch:+.4f}%, mean|change|={mean_abs:.4f}%, median|change|={median_abs:.4f}%, [p10={p10:+.4f}%, p90={p90:+.4f}%] (n={n})")

    # ── Analysis 10: prediction magnitude vs actual ──
    print("\n" + "=" * 70)
    print("ANALYSIS 10: Predicted vs actual move magnitude")
    print("=" * 70)
    for h in horizons:
        pred_moves = []
        actual_moves = []
        for e in pred_events:
            actual = price_at_offset(e["timestamp"], h)
            if actual is None:
                continue
            pred_list = e.get("predictions", [])
            pred = next((p for p in pred_list if p["horizon_secs"] == h), None)
            if pred is None:
                continue
            pred_pct = (pred["predicted_price"] - e["price"]) / e["price"] * 100
            actual_pct = (actual - e["price"]) / e["price"] * 100
            pred_moves.append(pred_pct)
            actual_moves.append(actual_pct)
        if pred_moves:
            avg_pred = sum(abs(p) for p in pred_moves) / len(pred_moves)
            avg_actual = sum(abs(a) for a in actual_moves) / len(actual_moves)
            ratio = avg_pred / avg_actual if avg_actual > 0 else float('inf')
            print(f"  {h:>5}s: avg|predicted move|={avg_pred:.4f}%, avg|actual move|={avg_actual:.4f}%, ratio={ratio:.2f}x")


    # ── Analysis 11: Volume vs direction accuracy ──
    print("\n" + "=" * 70)
    print("ANALYSIS 11: Volume vs direction accuracy (300s horizon)")
    print("=" * 70)
    vol_buckets = {"high_vol (>1.5)": {"correct": 0, "total": 0},
                   "low_vol (<0.5)": {"correct": 0, "total": 0},
                   "normal_vol": {"correct": 0, "total": 0}}
    for e in pred_events:
        vol_info = e.get("volume", {})
        rv = vol_info.get("relative_volume") if isinstance(vol_info, dict) else None
        if rv is None:
            continue
        actual = price_at_offset(e["timestamp"], 300)
        if actual is None:
            continue
        current = e["price"]
        pred_list = e.get("predictions", [])
        pred = next((p for p in pred_list if p["horizon_secs"] == 300), None)
        if pred is None:
            continue
        actual_dir = 1 if actual > current else (-1 if actual < current else 0)
        pred_dir = 1 if pred["predicted_price"] > current else (-1 if pred["predicted_price"] < current else 0)
        if actual_dir == 0:
            continue
        if rv > 1.5:
            bucket = "high_vol (>1.5)"
        elif rv < 0.5:
            bucket = "low_vol (<0.5)"
        else:
            bucket = "normal_vol"
        vol_buckets[bucket]["total"] += 1
        if pred_dir == actual_dir:
            vol_buckets[bucket]["correct"] += 1
    for label, stats in vol_buckets.items():
        acc = stats["correct"] / stats["total"] * 100 if stats["total"] else 0
        print(f"  {label:>18}: {acc:.1f}% ({stats['correct']}/{stats['total']})")

    # ── Analysis 12: Buy pressure ratio signal ──
    print("\n" + "=" * 70)
    print("ANALYSIS 12: Buy pressure ratio vs actual direction (300s)")
    print("=" * 70)
    bp_buckets = {"buy_heavy (>0.6)": {"correct": 0, "total": 0},
                  "sell_heavy (<0.4)": {"correct": 0, "total": 0},
                  "balanced": {"correct": 0, "total": 0}}
    for e in pred_events:
        vol_info = e.get("volume", {})
        bpr = vol_info.get("buy_pressure_ratio") if isinstance(vol_info, dict) else None
        if bpr is None:
            continue
        actual = price_at_offset(e["timestamp"], 300)
        if actual is None:
            continue
        current = e["price"]
        actual_dir = 1 if actual > current else (-1 if actual < current else 0)
        if actual_dir == 0:
            continue
        if bpr > 0.6:
            bucket = "buy_heavy (>0.6)"
            predicted_dir = 1
        elif bpr < 0.4:
            bucket = "sell_heavy (<0.4)"
            predicted_dir = -1
        else:
            bucket = "balanced"
            predicted_dir = 0
        bp_buckets[bucket]["total"] += 1
        if predicted_dir == actual_dir:
            bp_buckets[bucket]["correct"] += 1
    for label, stats in bp_buckets.items():
        acc = stats["correct"] / stats["total"] * 100 if stats["total"] else 0
        print(f"  {label:>20}: {acc:.1f}% ({stats['correct']}/{stats['total']})")

    # ── Analysis 13: GK vs close-to-close volatility ──
    print("\n" + "=" * 70)
    print("ANALYSIS 13: Garman-Klass vs realized volatility comparison")
    print("=" * 70)
    gk_vals = []
    rv_vals = []
    for e in pred_events:
        vol_info = e.get("volume", {})
        gk = vol_info.get("gk_volatility") if isinstance(vol_info, dict) else None
        rv = e.get("realized_volatility")
        if gk is not None and rv is not None and rv > 0:
            gk_vals.append(gk)
            rv_vals.append(rv)
    if gk_vals:
        avg_gk = sum(gk_vals) / len(gk_vals)
        avg_rv = sum(rv_vals) / len(rv_vals)
        ratios = [g / r if r > 1e-12 else 0 for g, r in zip(gk_vals, rv_vals)]
        avg_ratio = sum(ratios) / len(ratios)
        print(f"  Mean GK volatility: {avg_gk:.6f}")
        print(f"  Mean close-to-close RV: {avg_rv:.6f}")
        print(f"  Mean GK/RV ratio: {avg_ratio:.3f}")
        print(f"  Samples: {len(gk_vals)}")
    else:
        print("  No volume data available (enable_volume_tracking may be off)")

    # ── Analysis 14: H-inf gating frequency ──
    print("\n" + "=" * 70)
    print("ANALYSIS 14: H-inf innovation gating frequency")
    print("=" * 70)
    gated_count = 0
    inflated_count = 0
    hinf_total = 0
    for e in events:
        hinf = e.get("hinf_internals", {})
        if not isinstance(hinf, dict) or "gated" not in hinf:
            continue
        hinf_total += 1
        if hinf.get("gated"):
            gated_count += 1
        if hinf.get("inflated"):
            inflated_count += 1
    if hinf_total:
        print(f"  Gated (rejected): {gated_count}/{hinf_total} ({gated_count/hinf_total*100:.1f}%)")
        print(f"  Inflated (softened): {inflated_count}/{hinf_total} ({inflated_count/hinf_total*100:.1f}%)")
        print(f"  Normal pass-through: {hinf_total - gated_count - inflated_count}/{hinf_total} ({(hinf_total - gated_count - inflated_count)/hinf_total*100:.1f}%)")
    else:
        print("  No H-inf internal data available")

    # ── Analysis 15: Volume-price divergence ──
    print("\n" + "=" * 70)
    print("ANALYSIS 15: Volume-price divergence (declining vol + accelerating price)")
    print("=" * 70)
    divergence_events = 0
    divergence_reversals = 0
    total_checked = 0
    for i, e in enumerate(pred_events):
        vol_info = e.get("volume", {})
        if not isinstance(vol_info, dict):
            continue
        vol_trend = vol_info.get("volume_trend", 0)
        vel = e.get("conditioned_velocity", 0)
        if vol_trend is None or vel is None:
            continue
        # Divergence: volume declining but velocity strong
        if vol_trend < 0 and abs(vel) > 1e-5:
            divergence_events += 1
            # Check if reversal happens within next 300s
            actual = price_at_offset(e["timestamp"], 300)
            if actual is not None:
                total_checked += 1
                current = e["price"]
                vel_dir = 1 if vel > 0 else -1
                actual_dir = 1 if actual > current else (-1 if actual < current else 0)
                if vel_dir != actual_dir and actual_dir != 0:
                    divergence_reversals += 1
    if total_checked:
        print(f"  Divergence events: {divergence_events}")
        print(f"  Of checked: {divergence_reversals}/{total_checked} led to reversal ({divergence_reversals/total_checked*100:.1f}%)")
    else:
        print("  No volume-price divergence data available")


    # ── Analysis 16: Normalized Innovation Distribution ──
    print("\n" + "=" * 70)
    print("ANALYSIS 16: Normalized innovation distribution (per-filter)")
    print("=" * 70)
    for filter_key in ["hinf_internals", "hinf_fast", "hinf_medium", "hinf_slow"]:
        innovations = []
        variances = []
        gated_count = 0
        total_count = 0
        for e in events:
            hinf = e.get(filter_key, {})
            if not isinstance(hinf, dict) or "innovation" not in hinf:
                continue
            total_count += 1
            inn = hinf.get("innovation", 0)
            var = hinf.get("innovation_variance", 0)
            if hinf.get("gated"):
                gated_count += 1
            if var > 1e-20:
                innovations.append(inn)
                variances.append(var)
        if not innovations:
            continue
        norm_inn = [abs(i) / math.sqrt(v) for i, v in zip(innovations, variances)]
        mean_norm = sum(norm_inn) / len(norm_inn)
        std_norm = math.sqrt(sum((x - mean_norm) ** 2 for x in norm_inn) / len(norm_inn)) if len(norm_inn) > 1 else 0
        outside_2s = sum(1 for x in norm_inn if x > 2.0)
        outside_4s = sum(1 for x in norm_inn if x > 4.0)
        n = len(norm_inn)
        print(f"  {filter_key}:")
        print(f"    mean|normalized innovation| = {mean_norm:.4f} (target ~1.0)")
        print(f"    std = {std_norm:.4f}")
        print(f"    outside 2σ: {outside_2s}/{n} ({outside_2s/n*100:.1f}%)")
        print(f"    outside 4σ: {outside_4s}/{n} ({outside_4s/n*100:.1f}%)")
        if total_count:
            print(f"    gated: {gated_count}/{total_count} ({gated_count/total_count*100:.1f}%)")

    # ── Analysis 17: Confidence Calibration ──
    print("\n" + "=" * 70)
    print("ANALYSIS 17: Confidence calibration (accuracy by confidence bucket)")
    print("=" * 70)
    conf_buckets = {"<0.3": {"correct": 0, "total": 0},
                    "0.3-0.5": {"correct": 0, "total": 0},
                    "0.5-0.7": {"correct": 0, "total": 0},
                    ">0.7": {"correct": 0, "total": 0}}
    for h in [60, 300]:
        print(f"  Horizon: {h}s")
        for k in conf_buckets:
            conf_buckets[k] = {"correct": 0, "total": 0}
        for e in pred_events:
            conf = e.get("confidence", 0)
            actual = price_at_offset(e["timestamp"], h)
            if actual is None:
                continue
            current = e["price"]
            pred_list = e.get("predictions", [])
            pred = next((p for p in pred_list if p["horizon_secs"] == h), None)
            if pred is None:
                continue
            actual_dir = 1 if actual > current else (-1 if actual < current else 0)
            pred_dir = 1 if pred["predicted_price"] > current else (-1 if pred["predicted_price"] < current else 0)
            if actual_dir == 0:
                continue
            if conf < 0.3:
                bucket = "<0.3"
            elif conf < 0.5:
                bucket = "0.3-0.5"
            elif conf < 0.7:
                bucket = "0.5-0.7"
            else:
                bucket = ">0.7"
            conf_buckets[bucket]["total"] += 1
            if pred_dir == actual_dir:
                conf_buckets[bucket]["correct"] += 1
        for label in ["<0.3", "0.3-0.5", "0.5-0.7", ">0.7"]:
            stats = conf_buckets[label]
            acc = stats["correct"] / stats["total"] * 100 if stats["total"] else 0
            print(f"    conf {label:>7}: {acc:.1f}% ({stats['correct']}/{stats['total']})")

    # ── Analysis 18: Multi-Filter Agreement vs Accuracy ──
    print("\n" + "=" * 70)
    print("ANALYSIS 18: Multi-filter agreement vs accuracy")
    print("=" * 70)
    for h in [60, 300, 3600]:
        agree_correct = 0
        agree_total = 0
        disagree_correct = 0
        disagree_total = 0
        for e in pred_events:
            # Check for multi-filter data
            fast = e.get("hinf_fast", {})
            medium = e.get("hinf_medium", {})
            slow = e.get("hinf_slow", {})
            if not all(isinstance(x, dict) and "velocity" in x for x in [fast, medium, slow]):
                continue
            fast_dir = 1 if fast["velocity"] > 0 else -1
            med_dir = 1 if medium["velocity"] > 0 else -1
            slow_dir = 1 if slow["velocity"] > 0 else -1
            all_agree = (fast_dir == med_dir == slow_dir)

            actual = price_at_offset(e["timestamp"], h)
            if actual is None:
                continue
            current = e["price"]
            pred_list = e.get("predictions", [])
            pred = next((p for p in pred_list if p["horizon_secs"] == h), None)
            if pred is None:
                continue
            actual_dir = 1 if actual > current else (-1 if actual < current else 0)
            pred_dir = 1 if pred["predicted_price"] > current else (-1 if pred["predicted_price"] < current else 0)
            if actual_dir == 0:
                continue
            correct = (pred_dir == actual_dir)
            if all_agree:
                agree_total += 1
                if correct:
                    agree_correct += 1
            else:
                disagree_total += 1
                if correct:
                    disagree_correct += 1
        agree_acc = agree_correct / agree_total * 100 if agree_total else 0
        disagree_acc = disagree_correct / disagree_total * 100 if disagree_total else 0
        print(f"  {h:>5}s: all_agree={agree_acc:.1f}% ({agree_correct}/{agree_total}), disagree={disagree_acc:.1f}% ({disagree_correct}/{disagree_total})")

    # ── Analysis 19: Per-Filter Velocity Direction Accuracy ──
    print("\n" + "=" * 70)
    print("ANALYSIS 19: Per-filter velocity direction accuracy at matched horizon")
    print("=" * 70)
    filter_horizon_map = [
        ("hinf_fast", 60, "fast→60s"),
        ("hinf_medium", 300, "medium→300s"),
        ("hinf_slow", 3600, "slow→3600s"),
    ]
    for filter_key, h, label in filter_horizon_map:
        correct = 0
        total = 0
        for e in pred_events:
            fdata = e.get(filter_key, {})
            if not isinstance(fdata, dict) or "velocity" not in fdata:
                continue
            vel = fdata["velocity"]
            actual = price_at_offset(e["timestamp"], h)
            if actual is None:
                continue
            current = e["price"]
            actual_dir = 1 if actual > current else (-1 if actual < current else 0)
            vel_dir = 1 if vel > 0 else (-1 if vel < 0 else 0)
            if actual_dir == 0:
                continue
            total += 1
            if vel_dir == actual_dir:
                correct += 1
        acc = correct / total * 100 if total else 0
        print(f"  {label:>15}: {acc:.1f}% ({correct}/{total})")


if __name__ == "__main__":
    main()
