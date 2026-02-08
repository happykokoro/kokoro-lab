#!/usr/bin/env python3
"""A/B comparison: detectors enabled vs disabled on replay scenarios.

Usage:
    # Synthetic scenarios
    python3 scripts/compare-detectors.py --scenarios crash,manipulation,realistic --steps 240

    # Real data
    python3 scripts/compare-detectors.py --replay /tmp/sol-feb17-19.jsonl

    # Single scenario with custom steps
    python3 scripts/compare-detectors.py --scenarios manipulation --steps 300
"""

import argparse
import bisect
import json
import os
import subprocess
import sys
import tempfile
from collections import defaultdict
from pathlib import Path


PROJECT_ROOT = Path(__file__).resolve().parent.parent
BASELINE_TOML = PROJECT_ROOT / "strategies" / "lab" / "hierarchical-baseline.toml"
EXPERIMENTAL_TOML = PROJECT_ROOT / "strategies" / "lab" / "hierarchical-experimental.toml"
LAB_BIN = "cargo"


def run_command(cmd, env=None, timeout=300):
    """Run a command and return (returncode, stdout, stderr)."""
    merged_env = {**os.environ, **(env or {})}
    result = subprocess.run(
        cmd, capture_output=True, text=True, env=merged_env, timeout=timeout
    )
    return result.returncode, result.stdout, result.stderr


def generate_scenario(scenario, steps, token_mint="SOL"):
    """Generate a JSONL scenario file, return path."""
    path = os.path.join(tempfile.gettempdir(), f"detector-{scenario}.jsonl")
    cmd = [
        LAB_BIN, "run", "-p", "lab", "--",
        "--generate", scenario,
        "--steps", str(steps),
        "--token-mint", token_mint,
    ]
    rc, stdout, stderr = run_command(cmd, timeout=120)
    if rc != 0:
        print(f"  [ERROR] Failed to generate {scenario}: {stderr[:500]}", file=sys.stderr)
        return None
    if not stdout.strip():
        print(f"  [ERROR] Empty output for {scenario}", file=sys.stderr)
        return None
    with open(path, "w") as f:
        f.write(stdout)
    lines = [l for l in stdout.strip().split("\n") if l]
    print(f"  Generated {scenario}: {len(lines)} events -> {path}")
    return path


def run_replay(replay_path, strategy_toml, label):
    """Run replay with a strategy, return (output_json_path, detail_log_path)."""
    output_path = os.path.join(tempfile.gettempdir(), f"detector-{label}-output.json")
    detail_path = os.path.join(tempfile.gettempdir(), f"detector-{label}-detail.jsonl")
    cmd = [
        LAB_BIN, "run", "-p", "lab", "--",
        "--replay", replay_path,
        "--output-json",
        "--detail-log", detail_path,
    ]
    env = {"STRATEGY_PATH": str(strategy_toml)}
    rc, stdout, stderr = run_command(cmd, env=env, timeout=300)
    if rc != 0:
        print(f"  [ERROR] Replay {label} failed: {stderr[:500]}", file=sys.stderr)
        return None, None
    # stdout is the JSON output
    with open(output_path, "w") as f:
        f.write(stdout)
    return output_path, detail_path


def load_jsonl(path):
    """Load a JSONL file, return list of dicts."""
    events = []
    if not path or not os.path.exists(path):
        return events
    with open(path) as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            try:
                events.append(json.loads(line))
            except json.JSONDecodeError:
                continue
    return events


def load_json(path):
    """Load a JSON file."""
    if not path or not os.path.exists(path):
        return None
    try:
        with open(path) as f:
            return json.load(f)
    except json.JSONDecodeError:
        return None


