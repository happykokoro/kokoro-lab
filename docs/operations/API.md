# Lab / Engine API Documentation

Base URL: Lab `http://localhost:4100`, Platform gateway `http://localhost:4000`

The Lab and Engine applications share core pipeline logic. Lab exposes REST+gRPC. Engine exposes gRPC only (accessed via Platform gateway). Platform handles auth, billing, and tier gates.

> All API responses use typed Rust structs defined in `apps/lab/src/api/responses/` with `#[derive(Serialize)]`. Key response types are annotated with `#[typeshare]` for automatic TypeScript type generation via `scripts/generate-types.sh`.

---

## Health & Mode

### GET /health

Returns service health status.

**Response:**

```json
{ "status": "ok", "service": "lab" }
```

### GET /api/mode

Returns current application mode.

**Response:**

```json
{ "mode": "lab", "lab_mode": "PaperTrading" }
```

---

## Signals

### GET /api/signals

Returns all active signals.

**Response:**

```json
{
  "signals": [...],
  "count": 12
}
```

### GET /api/signals/pending

Returns signals awaiting manual approval.

**Response:**

```json
{
  "pending": [...],
  "count": 3
}
```

### POST /api/signals/{id}/approve

Approve a pending signal for execution.

**Response (200):**

```json
{ "approved": true, "signal": { ... } }
```

**Error:** `404` — Signal not found.

---

## Positions

### GET /api/positions

Returns all positions (open and closed). Each position includes execution tracking fields when the trade was executed through the `ExecutionPipeline` (non-null for pipeline trades, null for legacy paper trades). The optional `direction` field (one of `"long"`, `"short"`, `"flat"`, or `null`) indicates the trade direction set at position creation.

**Response:**

```json
{
  "positions": [
    {
      "id": "uuid-...",
      "token_mint": "SOL",
      "entry_price": 101.6,
      "current_price": 102.3,
      "amount_sol": 1.0,
      "pnl_sol": 0.007,
      "pnl_pct": 0.69,
      "status": "Open",
      "contributing_factors": ["hierarchical-filters"],
      "intended_price": 101.8,
      "fill_price": 101.6,
      "execution_slippage_bps": 20.0,
      "execution_cost_bps": 50.0,
      "execution_latency_ms": 50,
      "tx_signature": "paper-1771666522393",
      "execution_backend": "paper",
      "direction": "long"
    }
  ],
  "count": 8
}
```

### GET /api/positions/summary

Returns portfolio summary.

**Response:**

```json
{
  "open_positions": 3,
  "closed_positions": 12,
  "total_positions": 15,
  "total_pnl_sol": 2.3,
  "total_deployed_sol": 4.5,
  "total_realized_pnl": 1.8,
  "total_unrealized_pnl": 0.5,
  "win_rate": 0.67
}
```

---

## Factors & Attribution

### GET /api/factors

Returns all factors from the current strategy with their scorecards.

**Response:**

```json
{
  "factors": [
    {
      "name": "swap-momentum",
      "enabled": true,
      "role": "primary",
      "weight": 1.0,
      "scorecard": {
        "factor_name": "swap-momentum",
        "winning_trades": 8,
        "losing_trades": 3,
        "total_pnl_sol": 1.5,
        "predictions_made": 47,
        "directional_accuracy": 0.68
      }
    }
  ]
}
```

### GET /api/factors/{name}/scorecard

Returns full P&L scorecard for a specific factor.

**Response (200):**

```json
{ "scorecard": { ... } }
```

**Error:** `404` — Factor not found.

### GET /api/factors/{name}/accuracy

Returns prediction accuracy metrics for a specific factor.

**Response (200):**

```json
{
  "factor": "swap-momentum",
  "predictions_made": 47,
  "directional_accuracy": 0.68,
  "mae": 2.3,
  "rmse": 3.1,
  "calibration": 0.91,
  "predictions_correct_direction": 32,
  "predictions_within_bounds": 43
}
```

**Error:** `404` — Factor not found.

---

## Prediction Engine

### GET /api/predictions

Returns pending predictions awaiting validation.

