# Backtesting Operation Manual

## Purpose

This manual defines the standard operating procedure for backtesting factor strategies. Follow it sequentially — each section builds on the previous. The goal is **reproducible, comparable results** across sessions.

---

## 1. Data Sources

### 1.1 Synthetic Scenarios (Built-in)

Use for rapid iteration and regression testing. Three built-in generators produce `price` + `ofi` events at 60-second intervals.

| Scenario   | Price Behavior             | Duration (default) | Tests                        |
| ---------- | -------------------------- | ------------------ | ---------------------------- |
| `crash`    | Ramp +25%, then crash -60% | 120 steps (2h)     | Stop-loss, drawdown handling |
| `ramp`     | Steady +150% uptrend       | 200 steps (3.3h)   | Trend-following accuracy     |
| `sideways` | Oscillating +/-5%          | 100 steps (1.7h)   | Mean-reversion, noise filter |

**Generate:**

```bash
cargo run -p lab -- --generate crash --steps 120 --token-mint SOL > /tmp/lab-replay/crash.jsonl
cargo run -p lab -- --generate ramp --steps 200 --token-mint SOL > /tmp/lab-replay/ramp.jsonl
cargo run -p lab -- --generate sideways --steps 100 --token-mint SOL > /tmp/lab-replay/sideways.jsonl
```

**Limitation:** Synthetic data only produces `price` and `ofi` events. Factors requiring `swap`, `cluster`, or `pool_state` events will not fire on synthetic data alone.

### 1.2 Recorded Live Data

Capture real market events by running the full live stack and recording the event store:

```bash
# Run live system and let it accumulate events
RUST_LOG=info cargo run -p lab

# Event store location (append-only JSONL):
# data/lab-events.jsonl (configurable via EVENT_STORE_PATH)
```

Convert the event store to replay format, or directly replay it if the format matches.

### 1.3 Historical Data via MCP

Use CoinGecko MCP to fetch OHLCV and convert to JSONL replay format:

1. Fetch via MCP: `coingecko` server provides historical OHLCV for Solana tokens
2. Convert to replay JSONL (see Section 2 for format)
3. Write to `/tmp/lab-replay/` directory
4. Optionally enrich with sentiment (LunarCrush, Santiment MCP)

### 1.4 Custom JSONL Files

Any JSONL file matching the replay format can be used. Place files in `/tmp/lab-replay/` for MCP API access (path restricted for security).

---

## 2. JSONL Replay Format

Each line is a JSON object with three required fields:

```
{"event_type": "<type>", "timestamp": <unix_seconds>, "payload": {<type-specific fields>}}
```

### 2.1 Event Types

| event_type   | Consumed By                                                 | Payload Fields                                                                                     |
| ------------ | ----------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| `price`      | price-trend, enhanced-filters, hierarchical-filters, regime | `token_mint`, `price`, `timestamp`                                                                 |
| `swap`       | swap-momentum, hawkes                                       | `signature`, `wallet`, `action`, `token_in`, `token_out`, `amount_in`, `amount_out`                |
| `ofi`        | order-flow                                                  | `token_mint`, `buy_volume`, `sell_volume`, `net_flow`, `timestamp`                                 |
| `cluster`    | cluster-activity                                            | `token_mint`, `coordination_score`, `wallet_count`, `cluster_id`                                   |
| `pool_state` | depth-quality, amm-state                                    | `pool_address`, `dex`, `token_a`, `token_b`, `current_tick`, `sqrt_price`, `tick_data`, `fee_rate` |

### 2.2 Examples

```jsonl
{"event_type":"price","timestamp":1700000000,"payload":{"token_mint":"SOL","price":84.52,"timestamp":1700000000}}
{"event_type":"swap","timestamp":1700000060,"payload":{"signature":"5xK...","wallet":"7nZ...","action":"Buy","token_in":{"mint":"So111...","amount":10.0},"token_out":{"mint":"EPjF...","amount":9.97},"amount_in":10.0,"amount_out":9.97}}
{"event_type":"ofi","timestamp":1700000120,"payload":{"token_mint":"SOL","buy_volume":150.0,"sell_volume":80.0,"net_flow":70.0,"timestamp":1700000120}}
{"event_type":"cluster","timestamp":1700000180,"payload":{"token_mint":"SOL","coordination_score":0.7,"wallet_count":5,"cluster_id":"cluster_0"}}
{"event_type":"pool_state","timestamp":1700000240,"payload":{"pool_address":"ABC...","dex":"Orca","token_a":"EPjF...","token_b":"So111...","current_tick":4605,"sqrt_price":10.0,"tick_data":[[4575,800.0],[4585,900.0]],"fee_rate":0.003}}
```

