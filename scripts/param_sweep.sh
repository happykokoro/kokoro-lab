#!/usr/bin/env bash
set -euo pipefail

# ══════════════════════════════════════════════════════════════════
#  Parameter Sweep — H-infinity filter grid search
# ══════════════════════════════════════════════════════════════════
#
# Loops over a parameter grid (warmup_ticks × num_particles × gamma ×
# measurement_var) and runs lab replay for each combination.
# Results are collected to data/param-sweep-results.json.
#
# Usage:
#   ./scripts/param_sweep.sh [replay-file]
#
#   replay-file  JSONL replay file to run through the pipeline.
#                Defaults to data/lab-events.jsonl.
#                Generate one with:
#                  cargo run -p lab -- --generate crash --steps 200 > data/sweep-input.jsonl
#
# Parameter override mechanism:
#   The lab reads STRATEGY_PATH for the strategy TOML. Filter parameters
#   (gamma, measurement_noise, warmup min_observations) live inside the
#   strategy TOML under [[factors]] params blocks. There is currently NO
#   env-var override for these fields (they are compile-time defaults in
#   signal-core/src/filters/hinf_filter.rs and warmup.rs).
#
#   WORKAROUND used here: generate a temporary TOML per combination by
#   writing a strategy file with the desired [factors] params inline,
#   then point STRATEGY_PATH at that temp file.
#
#   Placeholder env var names (for future env-override support):
#     WARMUP_TICKS       → warmup.min_observations
#     NUM_PARTICLES      → (particle filter, currently unused in H-inf path)
#     GAMMA              → hinf_filter gamma (robustness bound)
#     MEASUREMENT_VAR    → hinf_filter measurement_noise
#
# Output:
#   data/param-sweep-results.json  — JSON array of run results
#
# Notes:
#   - Uses --output-json flag (available in lab CLI).
#   - Each run appends one JSON object to the results array.
#   - Set SWEEP_STEPS to change the replay tick count.
#   - Set SWEEP_STRATEGY_BASE to use a different base strategy template.

BOLD='\033[1m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
CYAN='\033[0;36m'
NC='\033[0m'

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DATA_DIR="$PROJECT_ROOT/data"
SWEEP_DIR="$DATA_DIR/param-sweep-tmp"
RESULTS_FILE="$DATA_DIR/param-sweep-results.json"
LOG_DIR="$PROJECT_ROOT/logs"

REPLAY_FILE="${1:-$DATA_DIR/lab-events.jsonl}"
SWEEP_STEPS="${SWEEP_STEPS:-200}"
SWEEP_STRATEGY_BASE="${SWEEP_STRATEGY_BASE:-strategies/live-validation/multi-token.toml}"

mkdir -p "$DATA_DIR" "$SWEEP_DIR" "$LOG_DIR"

# ── Parameter grid ──────────────────────────────────────────────
#
# warmup_ticks   = warmup.min_observations (how many ticks before the
#                  filter is considered converged)
# num_particles  = placeholder — the H-inf path does not use a particle
#                  filter; this is included for forward-compatibility
#                  with the UKF/particle factor variants
# gamma          = H-inf robustness bound (lower = more robust, slower)
# measurement_var = measurement_noise in HInfConfig (observation noise)

WARMUP_TICKS=(50 100 200)
NUM_PARTICLES=(100 500)       # placeholder — see note above
GAMMA=(0.01 0.1)
MEASUREMENT_VAR=(0.01 0.1)

# ── Pre-flight ──────────────────────────────────────────────────

echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo -e "${BOLD}  Kokoro Alpha Lab — Parameter Sweep${NC}"
echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo ""

if [ ! -f "$REPLAY_FILE" ]; then
    echo -e "${YELLOW}Replay file not found: $REPLAY_FILE${NC}"
    echo -e "Generating synthetic crash scenario (${SWEEP_STEPS} steps)..."
    cargo run -p lab --manifest-path "$PROJECT_ROOT/Cargo.toml" \
        -- --generate crash --steps "$SWEEP_STEPS" \
        > "$DATA_DIR/sweep-input.jsonl" 2>/dev/null
    REPLAY_FILE="$DATA_DIR/sweep-input.jsonl"
    echo -e "${GREEN}Generated: $REPLAY_FILE${NC}"
