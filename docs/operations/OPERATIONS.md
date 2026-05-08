# Operations Manual

## Prerequisites

- **Rust** (stable, 1.75+) — [rustup.rs](https://rustup.rs)
- **Node.js** (18+) and npm — for frontend dashboard
- **Redis** (6+) — inter-service message broker
- **Docker** (optional) — for containerized deployment

## Building

```bash
# Build entire workspace (64 crates + 3 apps + 3 services)
cargo build --workspace

# Build in release mode
cargo build --workspace --release

# Run all tests (~1020 tests)
cargo test --workspace

# Check for warnings
cargo clippy --workspace
```

## Running Services

### Start Order

Services should be started in this order:

1. **Redis** — message broker must be running first
2. **Wallet Monitor** — subscribes to Solana WebSocket, publishes swap/cluster events
3. **Pricing Service** — aggregates DEX prices, publishes price/OFI updates
4. **Lab or Engine** — consumes all streams, runs factor pipeline

### Redis

```bash
# Start Redis (if not running via Docker)
redis-server

# Verify Redis is running
redis-cli ping
# → PONG

# Check active streams
redis-cli KEYS "stream:*"
# Expected: stream:swaps, stream:price-updates, stream:ofi-updates,
#           stream:cluster-events, stream:token-discovery,
#           stream:approved-signals, stream:arb-opportunities
```

### Wallet Monitor (port 4001)

> **Moved to separate repo.** Wallet monitor now lives in `kokoro-wallet-monitor`. The `cargo run -p wallet-monitor` command below no longer works from this workspace. Clone and run from the standalone repo, or use the `kokoro-wallet-monitor` container image.

```bash
# From the kokoro-wallet-monitor repo:
cargo run -p wallet-monitor

# Or via Docker:
docker run -e SOLANA_RPC_URL=... -e REDIS_URL=... kokoro-wallet-monitor
```

Subscribes to tracked wallets via Solana WebSocket. Publishes to:

- `stream:swaps` — detected swap transactions
- `stream:cluster-events` — coordinated wallet cluster activity
- `stream:token-discovery` — new token notifications

### Pricing Service (port 4002)

> **Moved to separate repo.** Pricing service now lives in `kokoro-pricing-service`. The `cargo run -p pricing-service` command below no longer works from this workspace. Clone and run from the standalone repo, or use the `kokoro-pricing-service` container image.

```bash
# From the kokoro-pricing-service repo:
cargo run -p pricing-service

# Or via Docker:
docker run -e REDIS_URL=... kokoro-pricing-service
```

Aggregates prices from Jupiter, Raydium, and Orca. Publishes to:

- `stream:price-updates` — multi-DEX price snapshots
- `stream:ofi-updates` — order flow imbalance summaries

### Lab Application (port 4100)

```bash
# Default strategy
cargo run -p lab

# Custom strategy
STRATEGY_PATH=strategies/lab/my-strategy.toml cargo run -p lab

# Custom port
PORT=5000 cargo run -p lab

# Verbose logging
RUST_LOG=debug cargo run -p lab
```

Research application with paper trading, hot-reload, observers, attribution tracking, prediction validation, and decision traces.

### Engine Application (port 4200)

```bash
STRATEGY_PATH=strategies/engine/production-v1.toml cargo run -p engine
```

Production application with frozen strategy, strict risk management, and real execution. No observers, no hot-reload.

### Frontend Dashboard (port 3001)

```bash
cd frontend && npm install && npm run dev
```

### Docker (all services)

```bash
cd docker
cp .env.example .env
# Edit .env with your configuration
docker compose up --build
```

## Strategy Configuration

Strategies are TOML files in `strategies/`. See [STRATEGY_GUIDE.md](../strategy/STRATEGY_GUIDE.md) for the full reference.

```bash
# Lab uses hot-reload
STRATEGY_PATH=strategies/lab/solo-swap-test.toml cargo run -p lab

# Reload at runtime (Lab only)
curl -X POST http://localhost:4000/api/strategy/reload

# View current strategy
curl http://localhost:4000/api/strategy | jq
```

### Strategy Validation

The strategy parser validates on load:

- At least one factor must be enabled
- If `require_primary = true`, at least one factor must have `role = "primary"`
- Factor names must match registered factors

## Replay Mode

Replay mode runs recorded events through the full factor pipeline without live data or Redis.

### Generating Scenarios

```bash
# Crash scenario: ramp up then crash (120 events, 1 per minute)
cargo run -p lab -- --generate crash --steps 120 --token-mint SOL > crash.jsonl

# Ramp scenario: steady upward trend
cargo run -p lab -- --generate ramp --steps 200 --token-mint SOL > ramp.jsonl

# Sideways scenario: oscillating around base price
cargo run -p lab -- --generate sideways --steps 100 --token-mint SOL > sideways.jsonl
```

Generated JSONL format:

```json
{"event_type":"price","timestamp":1700000000,"payload":{"token_mint":"SOL","price":100.0,"timestamp":1700000000}}
{"event_type":"ofi","timestamp":1700000000,"payload":{"token_mint":"SOL","buy_volume":101.0,"sell_volume":99.7,"net_flow":1.3,"timestamp":1700000000}}
```

Supported event types: `swap`, `price`, `ofi`, `cluster`, `pool_state`

### Running a Replay

```bash
# Text output (table format)
cargo run -p lab -- --replay crash.jsonl

# JSON output (for automation)
cargo run -p lab -- --replay crash.jsonl --output-json

# With custom strategy
STRATEGY_PATH=strategies/lab/replay-test.toml cargo run -p lab -- --replay crash.jsonl
```

### Interpreting Results

Text output shows:

- **Summary**: total trades, open/closed count, win rate, total PnL
- **Per-factor scorecard**: signals fired, trades, win rate, PnL, directional accuracy, MAE
- **Pending predictions**: count of predictions that couldn't be validated (no price data at horizon)

JSON output includes full position list and factor scorecards for programmatic analysis.

### Prediction Validation in Replay

Replay mode validates predictions using virtual timestamps:

1. When a factor emits a signal with prediction fields, a PredictionRecord is created
2. As events advance in time, predictions due at or before the current event timestamp are validated
3. Validation checks: direction correctness, price error, within conformal bounds
4. Results feed back to: conformal wrapper (error calibration), expert aggregator (weight update), attribution tracker (accuracy metrics)
5. Final sweep at max_timestamp + 3600s catches remaining predictions

## API Reference

Base URL: `http://localhost:4000`

### Core Endpoints

```bash
# Health check
curl http://localhost:4000/health

# Current mode
curl http://localhost:4000/api/mode

# Active signals
curl http://localhost:4000/api/signals | jq

# Pending signals awaiting approval
curl http://localhost:4000/api/signals/pending | jq

# Approve a signal
curl -X POST http://localhost:4000/api/signals/{id}/approve

# All positions
curl http://localhost:4000/api/positions | jq

# Portfolio summary
curl http://localhost:4000/api/positions/summary | jq
```

### Factor & Analysis Endpoints

```bash
# All factor configs + scorecards
curl http://localhost:4000/api/factors | jq

# Per-factor P&L attribution
curl http://localhost:4000/api/factors/swap-momentum/scorecard | jq

# Prediction accuracy metrics
curl http://localhost:4000/api/factors/swap-momentum/accuracy | jq

# Pairwise factor correlation matrix
curl http://localhost:4000/api/correlation | jq

# Decision audit trail (last 50)
curl http://localhost:4000/api/traces | jq

# Event log (last 100)
curl http://localhost:4000/api/events | jq
```

### Prediction Engine Endpoints

```bash
# Pending predictions awaiting validation
curl http://localhost:4000/api/predictions | jq

# Accuracy summary per factor
curl http://localhost:4000/api/predictions/results | jq

# Expert aggregator hedge weights
curl http://localhost:4000/api/experts/weights | jq
```

### Strategy Endpoints

```bash
# Current strategy configuration
curl http://localhost:4000/api/strategy | jq

# Hot-reload strategy from disk (Lab only)
curl -X POST http://localhost:4000/api/strategy/reload

# Tracked wallet list
curl http://localhost:4000/api/tracked-wallets | jq
```

### Prometheus Metrics

```bash
# Raw metrics
curl http://localhost:4000/metrics
```

## Monitoring & Observability

### Structured Logging

All services use `tracing` with structured fields. Control verbosity with `RUST_LOG`:

```bash
# Default
RUST_LOG=info cargo run -p lab

# Debug specific crates
RUST_LOG=lab=debug,factor_swap_momentum=debug cargo run -p lab

# Trace everything (very verbose)
RUST_LOG=trace cargo run -p lab
```

### Event Store

All system events are appended to `data/lab-events.jsonl` (configurable via `EVENT_STORE_PATH`). Events include signal generation, position opens/closes, strategy reloads, and errors.

### Decision Traces

Every composition + risk decision is recorded in the decision trace. Query via:

```bash
curl http://localhost:4000/api/traces | jq '.[0]'
```

Traces include: contributing factors, confidence values, risk verdict, and timestamps.

### Prediction Tracking

The prediction store tracks pending predictions and validates them at their due timestamps. Monitor via:

```bash
# Pending count
curl http://localhost:4000/api/predictions | jq 'length'

# Accuracy results
curl http://localhost:4000/api/predictions/results | jq
```

## Troubleshooting

### Redis Connection Failed

```
Error: Connection refused (os error 61) connecting to 127.0.0.1:6379
```

Solution: Ensure Redis is running (`redis-server` or `docker run -p 6379:6379 redis`).

### No Signals Being Generated

1. Check that wallet-monitor is running and publishing swaps: `redis-cli XLEN stream:swaps`
2. Check that pricing-service is running: `redis-cli XLEN stream:price-updates`
3. Verify strategy has at least one `enabled = true` primary factor
4. Check factor warmup: factors need minimum observations before producing signals
5. Check logs for safety checker rejections: `RUST_LOG=factor_swap_momentum=debug`

### Strategy Reload Failed

```
Error: strategy has no enabled factors
```

Ensure TOML file is valid and has at least one `enabled = true` factor. If `require_primary = true`, at least one factor needs `role = "primary"`.

### High Memory Usage

- Factor-swap-momentum uses moka cache (bounded to 1000 entries, 1h TTL)
- Position store caps at 500 entries
- If memory grows unexpectedly, check for token universe expansion

### Replay Produces No Trades

1. Verify JSONL file contains events with correct `event_type` values
2. Check that the strategy has factors matching the event types in the file
3. Try with `RUST_LOG=debug` to see which factors are firing
4. Generated scenarios only produce `price` and `ofi` events — factors that need `swap` or `cluster` events won't fire

## Environment Variables

| Variable                | Default                              | Description                     |
| ----------------------- | ------------------------------------ | ------------------------------- |
| `STRATEGY_PATH`         | `strategies/lab/solo-swap-test.toml` | Strategy TOML file path         |
| `PORT`                  | `4000`                               | HTTP server port                |
| `REDIS_URL`             | `redis://127.0.0.1:6379`             | Redis connection URL            |
| `EVENT_STORE_PATH`      | `data/lab-events.jsonl`              | Append-only event log path      |
| `RUST_LOG`              | `info`                               | Log level filter                |
| `SOLANA_RPC_URL`        | (required for wallet-monitor)        | Solana RPC endpoint             |
| `HELIUS_API_KEY`        | (optional)                           | Helius API key for enhanced RPC |
| `JITO_ENABLED`          | `false`                              | Enable Jito MEV protection      |
| `JITO_BLOCK_ENGINE_URL` | (required if JITO_ENABLED)           | Jito block engine endpoint      |
| `JITO_TIP_LAMPORTS`     | `10000`                              | Jito tip amount in lamports     |