**Response:**

```json
{
  "predictions": [
    {
      "id": "uuid-123",
      "factor_name": "swap-momentum",
      "token_mint": "SOL",
      "direction": "Buy",
      "predicted_price": 105.2,
      "prediction_bounds": [100.0, 110.5],
      "entry_price": 100.0,
      "created_at": 1707944800,
      "validate_at": 1707948400
    }
  ],
  "count": 1
}
```

### GET /api/predictions/results

Returns prediction accuracy summary per factor (only factors with predictions).

**Response:**

```json
{
  "results": [
    {
      "factor": "swap-momentum",
      "predictions_made": 47,
      "directional_accuracy": 0.68,
      "mae": 2.3,
      "rmse": 3.1,
      "calibration": 0.91
    }
  ],
  "count": 1
}
```

### GET /api/experts/weights

Returns expert aggregator hedge weights (online learning algorithm that tracks which filters are most accurate).

**Response:**

```json
{
  "experts": [
    { "expert": "swap-momentum", "weight": 0.35 },
    { "expert": "enhanced", "weight": 0.28 },
    { "expert": "price-trend", "weight": 0.22 }
  ],
  "count": 3
}
```

---

## Correlation

### GET /api/correlation

Returns pairwise factor correlation matrices for all tokens with data.

**Response:**

```json
{
  "matrices": [
    {
      "token_mint": "SOL",
      "entries": [
        {
          "factor_a": "swap-momentum",
          "factor_b": "price-trend",
          "correlation": 0.45
        }
      ]
    }
  ]
}
```

---

## Decision Traces

### GET /api/traces

Returns the 50 most recent decision traces (full audit trail of composition + risk decisions).

**Response:**

```json
{
  "traces": [...],
  "count": 50
}
```

---

## Strategy

### GET /api/strategy

Returns the current strategy configuration and file path.

**Response:**

```json
{
  "strategy": { "metadata": { "name": "solo-swap-test-v1" }, "factors": [...], ... },
  "path": "strategies/lab/solo-swap-test.toml"
}
```

### POST /api/strategy/reload

Hot-reload strategy from disk (Lab only). Re-reads the TOML file, re-validates, and updates the pipeline.

**Response (200):**

```json
{ "reloaded": true, "strategy": "solo-swap-test-v1" }
```

**Errors:**

- `400` — Invalid strategy TOML
- `500` — Failed to read file

---

## Events

### GET /api/events

Returns the 100 most recent events from the append-only event log.

**Response:**

```json
{
  "events": [...],
  "count": 100
}
```

---

## Wallets

### GET /api/tracked-wallets

Returns all tracked wallets.

**Response:**

```json
{
  "wallets": [...],
  "count": 15
}
```

---

## Execution

### GET /api/execution/config

Returns execution pipeline configuration.

**Response:**

```json
{
  "config": {
    "slippage_model": "percentage",
    "max_slippage_bps": 100,
    "fee_bps": 30,
    "latency_ms": 50
  },
  "backend": "paper",
  "note": null
}
```

### POST /api/execution/reload

Reload execution config from disk.

**Response (200):**

```json
{ "reloaded": true, "note": null }
```

### GET /api/execution/history

Returns execution history with summary.

**Response:**

```json
{
  "orders": [
    {
      "order_id": "uuid-...",
      "timestamp": 1707944800,
      "token_mint": "SOL",
      "direction": "Buy",
      "intended_price": 101.8,
      "fill_price": 101.6,
      "slippage_bps": 20.0,
      "total_cost_bps": 50.0,
      "fill_quality": 0.98,
      "latency_ms": 50,
      "tx_signature": "paper-1771666522393",
      "status": "Filled",
      "sized_amount_sol": 1.0,
      "backend": "paper"
    }
  ],
  "count": 5,
  "summary": {
    "avg_slippage_bps": 18.5,
    "avg_latency_ms": 48.0,
    "avg_fill_quality": 0.97,
    "total_executed": 5,
    "total_cost_bps": 250.0
  }
}
```

---

## Microstructure

### GET /api/microstructure/state

