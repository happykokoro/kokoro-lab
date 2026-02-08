#!/usr/bin/env bash
set -euo pipefail

# ══════════════════════════════════════════════════════════════════
#  Devnet Runner — Start All Services Locally
# ══════════════════════════════════════════════════════════════════
#
# Starts wallet-monitor, pricing-service, and lab with devnet configs.
# All services run in the background; PIDs are tracked for cleanup.
# Press Ctrl+C to stop all services.
#
# Usage:
#   ./scripts/devnet-run.sh

BOLD='\033[1m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
CYAN='\033[0;36m'
NC='\033[0m'

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PID_FILE="$PROJECT_ROOT/.devnet-pids"
LOG_DIR="$PROJECT_ROOT/logs"

mkdir -p "$LOG_DIR"

# ── Cleanup on exit ─────────────────────────────────────────────

cleanup() {
    echo ""
    echo -e "${BOLD}Shutting down devnet services...${NC}"

    if [ -f "$PID_FILE" ]; then
        while IFS='=' read -r name pid; do
            if kill -0 "$pid" 2>/dev/null; then
                echo -e "  Stopping $name (PID $pid)..."
                kill "$pid" 2>/dev/null || true
            fi
        done < "$PID_FILE"

        # Wait briefly then force-kill stragglers
        sleep 2
        while IFS='=' read -r name pid; do
            if kill -0 "$pid" 2>/dev/null; then
                echo -e "  ${YELLOW}Force-killing $name (PID $pid)${NC}"
                kill -9 "$pid" 2>/dev/null || true
            fi
        done < "$PID_FILE"

        rm -f "$PID_FILE"
    fi

    echo -e "${GREEN}All services stopped.${NC}"
    exit 0
}

trap cleanup SIGINT SIGTERM EXIT

# ── Pre-flight checks ──────────────────────────────────────────

echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo -e "${BOLD}  Kokoro Alpha Lab — Devnet Runner${NC}"
echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo ""

# Check config files exist
for cfg in wallet-monitor.toml pricing-service.toml strategy.toml; do
    if [ ! -f "$PROJECT_ROOT/config/devnet/$cfg" ]; then
        echo -e "${RED}Missing config: config/devnet/$cfg${NC}"
        echo -e "Run ./scripts/devnet-setup.sh first."
        exit 1
    fi
done

# Check Redis
echo -e "${BOLD}Checking Redis...${NC}"
if redis-cli ping 2>/dev/null | grep -q PONG; then
    echo -e "  ${GREEN}[OK]${NC} Redis is running"
else
    echo -e "  ${YELLOW}[START]${NC} Redis not running — attempting to start..."
    if command -v redis-server &>/dev/null; then
        redis-server --daemonize yes --loglevel warning
        sleep 1
        if redis-cli ping 2>/dev/null | grep -q PONG; then
            echo -e "  ${GREEN}[OK]${NC} Redis started successfully"
        else
            echo -e "  ${RED}[FAIL]${NC} Could not start Redis. Start it manually and re-run."
            exit 1
        fi
    else
        echo -e "  ${RED}[FAIL]${NC} redis-server not found. Install and start Redis first."
        exit 1
    fi
fi
echo ""

# Check if previous instance is running
if [ -f "$PID_FILE" ]; then
    echo -e "${YELLOW}Previous PID file found. Cleaning up stale processes...${NC}"
    while IFS='=' read -r name pid; do
        if kill -0 "$pid" 2>/dev/null; then
            echo -e "  Stopping stale $name (PID $pid)"
            kill "$pid" 2>/dev/null || true
        fi
    done < "$PID_FILE"
    rm -f "$PID_FILE"
    sleep 1
    echo ""
fi

# ── Build ───────────────────────────────────────────────────────

echo -e "${BOLD}Building workspace (release mode skipped — using debug for faster iteration)...${NC}"
echo -e "  ${CYAN}cargo build -p wallet-monitor -p pricing-service -p lab${NC}"
if ! cargo build -p wallet-monitor -p pricing-service -p lab --manifest-path "$PROJECT_ROOT/Cargo.toml" 2>"$LOG_DIR/build.log"; then
    echo -e "  ${RED}[FAIL]${NC} Build failed. Check $LOG_DIR/build.log"
    exit 1
fi
echo -e "  ${GREEN}[OK]${NC} Build succeeded"
echo ""

# ── Start Services ──────────────────────────────────────────────

> "$PID_FILE"  # truncate PID file

echo -e "${BOLD}Starting services...${NC}"
echo ""