### 2.3 Requirements

- Timestamps must be **monotonically non-decreasing** (replay processes sequentially)
- All events for the same token should use the same `token_mint` value
- The `price` event type is required for prediction validation (price lookup at future timestamps)
- For prediction accuracy, include price events at regular intervals covering the full prediction horizon (up to +3600s after the last signal)

---

## 3. CLI Reference

### 3.1 Flags

```bash
cargo run -p lab -- [FLAGS]
```

| Flag                    | Type   | Default           | Description                                                    |
| ----------------------- | ------ | ----------------- | -------------------------------------------------------------- |
| `--replay <PATH>`       | String | —                 | Replay JSONL file through pipeline (offline mode)              |
| `--generate <SCENARIO>` | String | —                 | Generate synthetic JSONL to stdout (`crash`/`ramp`/`sideways`) |
| `--output-json`         | Bool   | false             | Output results as JSON (for automation) instead of table       |
| `--detail-log <PATH>`   | String | —                 | Write per-tick JSONL from hierarchical-filters factor          |
| `--token-mint <MINT>`   | String | `SYNTHxxxxxxx...` | Token mint for generated scenarios                             |
| `--steps <N>`           | u64    | 120               | Number of steps in generated scenario                          |

### 3.2 Environment Variables

| Variable           | Default                              | Purpose                             |
| ------------------ | ------------------------------------ | ----------------------------------- |
| `STRATEGY_PATH`    | `strategies/lab/solo-swap-test.toml` | Strategy TOML to load               |
| `RUST_LOG`         | `info`                               | Log verbosity filter                |
| `EVENT_STORE_PATH` | `data/lab-events.jsonl`              | Event log output (unused in replay) |

### 3.3 Common Commands

```bash
# Quick synthetic test
cargo run -p lab -- --replay /tmp/lab-replay/crash.jsonl

# JSON output for scripting
cargo run -p lab -- --replay /tmp/lab-replay/crash.jsonl --output-json > results.json

# Custom strategy
STRATEGY_PATH=strategies/lab/hierarchical-test.toml \
  cargo run -p lab -- --replay data.jsonl --output-json

# With filter debug log
STRATEGY_PATH=strategies/lab/hierarchical-test.toml \
  cargo run -p lab -- --replay data.jsonl --output-json \
  --detail-log /tmp/debug-filters.jsonl

# Debug logging
RUST_LOG=debug cargo run -p lab -- --replay data.jsonl

# Release mode (faster, recommended for large files)
STRATEGY_PATH=strategies/lab/hierarchical-test.toml \
  cargo run --release -p lab -- --replay data.jsonl --output-json
```

---

## 4. Recommended Parameters

### 4.1 Strategy: `hierarchical-test.toml` (Primary Research Config)

This is the current recommended configuration for hierarchical filter development:

```toml
[metadata]
name = "hierarchical-test-v2"
description = "Hierarchical trend + precision filter architecture test"

[[factors]]
name = "hierarchical-filters"
enabled = true
scope = []
role = "primary"
weight = 1.0
ttl_seconds = 300
circuit_breaker_consecutive_losses = 5
risk_budget_pct = 100

[factors.params]
warmup_ticks = 50           # 50 ticks minimum before signal emission

[factors.params.trend]
velocity_ema_window = 5     # EMA window for velocity smoothing
reversal_threshold = -0.5   # Threshold for reversal flag

[factors.params.trend.ukf]
process_noise = [2.834e-6, 7.086e-7, 1.417e-7, 0.001]  # Price-relative; scaled by initial_price^2
measurement_noise = 0.1
mean_reversion = 0.1        # Velocity mean-reversion strength
accel_decay = 0.92          # Acceleration exponential decay per tick

[factors.params.trend.particle]
num_particles = 500         # Trade-off: 500 for speed, 1000 for accuracy
price_noise = 0.002         # Price transition noise (% of reference_price)
velocity_noise = 0.001      # Velocity transition noise
measurement_var = 0.002     # Base measurement variance (scaled by reference_price)

[factors.params.precision]
bias_strength = 0.6         # Velocity attenuation when opposing trend direction
max_extrapolation_secs = 120.0  # Max seconds for precision filter prediction

[factors.params.precision.hinf]
gamma = 1.2                 # H-infinity disturbance attenuation (>1.0, lower = more robust)
process_noise = [0.005, 0.0, 0.0, 0.0005]  # 2x2 flattened [Q00, Q01, Q10, Q11]
measurement_noise = 0.1

[factors.params.order_flow]
window_secs = 300           # Lookback window for flow aggregation
flow_threshold = 0.6        # Min directional flow ratio to emit signal

[factors.params.whale]
min_amount_sol = 50.0       # Minimum trade size to qualify as whale
decay_secs = 600            # Whale signal decay half-life

[factors.params.cluster]
min_wallets = 3             # Min coordinated wallets for cluster signal
coordination_threshold = 0.5  # Min coordination score

[composition]
require_primary = true
amplification_cap = 1.3     # Max confidence boost from confirmation factors
correlation_warning_threshold = 0.7

[risk]
max_position_size = 1.0     # Per-position max (paper trading)
max_open_positions = 5
stop_loss_pct = -15.0       # -15% stop loss
take_profit_pct = 50.0      # +50% take profit
```

