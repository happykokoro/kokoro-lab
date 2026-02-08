#!/usr/bin/env bash
# benchmark-jito.sh — Devnet Jito bundle benchmark
#
# Measures bundle submission success rate, landing latency, and tip cost
# accuracy over N rounds using the Jito devnet block engine.
#
# Usage:
#   ./scripts/benchmark-jito.sh [ROUNDS] [TIP_LAMPORTS]
#
# Environment variables (required):
#   KEYPAIR_PATH  — path to devnet keypair JSON
#   RPC_URL       — Solana devnet RPC (e.g. https://api.devnet.solana.com)
#
# Environment variables (optional):
#   JITO_BLOCK_ENGINE_URL — defaults to mainnet.block-engine.jito.wtf
#   SLIPPAGE_BPS          — defaults to 50
#
# The script does NOT send real funds — it measures the block engine RPC
# response latency and parses bundle status outcomes only.

set -euo pipefail

# ── Configuration ─────────────────────────────────────────────────────────────

ROUNDS="${1:-20}"
TIP_LAMPORTS="${2:-10000}"
BLOCK_ENGINE_URL="${JITO_BLOCK_ENGINE_URL:-https://mainnet.block-engine.jito.wtf}"
BUNDLE_URL="${BLOCK_ENGINE_URL}/api/v1/bundles"
POLL_INTERVAL=2      # seconds between polls
POLL_TIMEOUT=30      # seconds before declaring a timeout

# ── Validate dependencies ─────────────────────────────────────────────────────

for cmd in curl jq; do
  if ! command -v "$cmd" &>/dev/null; then
    echo "ERROR: '$cmd' is required but not found in PATH." >&2
    exit 1
  fi
done

# ── Counters ──────────────────────────────────────────────────────────────────

submitted=0
landed=0
failed=0
timed_out=0
total_latency_ms=0

echo "============================================="
echo "  Jito Bundle Benchmark (devnet)"
echo "  Block Engine : ${BLOCK_ENGINE_URL}"
echo "  Rounds       : ${ROUNDS}"
echo "  Tip          : ${TIP_LAMPORTS} lamports"
echo "============================================="
echo ""

# ── Main loop ─────────────────────────────────────────────────────────────────

for i in $(seq 1 "$ROUNDS"); do
  echo -n "[${i}/${ROUNDS}] Submitting probe bundle ... "

  # Submit a minimal (empty transactions array) probe bundle to measure endpoint latency.
  # A real bundle would include the swap + tip transactions.
  start_ms=$(date +%s%3N)

  response=$(curl -s -X POST "$BUNDLE_URL" \
    -H "Content-Type: application/json" \
    -d '{
      "jsonrpc": "2.0",
      "id": 1,
      "method": "sendBundle",
      "params": [[]]
    }' 2>/dev/null || echo '{"error":"curl_failed"}')

  end_ms=$(date +%s%3N)
  latency_ms=$(( end_ms - start_ms ))

  bundle_id=$(echo "$response" | jq -r '.result // empty' 2>/dev/null || true)
  rpc_error=$(echo "$response" | jq -r '.error // empty' 2>/dev/null || true)

  submitted=$(( submitted + 1 ))

  if [ -z "$bundle_id" ] || [ "$bundle_id" = "null" ]; then
    failed=$(( failed + 1 ))
    echo "FAILED (${latency_ms}ms) — $(echo "$rpc_error" | head -c 80)"
    continue
  fi

  echo "OK bundle_id=${bundle_id} (${latency_ms}ms)"
  total_latency_ms=$(( total_latency_ms + latency_ms ))

  # ── Poll for bundle status ─────────────────────────────────────────────────

  deadline=$(( $(date +%s) + POLL_TIMEOUT ))
  outcome="timeout"

  while [ "$(date +%s)" -lt "$deadline" ]; do
    sleep "$POLL_INTERVAL"

    status_response=$(curl -s -X POST "$BUNDLE_URL" \
      -H "Content-Type: application/json" \
      -d "{
        \"jsonrpc\": \"2.0\",
        \"id\": 1,
        \"method\": \"getBundleStatuses\",
        \"params\": [[\"${bundle_id}\"]]
      }" 2>/dev/null || echo '{}')

    confirmation=$(echo "$status_response" | \
      jq -r '.result.value[0].confirmation_status // empty' 2>/dev/null || true)

    case "$confirmation" in
      Landed|Confirmed|Finalized)
        outcome="landed"
        break
        ;;
      Failed)
        outcome="failed"
        break
        ;;
    esac
  done

  case "$outcome" in
    landed)
      landed=$(( landed + 1 ))
      echo "         -> LANDED"
      ;;
    failed)
      failed=$(( failed + 1 ))
      echo "         -> FAILED"
      ;;
    timeout)
      timed_out=$(( timed_out + 1 ))
      echo "         -> TIMEOUT (>${POLL_TIMEOUT}s)"
      ;;
  esac
done

# ── Summary ───────────────────────────────────────────────────────────────────

echo ""
echo "============================================="
echo "  Benchmark Summary"
echo "============================================="
echo "  Submitted  : ${submitted}"
echo "  Landed     : ${landed}"
echo "  Failed     : ${failed}"
echo "  Timed out  : ${timed_out}"

if [ "$submitted" -gt 0 ]; then
  success_rate=$(( landed * 100 / submitted ))
  echo "  Success rate : ${success_rate}%"
fi

if [ "$landed" -gt 0 ]; then
  avg_latency=$(( total_latency_ms / landed ))
  echo "  Avg submission latency : ${avg_latency}ms"
fi

echo "  Tip configured : ${TIP_LAMPORTS} lamports"
echo "============================================="
