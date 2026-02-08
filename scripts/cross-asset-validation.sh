#!/usr/bin/env bash
# Cross-asset validation: run the Lab replay pipeline at 3 price scales and
# check that output contains no NaN or Inf values.
#
# Price scales tested:
#   0.001   — microcap (e.g. BONK)
#   1.0     — mid-cap  (e.g. JUP)
#   50000   — BTC-scale
#
# Usage:
#   scripts/cross-asset-validation.sh [scenario] [steps]
#
# Defaults: scenario=ramp, steps=60
#
# Requires:
#   - cargo build --workspace has been run
#   - STRATEGY_PATH env var set (or default strategy file present)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

SCENARIO="${1:-ramp}"
STEPS="${2:-60}"
LAB_BIN="${REPO_ROOT}/target/debug/lab"
TMPDIR_BASE="${TMPDIR:-/tmp}/cross-asset-validation-$$"

mkdir -p "${TMPDIR_BASE}"

trap 'rm -rf "${TMPDIR_BASE}"' EXIT

# Price scales: label -> base_price
declare -A SCALES
SCALES["microcap_0.001"]="0.001"
SCALES["midcap_1.0"]="1.0"
SCALES["btc_50000"]="50000"

# Ordered list (bash associative arrays are unordered)
SCALE_ORDER=("microcap_0.001" "midcap_1.0" "btc_50000")

PASS=0
FAIL=0

if [[ ! -x "${LAB_BIN}" ]]; then
    echo "ERROR: Lab binary not found at ${LAB_BIN}"
    echo "       Run 'cargo build --workspace' first."
    exit 1
fi

echo "Cross-asset validation — scenario=${SCENARIO} steps=${STEPS}"
echo "=========================================================="

for label in "${SCALE_ORDER[@]}"; do
    price="${SCALES[$label]}"
    jsonl_file="${TMPDIR_BASE}/${label}.jsonl"
    result_file="${TMPDIR_BASE}/${label}.result.json"

    printf "  [%-20s]  base_price=%-10s  " "${label}" "${price}"

    # Step 1: Generate scenario JSONL at this price scale
    if ! "${LAB_BIN}" \
            --generate "${SCENARIO}" \
            --steps "${STEPS}" \
            --base-price "${price}" \
            --token-mint "VALIDxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx" \
            > "${jsonl_file}" 2>/dev/null; then
        echo "FAIL (scenario generation error)"
        FAIL=$((FAIL + 1))
        continue
    fi

    # Step 2: Run replay and capture JSON output
    if ! "${LAB_BIN}" \
            --replay "${jsonl_file}" \
            --output-json \
            > "${result_file}" 2>/dev/null; then
        echo "FAIL (replay error)"
        FAIL=$((FAIL + 1))
        continue
    fi

    # Step 3: Check for NaN or Inf in JSON output
    if grep -qiE '\b(NaN|Infinity|-Infinity|Inf)\b' "${result_file}" 2>/dev/null; then
        echo "FAIL (NaN/Inf detected in output)"
        FAIL=$((FAIL + 1))

        # Report which fields contain NaN/Inf
        echo ""
        echo "    Offending values:"
        grep -oiE '"[^"]+"\s*:\s*(NaN|Infinity|-Infinity|Inf)' "${result_file}" \
            | head -5 \
            | while IFS= read -r line; do
                echo "      ${line}"
            done
        continue
    fi

    # Step 4: Verify output is non-empty JSON
    if [[ ! -s "${result_file}" ]]; then
        echo "FAIL (empty output)"
        FAIL=$((FAIL + 1))
        continue
    fi

    if ! python3 -c "import json,sys; json.load(open('${result_file}'))" 2>/dev/null; then
        echo "FAIL (invalid JSON output)"
        FAIL=$((FAIL + 1))
        continue
    fi

    echo "PASS"
    PASS=$((PASS + 1))
done

echo ""
echo "Results: ${PASS} passed, ${FAIL} failed"

if [[ ${FAIL} -gt 0 ]]; then
    exit 1
fi
exit 0