### 4.2 Parameter Rationale

| Parameter                  | Value     | Rationale                                                                                        |
| -------------------------- | --------- | ------------------------------------------------------------------------------------------------ |
| `warmup_ticks`             | 50        | UKF needs ~30 ticks for covariance convergence; 50 adds safety margin                            |
| UKF `process_noise`        | price-rel | Scaled by `initial_price^2` internally — works across assets at any price level                  |
| Particle `num_particles`   | 500       | 500 sufficient for regime probability; 1000 for production accuracy (2x slower)                  |
| Particle `measurement_var` | 0.002     | Adaptive: actual variance = `(reference_price * 0.002)^2`. At $84 SOL ≈ $0.168 → reasonable      |
| `bias_strength`            | 0.6       | At 0.6, precision velocity opposing trend is attenuated to 40% — strong directional conditioning |
| `max_extrapolation_secs`   | 120.0     | Precision filter predictions beyond 120s are unreliable; mean-reversion takes over               |
| H-inf `gamma`              | 1.2       | Near 1.0 = maximal robustness but slower tracking. 1.2 = good balance.                           |
| `stop_loss_pct`            | -15.0     | Wider than typical (10%) because HF signals can be noisy pre-warmup                              |
| `take_profit_pct`          | 50.0      | Asymmetric: let winners run. Mean-reversion suggests large moves revert partially                |
| `ttl_seconds`              | 300       | 5 minutes; long enough for multi-horizon validation                                              |

---

## 5. Standard Backtesting Process

### 5.1 Validation Order

Run backtests in this order. Each stage must pass before advancing:

```
Stage 1: Smoke Test (synthetic)
  → Verify pipeline runs, factors fire, no crashes
  ↓
Stage 2: Single-Scenario Baseline (SOL HF data)
  → Establish accuracy baseline on real data
  ↓
Stage 3: Multi-Scenario Stress Test
  → crash + ramp + sideways: verify no regressions
  ↓
Stage 4: Cross-Asset Validation
  → Different price scales (meme tokens, BTC, ETH)
  ↓
Stage 5: Parameter Sensitivity (optional)
  → Sweep key parameters to identify fragility
```

### 5.2 Stage 1: Smoke Test

**Purpose:** Verify the strategy config loads, pipeline runs, factors fire signals.

```bash
# Generate and replay crash scenario
cargo run -p lab -- --generate crash --steps 120 --token-mint SOL > /tmp/lab-replay/smoke.jsonl

STRATEGY_PATH=strategies/lab/hierarchical-test.toml \
  cargo run -p lab -- --replay /tmp/lab-replay/smoke.jsonl --output-json > /tmp/smoke-results.json
```

**Pass criteria:**

- No panics or errors
- `factors[].signals > 0` for enabled factors that match event types
- `summary.total_trades >= 0` (some trades expected but not required)
- No signals before `warmup_ticks` events

**Common failures:**

- "Unknown factor" in logs → factor name mismatch between TOML and `build_pipeline()` match arm
- Zero signals → factor doesn't consume the event types in the JSONL file
- Panics on first event → missing price initialization or division by zero

### 5.3 Stage 2: Baseline on Real Data