def analyze_detail_log(events):
    """Analyze detail log events for detector metrics."""
    stats = {
        "total_ticks": len(events),
        "should_trade_true": 0,
        "should_trade_false": 0,
        "convergence_blocks": 0,
        "model_stress_high": 0,
        "model_stress_cusum_alarms": 0,
        "spectral_events_detected": 0,
        "avg_stress_score": 0.0,
        "avg_confidence": 0.0,
        "regime_distribution": defaultdict(int),
    }
    stress_scores = []
    confidences = []

    for e in events:
        if e.get("should_trade", False):
            stats["should_trade_true"] += 1
        else:
            stats["should_trade_false"] += 1

        if e.get("convergence_block", False):
            stats["convergence_blocks"] += 1

        ms = e.get("model_stress", {})
        if isinstance(ms, dict):
            score = ms.get("stress_score", 0)
            stress_scores.append(score)
            if score > 0.5:
                stats["model_stress_high"] += 1
            if ms.get("cusum_alarm", False):
                stats["model_stress_cusum_alarms"] += 1

        se = e.get("spectral_event", {})
        if isinstance(se, dict) and se.get("event_detected", False):
            stats["spectral_events_detected"] += 1

        conf = e.get("confidence", 0)
        confidences.append(conf)

        regime = e.get("regime", "Unknown")
        stats["regime_distribution"][regime] += 1

    if stress_scores:
        stats["avg_stress_score"] = sum(stress_scores) / len(stress_scores)
    if confidences:
        stats["avg_confidence"] = sum(confidences) / len(confidences)

    return stats


def analyze_convergence_block_outcomes(events):
    """After convergence_block fires, what happens to price in next N ticks?"""
    price_by_ts = {e["timestamp"]: e["price"] for e in events if "price" in e and "timestamp" in e}
    timestamps = sorted(price_by_ts.keys())
    if not timestamps:
        return None

    block_outcomes = []
    for e in events:
        if not e.get("convergence_block", False):
            continue
        ts = e.get("timestamp")
        price = e.get("price")
        if ts is None or price is None or price < 1e-12:
            continue
        # Find price ~300s later
        target_ts = ts + 300
        idx = bisect.bisect_left(timestamps, target_ts)
        if idx >= len(timestamps):
            continue
        future_price = price_by_ts[timestamps[idx]]
        change_pct = (future_price - price) / price * 100
        block_outcomes.append(change_pct)

    if not block_outcomes:
        return None

    avg = sum(block_outcomes) / len(block_outcomes)
    abs_avg = sum(abs(x) for x in block_outcomes) / len(block_outcomes)
    neg = sum(1 for x in block_outcomes if x < 0)
    return {
        "count": len(block_outcomes),
        "avg_change_pct": round(avg, 4),
        "avg_abs_change_pct": round(abs_avg, 4),
        "negative_ratio": round(neg / len(block_outcomes), 3) if block_outcomes else 0,
    }


def extract_replay_metrics(output_json):
    """Extract key metrics from replay JSON output."""
    if not output_json:
        return {}
    # The output might be a JSON object or just text; handle both
    if isinstance(output_json, dict):
        return output_json
    return {}


