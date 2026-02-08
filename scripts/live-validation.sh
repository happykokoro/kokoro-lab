#!/usr/bin/env bash
set -euo pipefail

# ══════════════════════════════════════════════════════════════════
#  Live Validation Runner — Multi-Token (SOL + JUP + RAY + BONK)
# ══════════════════════════════════════════════════════════════════
#
# Starts Lab with the multi-token strategy, runs health checks,
# then tails logs for signal activity.
#
# Usage:
#   ./scripts/live-validation.sh
#
# Optional env overrides:
#   PORT=4100                          (default: 4100)
#   REDIS_URL=redis://127.0.0.1:6379   (default)
#   STRATEGY_PATH=...                  (default: strategies/live-validation/multi-token.toml)
#   RUST_LOG=lab=debug                 (default: lab=info)

BOLD='\033[1m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
CYAN='\033[0;36m'
NC='\033[0m'

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LOG_DIR="$PROJECT_ROOT/logs"
PID_FILE="$PROJECT_ROOT/.live-validation-pid"

LAB_PORT="${PORT:-4100}"
REDIS_URL="${REDIS_URL:-redis://127.0.0.1:6379}"
STRATEGY_PATH="${STRATEGY_PATH:-$PROJECT_ROOT/strategies/live-validation/multi-token.toml}"
RUST_LOG="${RUST_LOG:-lab=info}"

mkdir -p "$LOG_DIR"

# ── Cleanup on exit ─────────────────────────────────────────────

cleanup() {
    echo ""
    echo -e "${BOLD}Shutting down live-validation lab...${NC}"
    if [ -f "$PID_FILE" ]; then
        LAB_PID="$(cat "$PID_FILE")"
        if kill -0 "$LAB_PID" 2>/dev/null; then
            kill "$LAB_PID" 2>/dev/null || true
            sleep 2
            kill -0 "$LAB_PID" 2>/dev/null && kill -9 "$LAB_PID" 2>/dev/null || true
        fi
        rm -f "$PID_FILE"
    fi
    echo -e "${GREEN}Stopped.${NC}"
    exit 0
}

trap cleanup SIGINT SIGTERM EXIT

# ── Pre-flight ──────────────────────────────────────────────────

echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo -e "${BOLD}  Kokoro Alpha Lab — Live Validation${NC}"
echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo ""

if [ ! -f "$STRATEGY_PATH" ]; then
    echo -e "${RED}Strategy file not found: $STRATEGY_PATH${NC}"
    exit 1
fi

echo -e "Strategy:   ${CYAN}$STRATEGY_PATH${NC}"
echo -e "Lab port:   ${CYAN}$LAB_PORT${NC}"
echo -e "Redis:      ${CYAN}$REDIS_URL${NC}"
echo ""

# Check Redis
echo -e "${BOLD}Checking Redis...${NC}"
if redis-cli -u "$REDIS_URL" ping 2>/dev/null | grep -q PONG; then
    echo -e "  ${GREEN}[OK]${NC} Redis is reachable"
else
    echo -e "  ${RED}[FAIL]${NC} Cannot reach Redis at $REDIS_URL — start Redis and retry."
    exit 1
fi
echo ""

# Kill any stale instance
if [ -f "$PID_FILE" ]; then
    STALE_PID="$(cat "$PID_FILE")"
    if kill -0 "$STALE_PID" 2>/dev/null; then
        echo -e "${YELLOW}Stopping stale lab instance (PID $STALE_PID)...${NC}"
        kill "$STALE_PID" 2>/dev/null || true
        sleep 1
    fi
    rm -f "$PID_FILE"
fi

# ── Build ───────────────────────────────────────────────────────

echo -e "${BOLD}Building lab...${NC}"
if ! cargo build -p lab --manifest-path "$PROJECT_ROOT/Cargo.toml" 2>"$LOG_DIR/build-live-validation.log"; then
    echo -e "  ${RED}[FAIL]${NC} Build failed. See $LOG_DIR/build-live-validation.log"
    exit 1
fi
echo -e "  ${GREEN}[OK]${NC} Build succeeded"
echo ""

# ── Start Lab ───────────────────────────────────────────────────

echo -e "${BOLD}Starting lab (port $LAB_PORT)...${NC}"
STRATEGY_PATH="$STRATEGY_PATH" \
    REDIS_URL="$REDIS_URL" \
    PORT="$LAB_PORT" \
    EVENT_STORE_PATH="$PROJECT_ROOT/data/live-validation-events.jsonl" \
    RUST_LOG="$RUST_LOG" \
    cargo run -p lab --manifest-path "$PROJECT_ROOT/Cargo.toml" \
    > "$LOG_DIR/live-validation.log" 2>&1 &
LAB_PID=$!
echo "$LAB_PID" > "$PID_FILE"
echo -e "  ${GREEN}[OK]${NC} Lab started (PID $LAB_PID, log: logs/live-validation.log)"
echo ""

# ── Health check ────────────────────────────────────────────────

echo -e "${BOLD}Waiting for lab to initialize...${NC}"
MAX_WAIT=30
WAITED=0
HEALTH_OK=false
while [ "$WAITED" -lt "$MAX_WAIT" ]; do
    if curl -sf "http://localhost:$LAB_PORT/health" > /dev/null 2>&1; then
        HEALTH_OK=true
        break
    fi
    if ! kill -0 "$LAB_PID" 2>/dev/null; then
        echo -e "  ${RED}[CRASHED]${NC} Lab process exited early. Check $LOG_DIR/live-validation.log"
        exit 1
    fi
    sleep 2
    WAITED=$((WAITED + 2))
done

if [ "$HEALTH_OK" = true ]; then
    echo -e "  ${GREEN}[OK]${NC} Health check passed — http://localhost:$LAB_PORT/health"
else
    echo -e "  ${YELLOW}[WARN]${NC} Health check timed out after ${MAX_WAIT}s (lab may still be starting)"
    echo -e "         Check: curl http://localhost:$LAB_PORT/health"
fi
echo ""

echo -e "${BOLD}Endpoints:${NC}"
echo -e "  Lab API:     ${CYAN}http://localhost:$LAB_PORT${NC}"
echo -e "  Signals:     ${CYAN}http://localhost:$LAB_PORT/api/signals${NC}"
echo -e "  Factors:     ${CYAN}http://localhost:$LAB_PORT/api/factors${NC}"
echo -e "  Positions:   ${CYAN}http://localhost:$LAB_PORT/api/positions/summary${NC}"
echo ""
echo -e "${YELLOW}Tailing log for signal activity (Ctrl+C to stop)...${NC}"
echo ""

# ── Tail log ────────────────────────────────────────────────────

tail -f "$LOG_DIR/live-validation.log" &
TAIL_PID=$!

# Monitor for crashes
while true; do
    if ! kill -0 "$LAB_PID" 2>/dev/null; then
        kill "$TAIL_PID" 2>/dev/null || true
        echo -e "${RED}[CRASHED]${NC} Lab process exited. Check $LOG_DIR/live-validation.log"
        exit 1
    fi
    sleep 10
done