**Purpose:** Establish accuracy metrics on representative market data.

```bash
STRATEGY_PATH=strategies/lab/hierarchical-test.toml \
  cargo run --release -p lab -- \
    --replay /path/to/sol-hf-120min.jsonl \
    --output-json \
    --detail-log /tmp/baseline-detail.jsonl \
  > /tmp/baseline-results.json
```

**Extract key metrics:**

```bash
# Primary metric: Expected Value per tier and overall
jq '{
  overall_ev_bps: .overall_ev_bps,
  best_tier: .best_tier,
  best_tier_ev_bps: .best_tier_ev_bps,
  primary_metric: .primary_metric
}' /tmp/baseline-results.json

# Signal quality per tier
jq '.signal_quality' /tmp/baseline-results.json

# EV by tier × horizon
jq '.signal_tier_horizon' /tmp/baseline-results.json

# Direction accuracy per horizon (secondary)
jq '.factors[] | {
  name, direction_accuracy, mae,
  h300: .horizon_accuracy."300s".direction,
  h1800: .horizon_accuracy."1800s".direction,
  h3600: .horizon_accuracy."3600s".direction
}' /tmp/baseline-results.json

# Trade summary
jq '.summary' /tmp/baseline-results.json

# Expert weights
jq '.expert_weights' /tmp/baseline-results.json
```

**Record baseline** in a comparison table. All future changes must beat or match these numbers.

### 5.4 Stage 3: Multi-Scenario Stress Test

**Purpose:** Verify no regressions across market regimes.

```bash
for scenario in crash ramp sideways; do
  cargo run -p lab -- --generate $scenario --steps 200 --token-mint SOL \
    > /tmp/lab-replay/${scenario}.jsonl

  STRATEGY_PATH=strategies/lab/hierarchical-test.toml \
    cargo run --release -p lab -- \
      --replay /tmp/lab-replay/${scenario}.jsonl \
      --output-json \
    > /tmp/${scenario}-results.json
done
```

**Pass criteria per scenario:**

| Scenario | EV (best tier, bps) | Direction (300s) | Direction (1800s) | Win Rate | PnL |
| -------- | ------------------- | ---------------- | ----------------- | -------- | --- |
| crash    | > -10               | > 55%            | > 50%             | > 40%    | any |
| ramp     | > 5                 | > 55%            | > 50%             | > 50%    | > 0 |
| sideways | > -15               | > 50%            | > 50%             | any      | any |

These are minimum thresholds. Failing any indicates a regression. EV (Expected Value) is the primary metric, measured in basis points after 30bps round-trip costs.

### 5.5 Stage 4: Cross-Asset Validation

**Purpose:** Verify price-relative noise scaling works across price levels.

Test with assets at different price scales:

- High price ($80+): SOL
- Medium price ($1-10): typical DeFi tokens
- Low price ($0.001-0.01): meme tokens

**Key check:** Direction accuracy should not degrade significantly across price scales. If it does, filter noise parameters are not properly price-relative.

### 5.6 Stage 5: Parameter Sensitivity

**Purpose:** Identify which parameters are fragile (large accuracy change for small parameter change).

Sweep one parameter at a time while holding others fixed:

```bash
# Example: sweep warmup_ticks from 20 to 100
for warmup in 20 30 50 75 100; do
  # Create modified TOML with the swept parameter
  # Run backtest and record results
done
```

Key parameters to sweep:

- `warmup_ticks`: [20, 30, 50, 75, 100]
- `num_particles`: [200, 500, 1000, 2000]
- `gamma`: [1.05, 1.1, 1.2, 1.5, 2.0]
- `measurement_var`: [0.001, 0.002, 0.005, 0.01]
- `bias_strength`: [0.3, 0.5, 0.6, 0.8, 1.0]

**Output:** Table of accuracy vs parameter value. Ideal: smooth degradation with no cliff edges.

---

## 6. Output Metrics Reference

### 6.1 Text Output Sections