def compare_runs(scenario_name, baseline_detail, experimental_detail, baseline_output, experimental_output):
    """Compare two runs and print results."""
    b_stats = analyze_detail_log(baseline_detail)
    e_stats = analyze_detail_log(experimental_detail)

    print(f"\n{'=' * 70}")
    print(f"  SCENARIO: {scenario_name}")
    print(f"{'=' * 70}")

    # Detector firing summary
    print(f"\n  {'Metric':<35} {'Baseline':>12} {'Experimental':>12}")
    print(f"  {'-' * 59}")
    print(f"  {'Total ticks':<35} {b_stats['total_ticks']:>12} {e_stats['total_ticks']:>12}")
    print(f"  {'should_trade = true':<35} {b_stats['should_trade_true']:>12} {e_stats['should_trade_true']:>12}")
    print(f"  {'should_trade = false':<35} {b_stats['should_trade_false']:>12} {e_stats['should_trade_false']:>12}")
    print(f"  {'Convergence blocks':<35} {b_stats['convergence_blocks']:>12} {e_stats['convergence_blocks']:>12}")
    print(f"  {'Model stress high (>0.5)':<35} {b_stats['model_stress_high']:>12} {e_stats['model_stress_high']:>12}")
    print(f"  {'CUSUM alarms':<35} {b_stats['model_stress_cusum_alarms']:>12} {e_stats['model_stress_cusum_alarms']:>12}")
    print(f"  {'Spectral events detected':<35} {b_stats['spectral_events_detected']:>12} {e_stats['spectral_events_detected']:>12}")
    print(f"  {'Avg stress score':<35} {b_stats['avg_stress_score']:>12.4f} {e_stats['avg_stress_score']:>12.4f}")
    print(f"  {'Avg confidence':<35} {b_stats['avg_confidence']:>12.4f} {e_stats['avg_confidence']:>12.4f}")

    # Regime distribution
    all_regimes = set(b_stats["regime_distribution"].keys()) | set(e_stats["regime_distribution"].keys())
    if all_regimes:
        print(f"\n  Regime distribution:")
        for regime in sorted(all_regimes):
            b_count = b_stats["regime_distribution"].get(regime, 0)
            e_count = e_stats["regime_distribution"].get(regime, 0)
            print(f"    {regime:<20} {b_count:>8} {e_count:>8}")

    # Convergence block outcome analysis (experimental only — baseline has no detectors)
    block_outcomes = analyze_convergence_block_outcomes(experimental_detail)
    if block_outcomes:
        print(f"\n  Convergence block outcomes (experimental, 300s lookahead):")
        print(f"    Blocks with future data: {block_outcomes['count']}")
        print(f"    Avg price change after block: {block_outcomes['avg_change_pct']:+.4f}%")
        print(f"    Avg |price change|: {block_outcomes['avg_abs_change_pct']:.4f}%")
        print(f"    Fraction negative: {block_outcomes['negative_ratio']:.1%}")
        if block_outcomes["negative_ratio"] > 0.5:
            print(f"    -> Blocks tend to precede DROPS (detector is useful)")
        else:
            print(f"    -> Blocks do NOT reliably precede drops (detector may need tuning)")

    # Compare replay output (if available)
    b_output = load_json(baseline_output)
    e_output = load_json(experimental_output)
    if b_output and e_output:
        print(f"\n  Replay output comparison:")
        for key in ["total_trades", "win_rate", "total_pnl_bps", "sharpe"]:
            bv = b_output.get(key, "N/A")
            ev = e_output.get(key, "N/A")
            print(f"    {key:<30} {str(bv):>12} {str(ev):>12}")

    return {
        "scenario": scenario_name,
        "baseline": b_stats,
        "experimental": e_stats,
        "block_outcomes": block_outcomes,
        "baseline_output": b_output,
        "experimental_output": e_output,
    }