# 1. Wallet Monitor
echo -e "  ${CYAN}[1/3]${NC} Starting wallet-monitor (port 4001)..."
RUST_LOG=wallet_monitor=debug \
    cargo run -p wallet-monitor --manifest-path "$PROJECT_ROOT/Cargo.toml" \
    -- "$PROJECT_ROOT/config/devnet/wallet-monitor.toml" \
    > "$LOG_DIR/wallet-monitor.log" 2>&1 &
WM_PID=$!
echo "wallet-monitor=$WM_PID" >> "$PID_FILE"
echo -e "  ${GREEN}[OK]${NC} wallet-monitor started (PID $WM_PID, log: logs/wallet-monitor.log)"

# 2. Pricing Service
echo -e "  ${CYAN}[2/3]${NC} Starting pricing-service (port 4002)..."
RUST_LOG=pricing_service=debug \
    cargo run -p pricing-service --manifest-path "$PROJECT_ROOT/Cargo.toml" \
    -- "$PROJECT_ROOT/config/devnet/pricing-service.toml" \
    > "$LOG_DIR/pricing-service.log" 2>&1 &
PS_PID=$!
echo "pricing-service=$PS_PID" >> "$PID_FILE"
echo -e "  ${GREEN}[OK]${NC} pricing-service started (PID $PS_PID, log: logs/pricing-service.log)"

# 3. Lab
echo -e "  ${CYAN}[3/3]${NC} Starting lab (port 4000)..."
STRATEGY_PATH="$PROJECT_ROOT/config/devnet/strategy.toml" \
    REDIS_URL="redis://127.0.0.1:6379" \
    PORT=4000 \
    EVENT_STORE_PATH="$PROJECT_ROOT/data/devnet-lab-events.jsonl" \
    RUST_LOG=lab=debug \
    cargo run -p lab --manifest-path "$PROJECT_ROOT/Cargo.toml" \
    > "$LOG_DIR/lab.log" 2>&1 &
LAB_PID=$!
echo "lab=$LAB_PID" >> "$PID_FILE"
echo -e "  ${GREEN}[OK]${NC} lab started (PID $LAB_PID, log: logs/lab.log)"

echo ""

# ── Wait for startup ───────────────────────────────────────────

echo -e "${BOLD}Waiting for services to initialize (10s)...${NC}"
sleep 10

# ── Status Check ────────────────────────────────────────────────

echo ""
echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo -e "${BOLD}  Service Status${NC}"
echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo ""

check_service() {
    local name="$1"
    local pid="$2"
    local port="$3"
    local log="$4"

    if kill -0 "$pid" 2>/dev/null; then
        # Try health check
        if curl -sf "http://localhost:$port/health" > /dev/null 2>&1; then
            echo -e "  ${GREEN}[RUNNING]${NC} $name — http://localhost:$port (PID $pid)"
        else
            echo -e "  ${YELLOW}[STARTING]${NC} $name — PID $pid alive, health check pending"
            echo -e "           tail -f $log"
        fi
    else
        echo -e "  ${RED}[CRASHED]${NC} $name — PID $pid exited. Check: tail -20 $log"
    fi
}

check_service "wallet-monitor" "$WM_PID" "4001" "$LOG_DIR/wallet-monitor.log"
check_service "pricing-service" "$PS_PID" "4002" "$LOG_DIR/pricing-service.log"
check_service "lab" "$LAB_PID" "4000" "$LOG_DIR/lab.log"

echo ""
echo -e "${BOLD}Endpoints:${NC}"
echo -e "  Lab API:          ${CYAN}http://localhost:4000${NC}"
echo -e "  Wallet Monitor:   ${CYAN}http://localhost:4001/health${NC}"
echo -e "  Pricing Service:  ${CYAN}http://localhost:4002/health${NC}"
echo ""
echo -e "${BOLD}Logs:${NC}"
echo -e "  ${CYAN}tail -f $LOG_DIR/wallet-monitor.log${NC}"
echo -e "  ${CYAN}tail -f $LOG_DIR/pricing-service.log${NC}"
echo -e "  ${CYAN}tail -f $LOG_DIR/lab.log${NC}"
echo ""
echo -e "${YELLOW}Press Ctrl+C to stop all services.${NC}"
echo ""

# ── Keep alive ──────────────────────────────────────────────────
# Monitor child processes and report if any crash

while true; do
    ALL_ALIVE=true

    while IFS='=' read -r name pid; do
        if ! kill -0 "$pid" 2>/dev/null; then
            echo -e "${RED}[CRASHED]${NC} $name (PID $pid) has exited. Check logs/${name}.log"
            ALL_ALIVE=false
        fi
    done < "$PID_FILE"

    if [ "$ALL_ALIVE" = false ]; then
        echo -e "${YELLOW}Some services have crashed. Remaining services still running.${NC}"
        echo -e "${YELLOW}Press Ctrl+C to stop all, or check logs and restart manually.${NC}"
    fi

    sleep 30
done