| Section                     | Content                                                                                            |
| --------------------------- | -------------------------------------------------------------------------------------------------- |
| Summary                     | Total trades, open/closed, win rate, realized/unrealized PnL                                       |
| Per-factor scorecard        | Signals, trades, win rate, PnL, direction accuracy, MAE                                            |
| **SIGNAL QUALITY ANALYSIS** | **Per-tier table: SignalTier / trades / EV (bps) / win rate / Sharpe / profit factor / best flag** |
| **EV BY TIER x HORIZON**    | **Cross-table of EV (bps) by SignalTier rows x horizon columns (300s/1800s/3600s)**                |
| **Overall EV summary**      | **Overall EV in bps, best tier name and EV**                                                       |
| Direction by horizon        | Direction accuracy bucketed by 300s/1800s/3600s (demoted, shown after signal quality)              |
| MAE by horizon x density    | Price error cross-tabulated by horizon and event density                                           |
| Calibration by horizon      | % of predictions within conformal bounds per horizon                                               |
| Convergence                 | Events needed for MAE to drop below 2%                                                             |
| Pending predictions         | Count of predictions without price data at horizon                                                 |

### 6.2 JSON Output Schema

```json
{
  "summary": {
    "total_trades": 45,
    "open": 5,
    "closed": 40,
    "winners": 25,
    "win_rate": 0.625,
    "realized_pnl": 3.45,
    "unrealized_pnl": -0.12,
    "total_pnl_sol": 3.33
  },
  "primary_metric": "ev_bps",
  "overall_ev_bps": 4.2,
  "best_tier": "NoiseAndDensity",
  "best_tier_ev_bps": 12.7,
  "signal_quality": [
    {
      "tier": "NoiseAndDensity",
      "trades": 18,
      "ev_bps": 12.7,
      "win_rate": 0.722,
      "sharpe": 1.34,
      "profit_factor": 2.1,
      "best": true
    },
    {
      "tier": "NoiseOnly",
      "trades": 22,
      "ev_bps": 3.5,
      "win_rate": 0.591,
      "sharpe": 0.82,
      "profit_factor": 1.4,
      "best": false
    },
    {
      "tier": "DensityOnly",
      "trades": 14,
      "ev_bps": -2.1,
      "win_rate": 0.5,
      "sharpe": -0.15,
      "profit_factor": 0.9,
      "best": false
    },
    {
      "tier": "Baseline",
      "trades": 10,
      "ev_bps": -8.3,
      "win_rate": 0.4,
      "sharpe": -0.62,
      "profit_factor": 0.6,
      "best": false
    }
  ],
  "signal_tier_horizon": {
    "NoiseAndDensity": { "300s": 15.2, "1800s": 11.8, "3600s": 9.4 },
    "NoiseOnly": { "300s": 5.1, "1800s": 2.9, "3600s": 1.2 },
    "DensityOnly": { "300s": -0.5, "1800s": -3.2, "3600s": -4.8 },
    "Baseline": { "300s": -5.1, "1800s": -9.0, "3600s": -12.3 }
  },
  "factors": [
    {
      "name": "hierarchical-filters",
      "signals": 156,
      "trades": 32,
      "win_rate": 0.6875,
      "pnl_sol": 2.892,
      "predictions": 128,
      "direction_accuracy": 0.725,
      "mae": 0.0182,
      "horizon_accuracy": {
        "300s": {
          "total": 52,
          "direction": 0.692,
          "mae": 0.0215,
          "calibration": 0.904
        },
        "1800s": {
          "total": 44,
          "direction": 0.636,
          "mae": 0.0334,
          "calibration": 0.862
        },
        "3600s": {
          "total": 32,
          "direction": 0.563,
          "mae": 0.0456,
          "calibration": 0.821
        }
      },
      "density_accuracy": {
        "low": { "total": 15, "direction": 0.8, "mae": 0.0132 },
        "medium": { "total": 89, "direction": 0.73, "mae": 0.0189 },
        "high": { "total": 24, "direction": 0.68, "mae": 0.0221 }
      },
      "convergence_events": 47
    }
  ],
  "expert_weights": [{ "expert": "hierarchical-filters", "weight": 0.62 }],
  "positions": [
    {
      "id": "...",
      "token_mint": "SOL",
      "entry_price": 101.6,
      "current_price": 102.3,
      "amount_sol": 1.0,
      "pnl_sol": 0.007,
      "pnl_pct": 0.69,
      "status": "Open",
      "stop_loss_pct": -15.0,
      "take_profit_pct": 50.0,
      "contributing_factors": ["hierarchical-filters"],
      "intended_price": 101.8,
      "fill_price": 101.6,
      "execution_slippage_bps": 20.0,
      "execution_cost_bps": 50.0,
      "execution_latency_ms": 50,
      "tx_signature": "paper-1771666522393",
      "execution_backend": "paper"
    }
  ]
}
```