def main():
    parser = argparse.ArgumentParser(description="A/B comparison: detectors enabled vs disabled")
    parser.add_argument("--scenarios", type=str, default="crash,manipulation,realistic",
                        help="Comma-separated list of scenarios to generate and test")
    parser.add_argument("--replay", type=str, default=None,
                        help="Path to real data JSONL for replay (skips scenario generation)")
    parser.add_argument("--steps", type=int, default=240,
                        help="Number of steps for scenario generation")
    parser.add_argument("--output", type=str, default="/tmp/detector-comparison.json",
                        help="Path to save raw comparison JSON")
    args = parser.parse_args()

    # Verify strategy files exist
    if not BASELINE_TOML.exists():
        print(f"ERROR: Baseline TOML not found: {BASELINE_TOML}", file=sys.stderr)
        sys.exit(1)
    if not EXPERIMENTAL_TOML.exists():
        print(f"ERROR: Experimental TOML not found: {EXPERIMENTAL_TOML}", file=sys.stderr)
        sys.exit(1)

    print("=" * 70)
    print("  DETECTOR VALIDATION: A/B COMPARISON")
    print("  Baseline: detectors disabled")
    print("  Experimental: model stress + spectral event detectors enabled")
    print("=" * 70)

    results = []

    if args.replay:
        # Run on real data
        print(f"\nUsing real data: {args.replay}")
        if not os.path.exists(args.replay):
            print(f"ERROR: Replay file not found: {args.replay}", file=sys.stderr)
            sys.exit(1)

        print("\n  Running baseline replay...")
        b_output, b_detail = run_replay(args.replay, BASELINE_TOML, "real-baseline")
        print("  Running experimental replay...")
        e_output, e_detail = run_replay(args.replay, EXPERIMENTAL_TOML, "real-experimental")

        b_events = load_jsonl(b_detail)
        e_events = load_jsonl(e_detail)
        print(f"  Baseline detail events: {len(b_events)}")
        print(f"  Experimental detail events: {len(e_events)}")
        if not b_events:
            print("  [WARN] No detail events for baseline — check --detail-log support", file=sys.stderr)
        if not e_events:
            print("  [WARN] No detail events for experimental — check --detail-log support", file=sys.stderr)

        result = compare_runs("real-data", b_events, e_events, b_output, e_output)
        results.append(result)
    else:
        # Run on synthetic scenarios
        scenarios = [s.strip() for s in args.scenarios.split(",")]
        for scenario in scenarios:
            print(f"\n--- Scenario: {scenario} ---")

            # Generate scenario
            print("  Generating scenario data...")
            scenario_path = generate_scenario(scenario, args.steps)
            if not scenario_path:
                continue

            # Run baseline
            print("  Running baseline replay...")
            b_output, b_detail = run_replay(scenario_path, BASELINE_TOML, f"{scenario}-baseline")

            # Run experimental
            print("  Running experimental replay...")
            e_output, e_detail = run_replay(scenario_path, EXPERIMENTAL_TOML, f"{scenario}-experimental")

            # Load and compare
            b_events = load_jsonl(b_detail)
            e_events = load_jsonl(e_detail)
            print(f"  Baseline detail events: {len(b_events)}")
            print(f"  Experimental detail events: {len(e_events)}")
            if not b_events:
                print(f"  [WARN] No detail events for {scenario} baseline", file=sys.stderr)
            if not e_events:
                print(f"  [WARN] No detail events for {scenario} experimental", file=sys.stderr)

            result = compare_runs(scenario, b_events, e_events, b_output, e_output)
            results.append(result)

    # Summary
    print(f"\n{'=' * 70}")
    print(f"  SUMMARY")
    print(f"{'=' * 70}")
    for r in results:
        scenario = r["scenario"]
        b = r["baseline"]
        e = r["experimental"]
        block_delta = e["convergence_blocks"] - b["convergence_blocks"]
        trade_delta = e["should_trade_true"] - b["should_trade_true"]
        print(f"\n  {scenario}:")
        print(f"    Trade signal delta: {trade_delta:+d} (experimental - baseline)")
        print(f"    Convergence block delta: {block_delta:+d}")
        if e["spectral_events_detected"] > 0 or e["model_stress_high"] > 0:
            print(f"    Detectors active: stress_high={e['model_stress_high']}, spectral={e['spectral_events_detected']}")
        else:
            print(f"    Detectors: INACTIVE (no stress/spectral events detected)")

    # Save raw JSON
    serializable = []
    for r in results:
        sr = dict(r)
        sr["baseline"]["regime_distribution"] = dict(sr["baseline"]["regime_distribution"])
        sr["experimental"]["regime_distribution"] = dict(sr["experimental"]["regime_distribution"])
        serializable.append(sr)
    with open(args.output, "w") as f:
        json.dump(serializable, f, indent=2, default=str)
    print(f"\nRaw results saved to: {args.output}")


if __name__ == "__main__":
    main()