Returns microstructure indicators (order flow, whales, clusters, convergence, momentum consensus).

**Response:**

```json
{
  "order_flow": {
    "buy_volume": 12500.0,
    "sell_volume": 9800.0,
    "net_flow": 2700.0,
    "flow_direction": 1.0
  },
  "whales": {
    "active_whales": 2,
    "dominant_direction": "Buy",
    "whale_volume_ratio": 0.35
  },
  "clusters": {
    "active_clusters": 3,
    "coordinated_direction": "Buy",
    "cluster_confidence": 0.72
  },
  "convergence": {
    "model_stress": 0.12,
    "spectral_magnitude": 2.1,
    "gate_blocked": false
  },
  "momentum_consensus": {
    "short_term": 0.6,
    "medium_term": 0.4,
    "long_term": 0.2,
    "consensus_direction": "Buy"
  }
}
```

---

## Chart Data

### GET /api/price-history

Returns OHLCV candles collected during replay.

**Response:**

```json
{
  "candles": [
    {
      "time": 1707944800,
      "open": 101.0,
      "high": 102.5,
      "low": 100.8,
      "close": 102.3,
      "volume": 5400.0
    }
  ]
}
```

### GET /api/equity-curve

Returns equity curve points.

**Response:**

```json
{
  "points": [
    { "timestamp": 1707944800, "equity": 10.0 },
    { "timestamp": 1707945400, "equity": 10.15 }
  ]
}
```

---

## Backtest

### GET /api/backtest/scenarios

Lists available synthetic scenarios.

**Response:**

```json
{
  "scenarios": [
    {
      "name": "crash",
      "default_steps": 120,
      "description": "Ramp up 25% then crash 60% — tests drawdown handling"
    },
    {
      "name": "ramp",
      "default_steps": 120,
      "description": "Steady 150% uptrend — tests trend-following factors"
    },
    {
      "name": "sideways",
      "default_steps": 120,
      "description": "Oscillating ±5% — tests mean-reversion and noise filtering"
    }
  ]
}
```

### POST /api/backtest

Run a backtest with a scenario. Provide either `scenario` (generates synthetic data) or `file_path` (uses existing JSONL file within `/tmp/lab-replay/`).

**Request:**

```json
{
  "scenario": "crash",
  "token_mint": "SOL",
  "steps": 120
}
```

**Response (200):** Full replay results (positions, signals, metrics, equity curve).

**Errors:**

- `400` — Missing scenario/file_path or invalid scenario name
- `403` — file_path outside allowed directory
- `500` — Replay or state initialization failure

---

## Diagnostics

### GET /api/diagnostics/filter-state

Returns H-infinity filter state for each layer (fast/medium/slow) with P-matrix, innovation, gain, reference price, and precision tracking.

**Response:**

```json
{
  "layers": [
    {
      "name": "fast",
      "state": [102.3, 0.05],
      "p_matrix": [0.01, 0.0, 0.0, 0.01],
      "innovation": 0.12,
      "innovation_variance": 0.04,
      "gain": [0.8, 0.1],
      "r_effective": 0.05,
      "reference_price": 100.0,
      "gated": false,
      "inflated": false
    },
    {
      "name": "medium",
      "state": [102.1, 0.02],
      "p_matrix": [0.02, 0.0, 0.0, 0.02],
      "innovation": 0.08,
      "innovation_variance": 0.03,
      "gain": [0.6, 0.05],
      "r_effective": 0.08,
      "reference_price": 100.0,
      "gated": false,
      "inflated": false
    },
    {
      "name": "slow",
      "state": [101.9, 0.01],
      "p_matrix": [0.03, 0.0, 0.0, 0.03],
      "innovation": 0.05,
      "innovation_variance": 0.02,
      "gain": [0.4, 0.02],
      "r_effective": 0.12,
      "reference_price": 100.0,
      "gated": false,
      "inflated": false
    }
  ],
  "precision_active": false,
  "precision_ticks_remaining": 0,
  "precision_trigger": null
}
```

### GET /api/diagnostics/confidence

Returns confidence breakdown with all components.

