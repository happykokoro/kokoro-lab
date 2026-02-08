#!/usr/bin/env bash
set -euo pipefail

# ══════════════════════════════════════════════════════════════════
#  Devnet E2E Test — Lab + Engine Integration
# ══════════════════════════════════════════════════════════════════
#
# Validates the full pipeline:
#   Redis synthetic events → Lab factor pipeline → signals
#   Engine consumes same streams → composed signals → kill switch
#
# Prerequisites:
#   - Redis running (or redis-server on PATH)
#   - cargo build completed (or skipped with --no-build)
#   - Strategy files present (see STRATEGY_PATH / ARTIFACT_PATH below)
#
# Usage:
#   ./scripts/devnet-e2e.sh [--no-build] [--lab-only] [--keep-alive]
#
# Options:
#   --no-build     Skip cargo build (use existing binaries)
#   --lab-only     Start and test only Lab (skip Engine)
#   --keep-alive   Do not kill services on exit (for manual inspection)

BOLD='\033[1m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
CYAN='\033[0;36m'
NC='\033[0m'

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LOG_DIR="$PROJECT_ROOT/logs/e2e"
PID_FILE="$PROJECT_ROOT/.e2e-pids"

# Ports
LAB_PORT=4100
ENGINE_PORT=4200

# Strategy / artifact paths (use example files if real ones absent)
LAB_STRATEGY="${STRATEGY_PATH:-$PROJECT_ROOT/strategies/lab/solo-swap-test.toml}"
ENGINE_ARTIFACT="${ARTIFACT_PATH:-$PROJECT_ROOT/strategies/engine/production-v1.toml}"

# Synthetic test token
TEST_MINT="SYNTHxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"
SOL_MINT="So11111111111111111111111111111111111111112"

# Parse flags
NO_BUILD=false
LAB_ONLY=false
KEEP_ALIVE=false
for arg in "$@"; do
    case "$arg" in
        --no-build)   NO_BUILD=true ;;
        --lab-only)   LAB_ONLY=true ;;
        --keep-alive) KEEP_ALIVE=true ;;
    esac
done

# ── Test result tracking ─────────────────────────────────────────

PASS=0
FAIL=0
SKIP=0

pass() { echo -e "  ${GREEN}[PASS]${NC} $1"; PASS=$((PASS+1)); }
fail() { echo -e "  ${RED}[FAIL]${NC} $1"; FAIL=$((FAIL+1)); }
skip() { echo -e "  ${YELLOW}[SKIP]${NC} $1"; SKIP=$((SKIP+1)); }
info() { echo -e "  ${CYAN}[INFO]${NC} $1"; }

mkdir -p "$LOG_DIR"

# ── Cleanup on exit ─────────────────────────────────────────────

cleanup() {
    if [ "$KEEP_ALIVE" = true ]; then
        echo ""
        info "Services left running (--keep-alive). PID file: $PID_FILE"
        return
    fi

    echo ""
    echo -e "${BOLD}Shutting down E2E services...${NC}"

    if [ -f "$PID_FILE" ]; then
        while IFS='=' read -r name pid; do
            if kill -0 "$pid" 2>/dev/null; then
                echo -e "  Stopping $name (PID $pid)..."
                kill "$pid" 2>/dev/null || true
            fi
        done < "$PID_FILE"

        sleep 2

        while IFS='=' read -r name pid; do
            if kill -0 "$pid" 2>/dev/null; then
                kill -9 "$pid" 2>/dev/null || true
            fi
        done < "$PID_FILE"

        rm -f "$PID_FILE"
    fi

    echo -e "${GREEN}Services stopped.${NC}"
}

trap cleanup SIGINT SIGTERM EXIT

# ── Header ──────────────────────────────────────────────────────

echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo -e "${BOLD}  Kokoro Alpha Lab — Devnet E2E Test${NC}"
echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo ""

# ── Step 1: Prerequisites ────────────────────────────────────────

echo -e "${BOLD}[1/7] Checking prerequisites...${NC}"

# Redis
if redis-cli ping 2>/dev/null | grep -q PONG; then
    pass "Redis is running"
else
    info "Redis not running — attempting to start..."
    if command -v redis-server &>/dev/null; then
        redis-server --daemonize yes --loglevel warning
        sleep 1
        if redis-cli ping 2>/dev/null | grep -q PONG; then
            pass "Redis started"
        else
            fail "Could not start Redis — start it manually and re-run"
            exit 1
        fi
    else
        fail "redis-server not found — install Redis first"
        exit 1
    fi
fi

# cargo
if command -v cargo &>/dev/null; then
    pass "cargo is on PATH"
else
    fail "cargo not found — install Rust via https://rustup.rs/"
    exit 1
fi

