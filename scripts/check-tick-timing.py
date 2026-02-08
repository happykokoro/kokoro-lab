#!/usr/bin/env python3
"""Check actual tick timing from replay JSONL and verify avg_tick_secs convergence."""

import json
import sys

path = sys.argv[1]
timestamps = []
with open(path) as f:
    for line in f:
        e = json.loads(line.strip())
        if e.get("event_type") == "price":
            timestamps.append(e["timestamp"])

dts = [timestamps[i+1] - timestamps[i] for i in range(len(timestamps)-1)]
print(f"File: {path}")
print(f"Total ticks: {len(timestamps)}")
print(f"Actual dt: min={min(dts)}, max={max(dts)}, mean={sum(dts)/len(dts):.1f}")

# Simulate the EMA convergence
avg = 1.0
convergence = []
for i, dt in enumerate(dts):
    avg = 0.1 * dt + 0.9 * avg
    if i < 10 or i % 50 == 0:
        convergence.append((i+1, avg))

print(f"\navg_tick_secs EMA convergence (starts at 1.0):")
for tick, val in convergence:
    print(f"  tick {tick:>5}: avg_tick_secs = {val:.2f}")

# What velocity means at different convergence points
print(f"\nVelocity unit impact:")
true_dt = sum(dts) / len(dts)
print(f"  True dt = {true_dt:.1f}s")
print(f"  At tick 1: avg_tick_secs={convergence[0][1]:.1f} → velocity {true_dt/convergence[0][1]:.1f}x too fast")
print(f"  At tick 50: avg_tick_secs={convergence[-1][1]:.1f} → velocity {true_dt/convergence[-1][1]:.1f}x")