### 6.3 Key Metrics Definitions

| Metric               | Formula                                                            | Good Value                        |
| -------------------- | ------------------------------------------------------------------ | --------------------------------- |
| `ev_bps`             | signed P&L per trade in basis points, after 30bps round-trip costs | > 0 overall, > 5 for best tier    |
| `direction_accuracy` | correct_direction / total_predictions                              | > 60% (300s), > 55% (1800s/3600s) |
| `mae`                | mean(\|predicted - actual\| / actual)                              | < 0.02 (2%)                       |
| `calibration`        | within_bounds / total_predictions                                  | > 90% (300s), > 80% (3600s)       |
| `sharpe`             | mean(EV) / std(EV) per tier                                        | > 1.0 for best tier               |
| `profit_factor`      | gross_profit / gross_loss per tier                                 | > 1.5 for best tier               |
| `convergence_events` | first prediction count where rolling MAE < 0.02                    | < 50                              |
| `win_rate`           | winning_trades / (winning + losing)                                | > 55%                             |

**Note:** `ev_bps` (Expected Value in basis points) is the **primary metric** as of the 2026-02-17 microstructure redesign. Direction accuracy is still tracked but is a secondary indicator.

### 6.4 Horizon Bucketing

Predictions are bucketed into horizon labels by `validate_at - created_at`:

| Range (seconds) | Label   |
| --------------- | ------- |
| 0-600           | `300s`  |
| 601-2400        | `1800s` |
| 2401+           | `3600s` |

**Note:** The 30s and 60s horizons were removed in the 2026-02-17 microstructure redesign. The shortest horizon is now 300s.

### 6.5 Event Density Labels

| Event Count | Label    |
| ----------- | -------- |
| 0-9         | `low`    |
| 10-100      | `medium` |
| 101+        | `high`   |

---

## 7. Detail Log Analysis

### 7.1 When to Use

Use `--detail-log` when:

- Debugging filter convergence issues
- Investigating why a specific trade was taken
- Visualizing filter state evolution over time
- Comparing UKF/Particle/H-inf estimates

### 7.2 Format

Each line is a JSON object with per-tick filter state:

```json
{
  "timestamp": 1700000000,
  "price": 84.52,
  "filtered_price": 84.49,
  "direction": 1.0,
  "trend_velocity": 0.0023,
  "trend_acceleration": 0.00001,
  "conditioned_velocity": 0.0021,
  "raw_velocity": 0.0019,
  "confidence": 0.65,
  "trend_confidence": 0.71,
  "trending_probability": 0.68,
  "regime": "Trending",
  "regime_change": false,
  "predictions": [
    { "horizon_secs": 300, "predicted_price": 84.45, "bounds": [83.9, 85.0] },
    { "horizon_secs": 1800, "predicted_price": 84.41, "bounds": [83.5, 85.32] },
    { "horizon_secs": 3600, "predicted_price": 84.38, "bounds": [83.2, 85.84] }
  ]
}
```

### 7.3 Analysis Commands

```bash
# Extract confidence evolution
jq '[.confidence]' /tmp/debug-filters.jsonl | head -100

# Find regime changes
jq 'select(.regime_change == true) | {timestamp, regime, confidence}' /tmp/debug-filters.jsonl

# Check prediction spread for 300s horizon
jq '.predictions[] | select(.horizon_secs == 300) | .predicted_price' /tmp/debug-filters.jsonl

# Filter convergence: plot filtered_price vs raw price
jq '{ts: .timestamp, raw: .price, filtered: .filtered_price, diff: (.filtered_price - .price)}' /tmp/debug-filters.jsonl
```

---

## 8. Prediction Validation Pipeline

### 8.1 Recording Flow

```
Factor emits AlphaSignal with predictions[]
  ↓
consumers.rs: For each HorizonPrediction
  ↓
Derive direction per-horizon:
  predicted_price > entry_price → Buy
  predicted_price < entry_price → Sell
  predicted_price == entry_price → Hold
  ↓
Create PredictionRecord {
  id, factor_name, token_mint, direction,
  predicted_price, prediction_bounds,
  entry_price (current price at signal time),
  created_at (virtual timestamp),
  validate_at (created_at + horizon_secs),
  event_count (incremented per token event),
  horizon_secs
}
  ↓
prediction_store.record(record)
```