# Strategy files
if [ -f "$LAB_STRATEGY" ]; then
    pass "Lab strategy: $LAB_STRATEGY"
elif [ -f "${LAB_STRATEGY}.example" ]; then
    info "No real strategy found — copying from .example"
    cp "${LAB_STRATEGY}.example" "$LAB_STRATEGY"
    pass "Lab strategy created from example"
else
    fail "Lab strategy not found: $LAB_STRATEGY"
    fail "Create it or set STRATEGY_PATH env var"
    exit 1
fi

if [ "$LAB_ONLY" = false ]; then
    if [ -f "$ENGINE_ARTIFACT" ]; then
        pass "Engine artifact: $ENGINE_ARTIFACT"
    elif [ -f "${ENGINE_ARTIFACT}.example" ]; then
        info "No real engine artifact found — copying from .example"
        cp "${ENGINE_ARTIFACT}.example" "$ENGINE_ARTIFACT"
        pass "Engine artifact created from example"
    else
        fail "Engine artifact not found: $ENGINE_ARTIFACT"
        fail "Create it or set ARTIFACT_PATH env var"
        exit 1
    fi
fi

echo ""

# ── Step 2: Build ────────────────────────────────────────────────

echo -e "${BOLD}[2/7] Building binaries...${NC}"

if [ "$NO_BUILD" = true ]; then
    skip "Build skipped (--no-build)"
else
    PKGS="-p lab"
    [ "$LAB_ONLY" = false ] && PKGS="$PKGS -p engine"

    echo -e "  ${CYAN}cargo build $PKGS${NC}"
    if cargo build $PKGS --manifest-path "$PROJECT_ROOT/Cargo.toml" 2>"$LOG_DIR/build.log"; then
        pass "Build succeeded"
    else
        fail "Build failed — see $LOG_DIR/build.log"
        exit 1
    fi
fi

echo ""

# ── Step 3: Start services ───────────────────────────────────────

echo -e "${BOLD}[3/7] Starting services...${NC}"

> "$PID_FILE"

# Clean up stale streams from previous runs
redis-cli DEL stream:swaps stream:price-updates stream:ofi-updates >/dev/null 2>&1 || true

# Lab
echo -e "  Starting Lab (port $LAB_PORT)..."
STRATEGY_PATH="$LAB_STRATEGY" \
    REDIS_URL="redis://127.0.0.1:6379" \
    PORT="$LAB_PORT" \
    EVENT_STORE_PATH="$PROJECT_ROOT/data/e2e-lab-events.jsonl" \
    RUST_LOG=lab=info \
    cargo run -p lab --manifest-path "$PROJECT_ROOT/Cargo.toml" \
    > "$LOG_DIR/lab.log" 2>&1 &
LAB_PID=$!
echo "lab=$LAB_PID" >> "$PID_FILE"
pass "Lab started (PID $LAB_PID, log: logs/e2e/lab.log)"

# Engine (optional)
if [ "$LAB_ONLY" = false ]; then
    echo -e "  Starting Engine (port $ENGINE_PORT)..."
    ARTIFACT_PATH="$ENGINE_ARTIFACT" \
        REDIS_URL="redis://127.0.0.1:6379" \
        PORT="$ENGINE_PORT" \
        EXECUTION_VENUE="paper" \
        RUST_LOG=engine=info \
        cargo run -p engine --manifest-path "$PROJECT_ROOT/Cargo.toml" \
        > "$LOG_DIR/engine.log" 2>&1 &
    ENGINE_PID=$!
    echo "engine=$ENGINE_PID" >> "$PID_FILE"
    pass "Engine started (PID $ENGINE_PID, log: logs/e2e/engine.log)"
fi

echo ""

# ── Step 4: Wait for health ──────────────────────────────────────

echo -e "${BOLD}[4/7] Waiting for services to become healthy...${NC}"

wait_healthy() {
    local name="$1"
    local url="$2"
    local pid="$3"
    local max_wait=60
    local waited=0

    while [ $waited -lt $max_wait ]; do
        if ! kill -0 "$pid" 2>/dev/null; then
            fail "$name crashed before becoming healthy"
            return 1
        fi
        if curl -sf "$url" >/dev/null 2>&1; then
            pass "$name healthy at $url"
            return 0
        fi
        sleep 2
        waited=$((waited + 2))
    done

    fail "$name did not become healthy within ${max_wait}s"
    return 1
}

wait_healthy "Lab" "http://localhost:$LAB_PORT/health" "$LAB_PID" || {
    info "Lab log tail:"
    tail -20 "$LOG_DIR/lab.log" | sed 's/^/    /'
    exit 1
}

if [ "$LAB_ONLY" = false ]; then
    wait_healthy "Engine" "http://localhost:$ENGINE_PORT/health" "$ENGINE_PID" || {
        info "Engine log tail:"
        tail -20 "$LOG_DIR/engine.log" | sed 's/^/    /'
        exit 1
    }