fi

echo -e "Replay file: ${CYAN}$REPLAY_FILE${NC}"
echo -e "Results:     ${CYAN}$RESULTS_FILE${NC}"
echo ""

# ── Build once ──────────────────────────────────────────────────

echo -e "${BOLD}Building lab (debug)...${NC}"
if ! cargo build -p lab --manifest-path "$PROJECT_ROOT/Cargo.toml" 2>"$LOG_DIR/build-sweep.log"; then
    echo -e "  ${RED}[FAIL]${NC} Build failed. See $LOG_DIR/build-sweep.log"
    exit 1
fi
echo -e "  ${GREEN}[OK]${NC} Build succeeded"
echo ""

# ── Count total combinations ────────────────────────────────────

TOTAL=$(( ${#WARMUP_TICKS[@]} * ${#NUM_PARTICLES[@]} * ${#GAMMA[@]} * ${#MEASUREMENT_VAR[@]} ))
echo -e "Grid size: ${CYAN}${TOTAL} combinations${NC}"
echo ""

# ── Sweep ───────────────────────────────────────────────────────

# Start results JSON array
echo "[" > "$RESULTS_FILE"
FIRST_RESULT=true
RUN=0

for wt in "${WARMUP_TICKS[@]}"; do
for np in "${NUM_PARTICLES[@]}"; do
for g in "${GAMMA[@]}"; do
for mv in "${MEASUREMENT_VAR[@]}"; do
    RUN=$((RUN + 1))
    LABEL="wt${wt}_np${np}_g${g}_mv${mv}"
    TEMP_TOML="$SWEEP_DIR/strategy_${LABEL}.toml"

    echo -e "  [${RUN}/${TOTAL}] warmup_ticks=${wt} num_particles=${np} gamma=${g} measurement_var=${mv}"

    # ── Generate per-combination TOML ──────────────────────────
    # Injects params into the enhanced-filters factor block.
    # Other factors use default H-inf params (they ignore these
    # per-token param overrides).
    #
    # NOTE: If the strategy loader adds env-var override support in
    # future, replace this TOML generation with:
    #   WARMUP_TICKS=$wt NUM_PARTICLES=$np GAMMA=$g MEASUREMENT_VAR=$mv
    # and remove this block.
    cat > "$TEMP_TOML" << TOML_EOF
# Auto-generated by param_sweep.sh — do not edit
# Run: $LABEL

[metadata]
name = "sweep-${LABEL}"
description = "Param sweep: warmup_ticks=${wt} num_particles=${np} gamma=${g} measurement_var=${mv}"

[[factors]]
name = "swap-momentum"
enabled = true
scope = ["SOL/*"]
role = "primary"
weight = 1.0
ttl_seconds = 120
circuit_breaker_consecutive_losses = 4
risk_budget_pct = 70

[[factors]]
name = "price-trend"
enabled = true
scope = ["SOL/*"]
role = "confirmation"
weight = 0.5
ttl_seconds = 120

[[factors]]
name = "order-flow"
enabled = true
scope = ["SOL/*"]
role = "confirmation"
weight = 0.6
ttl_seconds = 90

[[factors]]
name = "enhanced-filters"
enabled = true
scope = []
role = "confirmation"
weight = 0.8
ttl_seconds = 120
[factors.params]
gamma = ${g}
measurement_noise = ${mv}
[factors.params.warmup]
min_observations = ${wt}
covariance_threshold = 1.0

[[factors]]
name = "depth-quality"
enabled = false
scope = []
role = "filter"
weight = 1.0
ttl_seconds = 60

[composition]
require_primary = true
amplification_cap = 1.2
correlation_warning_threshold = 0.65

[risk]
max_position_sol = 1.0
max_open_positions = 4
stop_loss_pct = -12.0
take_profit_pct = 40.0
TOML_EOF

    # ── Run replay ─────────────────────────────────────────────
    RUN_LOG="$LOG_DIR/sweep-${LABEL}.log"
    RUN_OUTPUT=""

    if RUN_OUTPUT="$(
        STRATEGY_PATH="$TEMP_TOML" \
            cargo run -p lab --manifest-path "$PROJECT_ROOT/Cargo.toml" \
            -- --replay "$REPLAY_FILE" --output-json \
            2>"$RUN_LOG"
    )"; then
        # Wrap output with sweep metadata
        RESULT_JSON="$(echo "$RUN_OUTPUT" | python3 -c "
import sys, json
data = json.load(sys.stdin)
if isinstance(data, list):
    data = data[0] if data else {}
data['_sweep'] = {
    'warmup_ticks': $wt,
    'num_particles': $np,
    'gamma': $g,
    'measurement_var': $mv,
    'label': '$LABEL'
}
print(json.dumps(data))
" 2>/dev/null || echo '{"_sweep":{"label":"'"$LABEL"'","warmup_ticks":'"$wt"',"num_particles":'"$np"',"gamma":'"$g"',"measurement_var":'"$mv"'},"error":"json_parse_failed"}')"

        if [ "$FIRST_RESULT" = true ]; then
            FIRST_RESULT=false
        else
            echo "," >> "$RESULTS_FILE"
        fi
        echo "$RESULT_JSON" >> "$RESULTS_FILE"
        echo -e "    ${GREEN}[OK]${NC}"
    else
        echo -e "    ${YELLOW}[WARN]${NC} Run failed — check $RUN_LOG"
        FAIL_JSON='{"_sweep":{"label":"'"$LABEL"'","warmup_ticks":'"$wt"',"num_particles":'"$np"',"gamma":'"$g"',"measurement_var":'"$mv"'},"error":"run_failed"}'
        if [ "$FIRST_RESULT" = true ]; then
            FIRST_RESULT=false
        else
            echo "," >> "$RESULTS_FILE"
        fi
        echo "$FAIL_JSON" >> "$RESULTS_FILE"
    fi

done
done
done
done

echo "]" >> "$RESULTS_FILE"

# ── Cleanup temp TOMLs ──────────────────────────────────────────
rm -rf "$SWEEP_DIR"

# ── Summary ─────────────────────────────────────────────────────

echo ""
echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo -e "${BOLD}  Sweep complete${NC}"
echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo ""
echo -e "Results written to: ${CYAN}$RESULTS_FILE${NC}"
echo -e "Runs: ${GREEN}$RUN${NC} total"
echo ""

# Quick summary: sort by total_pnl if present
if command -v python3 &>/dev/null && [ -s "$RESULTS_FILE" ]; then
    python3 - "$RESULTS_FILE" << 'PYEOF'
import json, sys

with open(sys.argv[1]) as f:
    results = json.load(f)

# Extract sortable rows
rows = []
for r in results:
    sw = r.get("_sweep", {})
    pnl = r.get("total_pnl_sol", r.get("pnl", r.get("total_pnl", None)))
    trades = r.get("total_trades", r.get("num_trades", "-"))
    win_rate = r.get("win_rate", "-")
    err = r.get("error")
    rows.append((pnl if pnl is not None else float("-inf"), sw.get("label", "?"), pnl, trades, win_rate, err))

rows.sort(reverse=True)

print(f"{'Label':<40} {'PnL (SOL)':>10} {'Trades':>8} {'WinRate':>8}")
print("-" * 70)
for _, label, pnl, trades, wr, err in rows:
    pnl_str = f"{pnl:.4f}" if pnl is not None else "N/A"
    wr_str = f"{wr:.2f}" if isinstance(wr, float) else str(wr)
    err_str = f"  [ERR: {err}]" if err else ""
    print(f"{label:<40} {pnl_str:>10} {str(trades):>8} {wr_str:>8}{err_str}")
PYEOF
fi