### 8.2 Validation Flow

```
On each replay event at timestamp T:
  ↓
prediction_store.due_for_validation(T)
  → Returns all records where validate_at <= T
  (sorted by validate_at for O(k) retrieval)
  ↓
For each due prediction:
  ↓
Lookup actual_price at validate_at timestamp
  → Binary search in price_history (O(log n))
  → Fallback: blackboard current price
  → If >3600s old with no price: expire
  ↓
PredictionStore::validate(prediction, actual_price)
  → direction_correct: actual moved in predicted direction?
  → price_error: |predicted - actual| / actual (relative)
  → within_bounds: actual within conformal bounds?
  ↓
Feed back to 3 systems:
  1. ConformalWrapper.record_error(predicted, actual)
     → Sliding window of absolute errors for bound calibration
  2. ExpertAggregator.update_weights([(factor, predicted)], actual)
     → Exponential weight decay: w *= exp(-η * loss)
  3. AttributionTracker.record_prediction_result(attribution)
     → Bucketed by horizon × density for scorecard
```

### 8.3 Final Sweep

After all replay events, a final validation sweep runs at `max_timestamp + 3600` to catch all remaining predictions (including 3600s horizon predictions from the last signals).

### 8.4 Critical Invariant: Per-Horizon Direction

Direction must be derived **per horizon** from `predicted_price vs entry_price`, NOT from the signal's overall direction. The signal direction reflects short-term trend. Mean-reversion predictions at 300s/3600s may have the **opposite** direction. Using the signal's overall direction for all horizons will report ~50% accuracy for longer horizons (random).

---

## 9. Interpreting Results

### 9.1 Healthy Output Indicators

- **Overall EV > 0 bps**: Strategy is net profitable after costs
- **Best tier EV > 5 bps**: At least one SignalTier has clear edge
- **Best tier is `NoiseAndDensity`**: Strongest signals come from innovation spike + flow density convergence
- **300s direction > 60%**: Short-term microstructure signals are directionally accurate
- **1800s direction > 55%**: Medium-term predictions are effective
- **MAE < 2%**: Predictions are calibrated within reasonable bounds
- **Calibration > 85%**: Conformal bounds contain actual price most of the time
- **Convergence < 50**: Filter converges within 50 events
- **No signals before warmup**: Check that `convergence_events >= warmup_ticks`

### 9.2 Warning Signs

| Symptom                         | Likely Cause                                         | Fix                                                          |
| ------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------ |
| Overall EV < -10 bps            | Costs overwhelm signal; insufficient edge            | Check signal quality tiers; filter to `NoiseAndDensity` only |
| Best tier EV < 0 bps            | No tier has edge after costs                         | Review microstructure indicators; check data quality         |
| All tiers have similar EV       | SignalTier classification not discriminating         | Check innovation spike + flow density thresholds             |
| 300s direction < 55%            | Microstructure signals not tracking; noise too high  | Check `order_flow`, `whale`, `cluster` params                |
| 1800s/3600s direction ≈ 50%     | Direction derived from signal instead of per-horizon | Check `consumers.rs` per-horizon derivation                  |
| All horizons identical accuracy | All predictions using same direction                 | Per-horizon direction bug (Section 8.4)                      |
| MAE > 5%                        | Filter diverged or predictions at wrong scale        | Check price-relative noise scaling                           |
| Calibration < 70%               | Conformal bounds too tight                           | Increase `coverage` in ConformalConfig                       |
| Convergence > 100               | Warmup too short or filter slow to converge          | Increase `warmup_ticks`                                      |
| Zero trades on real data        | should_trade gate rejecting all signals              | Check flow/whale/cluster/price signals and confidence > 0.15 |
| Signals at tick 0               | Warmup gate missing                                  | Check `if !gen.is_warmed_up() return None`                   |

### 9.3 Comparing Runs

Always compare against the established baseline. Format results as:

```
| Metric          | Baseline | Current | Delta   | Target   |
| --------------- | -------- | ------- | ------- | -------- |
| Overall EV bps  | ?.?      | ?.?     | ±?.?    | > 0      |
| Best tier EV    | ?.?      | ?.?     | ±?.?    | > 5      |
| Best tier       | ???      | ???     | —       | NoiseAnd |
| Dir 300s        | ?.?%     | ?.?%    | ±?.?%   | > 60%    |
| Dir 1800s       | ?.?%     | ?.?%    | ±?.?%   | > 55%    |
| Dir 3600s       | ?.?%     | ?.?%    | ±?.?%   | > 55%    |
| MAE             | ?.???    | ?.???   | ±?.???  | < 0.02   |
```