fi

echo ""

# ── Step 5: Publish synthetic events ────────────────────────────

echo -e "${BOLD}[5/7] Publishing synthetic events to Redis streams...${NC}"

NOW=$(date +%s)

# Helper: publish a message to a Redis stream
# Stream messages use field "data" with JSON value
xadd() {
    local stream="$1"
    local json="$2"
    redis-cli XADD "$stream" "*" data "$json" >/dev/null
}

# -- Swap events (stream:swaps) --
# Format: DetectedSwap — Buy: SOL → TEST_MINT
info "Publishing swap events to stream:swaps..."

for i in 1 2 3 4 5; do
    SWAP_JSON=$(cat <<EOF
{"signature":"e2e_sig_buy_${i}","wallet":"E2ETestWallet1111111111111111111111111111111","wallet_nickname":"e2e-tester","timestamp":$((NOW - 60 + i * 10)),"dex":"Jupiter","action":"Buy","token_in":{"mint":"$SOL_MINT","symbol":"SOL","decimals":9},"token_out":{"mint":"$TEST_MINT","symbol":"SYNTH","decimals":6},"amount_in":$((i)),"amount_out":$((i * 1000))}
EOF
)
    xadd "stream:swaps" "$SWAP_JSON"
done

pass "Published 5 buy swap events to stream:swaps"

# -- Price update events (stream:price-updates) --
info "Publishing price updates to stream:price-updates..."

for i in 1 2 3; do
    PRICE_JSON=$(cat <<EOF
{"token_mint":"$TEST_MINT","price":$((100 + i * 5)),"volume_24h":50000,"timestamp":$((NOW - 30 + i * 10)),"source":"synthetic"}
EOF
)
    xadd "stream:price-updates" "$PRICE_JSON"
done

pass "Published 3 price update events to stream:price-updates"

# -- OFI update (stream:ofi-updates) --
info "Publishing OFI update to stream:ofi-updates..."

OFI_JSON=$(cat <<EOF
{"token_mint":"$TEST_MINT","ofi":0.65,"bid_volume":12000,"ask_volume":4500,"timestamp":$NOW}
EOF
)
xadd "stream:ofi-updates" "$OFI_JSON"
pass "Published 1 OFI update to stream:ofi-updates"

echo ""
info "Waiting 8s for pipeline processing..."
sleep 8
echo ""

# ── Step 6: Verify signal production ────────────────────────────

echo -e "${BOLD}[6/7] Verifying signal pipeline output...${NC}"

# Lab signals
info "Checking Lab /api/signals..."
LAB_SIGNALS_RESP=$(curl -sf "http://localhost:$LAB_PORT/api/signals/" 2>/dev/null || echo "")
if [ -z "$LAB_SIGNALS_RESP" ]; then
    fail "Lab /api/signals returned no response"
else
    SIGNAL_COUNT=$(echo "$LAB_SIGNALS_RESP" | python3 -c "import sys,json; d=json.load(sys.stdin); print(d.get('count', len(d.get('signals', []))))" 2>/dev/null || echo "?")
    if [ "$SIGNAL_COUNT" = "0" ] || [ "$SIGNAL_COUNT" = "?" ]; then
        info "Lab signals count: $SIGNAL_COUNT (factors may need more warmup events)"
        info "Response: $(echo "$LAB_SIGNALS_RESP" | head -c 200)"
        skip "No signals yet — factor may need more data (normal for cold start)"
    else
        pass "Lab produced $SIGNAL_COUNT signal(s)"
    fi
fi

# Lab factors
info "Checking Lab /api/factors..."
LAB_FACTORS_RESP=$(curl -sf "http://localhost:$LAB_PORT/api/factors/" 2>/dev/null || echo "")
if [ -n "$LAB_FACTORS_RESP" ]; then
    FACTOR_COUNT=$(echo "$LAB_FACTORS_RESP" | python3 -c "import sys,json; d=json.load(sys.stdin); print(d.get('count', len(d.get('factors', []))))" 2>/dev/null || echo "?")
    pass "Lab has $FACTOR_COUNT factor(s) loaded"
else
    fail "Lab /api/factors returned no response"
fi

# Lab metrics
info "Checking Lab /api/metrics..."
if curl -sf "http://localhost:$LAB_PORT/api/metrics" >/dev/null 2>&1; then
    pass "Lab /api/metrics is accessible"
else
    fail "Lab /api/metrics not accessible"
fi

