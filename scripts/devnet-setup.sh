#!/usr/bin/env bash
set -euo pipefail

# ══════════════════════════════════════════════════════════════════
#  Devnet Setup — Prerequisites & Environment Check
# ══════════════════════════════════════════════════════════════════
#
# This script checks for required tools, creates a devnet keypair
# if needed, requests an airdrop, and prints instructions for
# starting each service.
#
# Usage:
#   ./scripts/devnet-setup.sh

BOLD='\033[1m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
CYAN='\033[0;36m'
NC='\033[0m' # No Color

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEVNET_KEYPAIR="$HOME/.config/solana/devnet-keypair.json"

echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo -e "${BOLD}  Auto-Rebalance — Devnet Setup${NC}"
echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo ""

# ── Check Required Tools ────────────────────────────────────────

check_tool() {
    local tool="$1"
    local install_hint="$2"
    if command -v "$tool" &> /dev/null; then
        local version
        version=$("$tool" --version 2>/dev/null | head -1 || echo "installed")
        echo -e "  ${GREEN}[OK]${NC} $tool — $version"
        return 0
    else
        echo -e "  ${RED}[MISSING]${NC} $tool — $install_hint"
        return 1
    fi
}

echo -e "${BOLD}Checking required tools...${NC}"
echo ""

MISSING=0

check_tool "cargo" "Install Rust: https://rustup.rs/" || MISSING=1
check_tool "redis-cli" "Install Redis: brew install redis (macOS) or apt install redis-tools (Linux)" || MISSING=1
check_tool "solana-keygen" "Install Solana CLI: sh -c \"\$(curl -sSfL https://release.anza.xyz/stable/install)\"" || MISSING=1
check_tool "solana" "Install Solana CLI: sh -c \"\$(curl -sSfL https://release.anza.xyz/stable/install)\"" || MISSING=1

echo ""

if [ "$MISSING" -eq 1 ]; then
    echo -e "${RED}Some required tools are missing. Install them and re-run this script.${NC}"
    exit 1
fi

echo -e "${GREEN}All required tools found.${NC}"
echo ""

# ── Solana CLI Config ───────────────────────────────────────────

echo -e "${BOLD}Configuring Solana CLI for devnet...${NC}"
solana config set --url https://api.devnet.solana.com > /dev/null 2>&1
echo -e "  ${GREEN}[OK]${NC} Solana CLI set to devnet"
echo ""

# ── Devnet Keypair ──────────────────────────────────────────────

echo -e "${BOLD}Checking devnet keypair...${NC}"

if [ -f "$DEVNET_KEYPAIR" ]; then
    echo -e "  ${GREEN}[OK]${NC} Keypair exists at $DEVNET_KEYPAIR"
else
    echo -e "  ${YELLOW}[CREATE]${NC} Generating new devnet keypair..."
    solana-keygen new --outfile "$DEVNET_KEYPAIR" --no-bip39-passphrase --force
    echo -e "  ${GREEN}[OK]${NC} Keypair created at $DEVNET_KEYPAIR"
fi

PUBKEY=$(solana-keygen pubkey "$DEVNET_KEYPAIR")
echo -e "  Public key: ${CYAN}$PUBKEY${NC}"
echo ""

# ── Airdrop ─────────────────────────────────────────────────────

echo -e "${BOLD}Requesting devnet SOL airdrop...${NC}"

BALANCE=$(solana balance "$PUBKEY" --url https://api.devnet.solana.com 2>/dev/null | awk '{print $1}' || echo "0")

# Check if balance is a number and >= 1
if (( $(echo "$BALANCE >= 1" | bc -l 2>/dev/null || echo 0) )); then
    echo -e "  ${GREEN}[OK]${NC} Balance: ${BALANCE} SOL (sufficient)"
else
    echo -e "  ${YELLOW}[AIRDROP]${NC} Current balance: ${BALANCE} SOL — requesting 1 SOL..."
    if solana airdrop 1 "$PUBKEY" --url https://api.devnet.solana.com 2>/dev/null; then
        NEW_BALANCE=$(solana balance "$PUBKEY" --url https://api.devnet.solana.com 2>/dev/null | awk '{print $1}' || echo "unknown")
        echo -e "  ${GREEN}[OK]${NC} Airdrop successful. New balance: ${NEW_BALANCE} SOL"
    else
        echo -e "  ${YELLOW}[WARN]${NC} Airdrop failed (rate-limited or network issue). Try again later:"
        echo -e "         solana airdrop 1 $PUBKEY --url https://api.devnet.solana.com"
    fi
fi
echo ""

# ── Redis Check ─────────────────────────────────────────────────

echo -e "${BOLD}Checking Redis...${NC}"

if redis-cli ping 2>/dev/null | grep -q PONG; then
    echo -e "  ${GREEN}[OK]${NC} Redis is running at localhost:6379"
else
    echo -e "  ${RED}[NOT RUNNING]${NC} Redis is not running."
    echo -e "  Start Redis with one of:"
    echo -e "    brew services start redis          ${CYAN}# macOS (Homebrew)${NC}"
    echo -e "    redis-server --daemonize yes        ${CYAN}# manual background start${NC}"
    echo -e "    docker run -d -p 6379:6379 redis:7  ${CYAN}# Docker${NC}"
fi
echo ""

# ── Print Service Start Commands ────────────────────────────────

echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo -e "${BOLD}  How to Start Services${NC}"
echo -e "${BOLD}══════════════════════════════════════════════════${NC}"
echo ""
echo -e "Run each service in a separate terminal from the project root:"
echo -e "  ${CYAN}cd $PROJECT_ROOT${NC}"
echo ""

echo -e "${BOLD}1. Wallet Monitor${NC} (port 4001)"
echo -e "   ${CYAN}RUST_LOG=wallet_monitor=debug cargo run -p wallet-monitor -- config/devnet/wallet-monitor.toml${NC}"
echo ""

echo -e "${BOLD}2. Pricing Service${NC} (port 4002)"
echo -e "   ${CYAN}RUST_LOG=pricing_service=debug cargo run -p pricing-service -- config/devnet/pricing-service.toml${NC}"
echo ""

echo -e "${BOLD}3. Lab${NC} (port 4000)"
echo -e "   ${CYAN}STRATEGY_PATH=config/devnet/strategy.toml REDIS_URL=redis://127.0.0.1:6379 PORT=4000 EVENT_STORE_PATH=data/devnet-lab-events.jsonl RUST_LOG=lab=debug cargo run -p lab${NC}"
echo ""

echo -e "${BOLD}4. Frontend${NC} (port 3001) — optional"
echo -e "   ${CYAN}cd frontend && npm run dev${NC}"
echo ""

echo -e "${BOLD}Or use the all-in-one runner:${NC}"
echo -e "   ${CYAN}./scripts/devnet-run.sh${NC}"
echo ""

echo -e "${YELLOW}TIP:${NC} For reliable devnet testing, replace the public RPC URLs in"
echo -e "     config/devnet/wallet-monitor.toml with a dedicated provider:"
echo -e "     Helius (https://helius.dev), QuickNode, or Alchemy."
echo ""
echo -e "${GREEN}Setup complete.${NC}"