Previous baseline (SOL 24h dense, 1895 events, hierarchical-test-v3, 2026-02-16, **historical — uses old horizons**):

| Horizon | Direction | MAE   | Calibration |
| ------- | --------- | ----- | ----------- |
| 30s     | 63.6%     | 1.08% | 93.0%       |
| 60s     | 61.3%     | 1.11% | 92.9%       |
| 300s    | 69.8%     | 1.25% | 92.5%       |
| 3600s   | 66.6%     | 1.44% | 91.6%       |
| Overall | 65.3%     | 1.22% | --          |

**Note:** The above baseline uses the pre-2026-02-17 horizon set [30s, 60s, 300s, 3600s] and direction accuracy as the primary metric. It is preserved for historical reference. New baselines should use the current horizon set [300s, 1800s, 3600s] and EV (bps) as the primary metric.

---

## 10. Troubleshooting

### 10.1 "Replay Produces No Trades"

1. Check event types match factor requirements (Section 2.1)
2. Check strategy has `enabled = true` and correct `role`
3. Run with `RUST_LOG=debug` — look for "warmup not complete" messages
4. Synthetic data only has `price` + `ofi` events

### 10.2 "Pending Predictions Still Pending"

Predictions require price data at the validation timestamp. If the JSONL file ends before the prediction horizon expires, they remain pending. The final sweep at `max_ts + 3600` will attempt validation, but without price data they are counted as pending.

**Fix:** Ensure your JSONL file has price events extending at least 3600s beyond the last signal-producing event.

### 10.3 "EV or Direction Accuracy Suddenly Drops"

If EV or direction accuracy drops after code changes:

1. Check that per-horizon direction derivation in `consumers.rs` is intact
2. Check warmup gate in `lib.rs`: `if !gen.is_warmed_up() { return None; }`
3. Check that the `should_trade` gate is intact: `(flow_signal || whale_signal || cluster_signal || price_signal) && confidence > 0.15`
4. Check SignalTier classification thresholds (innovation spike + flow density)
5. Run detail log and inspect filter state around the time of dropped accuracy
6. Compare signal_quality tiers — a regression in `NoiseAndDensity` tier EV is more concerning than `Baseline` tier

### 10.4 "Results Differ Between Debug and Release Mode"

Floating-point behavior may differ slightly between debug (no optimizations) and release (with optimizations). Use release mode for all comparative benchmarks to ensure consistency.

---

## Appendix A: Data File Locations

| Path                                    | Purpose                              |
| --------------------------------------- | ------------------------------------ |
| `/tmp/lab-replay/`                      | Standard replay file directory (MCP) |
| `data/lab-events.jsonl`                 | Live event store output              |
| `strategies/lab/`                       | Lab strategy TOML files              |
| `strategies/lab/hierarchical-test.toml` | Current primary test strategy        |

## Appendix B: Quick Reference Card

```bash
# ─── GENERATE ───
cargo run -p lab -- --generate crash --steps 120 --token-mint SOL > crash.jsonl

# ─── REPLAY (TEXT) ───
STRATEGY_PATH=strategies/lab/hierarchical-test.toml \
  cargo run -p lab -- --replay crash.jsonl

# ─── REPLAY (JSON) ───
STRATEGY_PATH=strategies/lab/hierarchical-test.toml \
  cargo run --release -p lab -- --replay data.jsonl --output-json > results.json

# ─── REPLAY + DEBUG ───
STRATEGY_PATH=strategies/lab/hierarchical-test.toml \
  cargo run --release -p lab -- --replay data.jsonl --output-json \
  --detail-log /tmp/debug.jsonl > results.json

# ─── EXTRACT METRICS ───
jq '{overall_ev_bps, best_tier, best_tier_ev_bps}' results.json
jq '.signal_quality' results.json
jq '.signal_tier_horizon' results.json
jq '.factors[].horizon_accuracy' results.json
jq '.summary' results.json

# ─── COMPARE HORIZONS ───
jq '.factors[] | {name, h300: .horizon_accuracy."300s".direction, h1800: .horizon_accuracy."1800s".direction, h3600: .horizon_accuracy."3600s".direction}' results.json
```