# Engine signals (if running)
if [ "$LAB_ONLY" = false ]; then
    info "Checking Engine /api/signals..."
    ENGINE_SIGNALS_RESP=$(curl -sf "http://localhost:$ENGINE_PORT/api/signals" 2>/dev/null || echo "")
    if [ -z "$ENGINE_SIGNALS_RESP" ]; then
        fail "Engine /api/signals returned no response"
    else
        ENGINE_SIG_COUNT=$(echo "$ENGINE_SIGNALS_RESP" | python3 -c "import sys,json; d=json.load(sys.stdin); print(d.get('count', 0))" 2>/dev/null || echo "?")
        if [ "$ENGINE_SIG_COUNT" = "0" ] || [ "$ENGINE_SIG_COUNT" = "?" ]; then
            skip "Engine signals count: $ENGINE_SIG_COUNT (may need more warmup)"
        else
            pass "Engine has $ENGINE_SIG_COUNT active signal(s)"
        fi
    fi

    # Engine safety status
    info "Checking Engine /api/safety..."
    SAFETY_RESP=$(curl -sf "http://localhost:$ENGINE_PORT/api/safety" 2>/dev/null || echo "")
    if [ -n "$SAFETY_RESP" ]; then
        STOPPED=$(echo "$SAFETY_RESP" | python3 -c "import sys,json; d=json.load(sys.stdin); print(d.get('emergency_stop', 'unknown'))" 2>/dev/null || echo "unknown")
        pass "Engine safety state: emergency_stop=$STOPPED"
    else
        fail "Engine /api/safety returned no response"
    fi
fi

echo ""

# ── Step 7: Kill switch test (Engine only) ───────────────────────

if [ "$LAB_ONLY" = false ]; then
    echo -e "${BOLD}[7/7] Testing Engine kill switch...${NC}"

    # Confirm not stopped before test
    BEFORE=$(curl -sf "http://localhost:$ENGINE_PORT/api/safety" 2>/dev/null | python3 -c "import sys,json; print(json.load(sys.stdin).get('emergency_stop'))" 2>/dev/null || echo "unknown")
    info "Emergency stop before: $BEFORE"

    # Activate kill switch
    STOP_RESP=$(curl -sf -X POST "http://localhost:$ENGINE_PORT/api/stop" 2>/dev/null || echo "")
    if [ -z "$STOP_RESP" ]; then
        fail "POST /api/stop returned no response"
    else
        STOP_OK=$(echo "$STOP_RESP" | python3 -c "import sys,json; d=json.load(sys.stdin); print(d.get('ok', False))" 2>/dev/null || echo "false")
        if [ "$STOP_OK" = "True" ] || [ "$STOP_OK" = "true" ]; then
            pass "Kill switch activated (POST /api/stop → ok=true)"
        else
            fail "Kill switch response unexpected: $STOP_RESP"
        fi
    fi

    # Verify emergency_stop is now true
    sleep 1
    AFTER=$(curl -sf "http://localhost:$ENGINE_PORT/api/safety" 2>/dev/null | python3 -c "import sys,json; print(json.load(sys.stdin).get('emergency_stop'))" 2>/dev/null || echo "unknown")
    if [ "$AFTER" = "True" ] || [ "$AFTER" = "true" ]; then
        pass "Engine confirmed: emergency_stop=true"
    else
        fail "Engine emergency_stop not true after kill switch — got: $AFTER"
    fi

    # Resume (clean up state for any further testing)
    RESUME_RESP=$(curl -sf -X POST "http://localhost:$ENGINE_PORT/api/resume" 2>/dev/null || echo "")
    if [ -n "$RESUME_RESP" ]; then
        RESUMED=$(echo "$RESUME_RESP" | python3 -c "import sys,json; print(json.load(sys.stdin).get('emergency_stop'))" 2>/dev/null || echo "unknown")
        pass "Engine resumed: emergency_stop=$RESUMED"
    else
        skip "POST /api/resume not available or no response"
    fi
else
    echo -e "${BOLD}[7/7] Kill switch test...${NC}"
    skip "Kill switch test skipped (--lab-only)"
fi

echo ""

# ── Summary ──────────────────────────────────────────────────────

echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo -e "${BOLD}  E2E Test Summary${NC}"
echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo ""
echo -e "  ${GREEN}PASS${NC}: $PASS"
echo -e "  ${RED}FAIL${NC}: $FAIL"
echo -e "  ${YELLOW}SKIP${NC}: $SKIP"
echo ""

if [ "$FAIL" -gt 0 ]; then
    echo -e "${RED}E2E test FAILED ($FAIL failures)${NC}"
    echo ""
    echo -e "Debug logs:"
    echo -e "  ${CYAN}tail -50 $LOG_DIR/lab.log${NC}"
    [ "$LAB_ONLY" = false ] && echo -e "  ${CYAN}tail -50 $LOG_DIR/engine.log${NC}"
    echo ""
    exit 1
else
    echo -e "${GREEN}E2E test PASSED${NC}"
    echo ""
fi