**Response:**

```json
{
  "total_confidence": 0.72,
  "filter_confidence": 0.85,
  "components": [
    { "name": "filter_agreement", "value": 0.9 },
    { "name": "innovation_stability", "value": 0.85 },
    { "name": "regime_clarity", "value": 0.7 },
    { "name": "prediction_calibration", "value": 0.65 },
    { "name": "flow_confirmation", "value": 0.8 },
    { "name": "whale_alignment", "value": 0.5 },
    { "name": "cluster_support", "value": 0.6 }
  ]
}
```

### GET /api/diagnostics/predictions

Returns prediction internals for all horizons with drift, reversion, damping, uncertainty, conformal bands, and Hurst exponent.

**Response:**

```json
{
  "horizons": [
    {
      "horizon_secs": 300,
      "branch": "short_term",
      "predicted_price": 102.8,
      "drift": 0.002,
      "reversion_factor": 0.15,
      "damping": 0.95,
      "filter_uncertainty": 0.04,
      "conformal_low": 101.5,
      "conformal_high": 104.1,
      "hurst_exponent": 0.55,
      "prediction_source": "microstructure"
    },
    {
      "horizon_secs": 1800,
      "branch": "long_term",
      "predicted_price": 103.5,
      "drift": 0.005,
      "reversion_factor": 0.3,
      "damping": 0.9,
      "filter_uncertainty": 0.08,
      "conformal_low": 100.2,
      "conformal_high": 106.8,
      "hurst_exponent": 0.52,
      "prediction_source": "statistical"
    },
    {
      "horizon_secs": 3600,
      "branch": "long_term",
      "predicted_price": 104.1,
      "drift": 0.008,
      "reversion_factor": 0.4,
      "damping": 0.85,
      "filter_uncertainty": 0.12,
      "conformal_low": 99.0,
      "conformal_high": 109.2,
      "hurst_exponent": 0.48,
      "prediction_source": "statistical"
    }
  ]
}
```

### GET /api/diagnostics/convergence-history

Returns convergence gate event history (model stress, spectral magnitude, gate blocked status).

**Response:**

```json
{
  "events": [
    {
      "timestamp": 1707944800,
      "model_stress": 0.12,
      "spectral_magnitude": 2.1,
      "gate_blocked": false,
      "signals_suppressed": 0
    },
    {
      "timestamp": 1707944860,
      "model_stress": 0.45,
      "spectral_magnitude": 7.3,
      "gate_blocked": true,
      "signals_suppressed": 3
    }
  ],
  "count": 2
}
```

---

## Metrics

### GET /api/metrics

Returns system metric counters.

**Response:**

```json
{
  "signals_count": 120,
  "pending_count": 3,
  "positions_count": 18,
  "events_count": 500,
  "traces_count": 200
}
```

### GET /metrics

Returns Prometheus-format metrics (`text/plain`).

Key metrics:

- `app_signals_generated_total` — Total signals generated
- `app_positions_open` — Currently open positions
- `app_total_pnl_sol` — Total PnL in SOL
- `app_realized_pnl_sol` — Realized PnL
- `app_unrealized_pnl_sol` — Unrealized PnL
- `app_win_rate` — Win rate across closed positions
- `app_deployed_sol` — Total SOL deployed
- `app_factor_win_rate{factor="..."}` — Per-factor win rate
- `app_factor_pnl_sol{factor="..."}` — Per-factor PnL
- `app_factor_signals_total{factor="..."}` — Per-factor signal count

---

## Environment Variables

| Variable           | Default                              | Description                        |
| ------------------ | ------------------------------------ | ---------------------------------- |
| `STRATEGY_PATH`    | `strategies/lab/solo-swap-test.toml` | Path to the strategy TOML file     |
| `PORT`             | `4100`                               | HTTP server port (Lab default)     |
| `REDIS_URL`        | `redis://127.0.0.1:6379`             | Redis connection URL               |
| `EVENT_STORE_PATH` | `data/lab-events.jsonl`              | Path for the append-only event log |
| `RUST_LOG`         | `info`                               | Log level filter                   |
