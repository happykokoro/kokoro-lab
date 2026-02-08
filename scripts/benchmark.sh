#!/bin/bash
set -euo pipefail

echo "=== Signal Engine Benchmarks ==="

cd signal-engine

# Build first to separate compilation from benchmark timing
echo "Building..."
cargo build --release 2>&1 | tail -1

# Run benchmarks
echo ""
echo "Running criterion benchmarks..."
cargo bench 2>&1

echo ""
echo "=== Benchmarks complete ==="
