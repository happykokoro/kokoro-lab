# Strategy Configuration Guide

Strategy files are TOML configs in `strategies/`. Each application tier has its own directory:

- `strategies/lab/` -- experimental strategies with hot-reload
- `strategies/engine/` -- frozen production strategies

## Example: `strategies/lab/solo-swap-test.toml`

```toml
[metadata]
name = "solo-swap-test-v1"
description = "Testing swap-momentum factor in isolation on SOL pairs"

[[factors]]
name = "swap-momentum"
enabled = true
scope = ["SOL/*"]
role = "primary"
weight = 1.0
ttl_seconds = 120
circuit_breaker_consecutive_losses = 5
risk_budget_pct = 100.0

[[factors]]
name = "order-flow"
enabled = true
scope = ["SOL/*"]
role = "observer"
weight = 0.5
ttl_seconds = 120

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
correlation_warning_threshold = 0.7

[risk]
max_position_size = 1.0
max_open_positions = 3
stop_loss_pct = -15.0
take_profit_pct = 50.0
```

## Field Reference

### `[metadata]`

| Field         | Type   | Description                                              |
| ------------- | ------ | -------------------------------------------------------- |
| `name`        | string | Unique strategy identifier. Logged in traces and events. |
| `description` | string | Human-readable description.                              |

### `[[factors]]`

Each `[[factors]]` entry configures one factor in the pipeline.

| Field                                | Type     | Default    | Description                                                                                       |
| ------------------------------------ | -------- | ---------- | ------------------------------------------------------------------------------------------------- |
| `name`                               | string   | required   | Must match a registered factor name (e.g. `swap-momentum`, `order-flow`, `hierarchical-filters`). |
| `enabled`                            | bool     | required   | Whether to load this factor into the pipeline.                                                    |
| `scope`                              | string[] | `[]` (all) | Token pair filter. `["SOL/*"]` matches any SOL pair. Empty means all tokens.                      |
| `role`                               | string   | required   | One of: `primary`, `confirmation`, `filter`, `observer`.                                          |
| `weight`                             | f64      | `1.0`      | Weight in confidence aggregation. Higher = more influence.                                        |
| `ttl_seconds`                        | u64      | `120`      | Signal time-to-live. Expired signals are ignored by the composer.                                 |
| `circuit_breaker_consecutive_losses` | u32      | none       | Override per-factor circuit breaker threshold.                                                    |
| `risk_budget_pct`                    | f64      | none       | Percentage of total risk budget allocated to this factor.                                         |
| `params`                             | object   | `{}`       | Factor-specific parameters (JSON object). Passed to factor constructor.                           |

### Role Semantics

| Role           | Behavior                                                                                                                                                                               |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `primary`      | Can initiate trades. At least one primary must fire for a composed signal to be produced (when `require_primary = true`). Multiple primaries are aggregated by weighted confidence.    |
| `confirmation` | Boosts a primary signal's confidence if direction matches. Each confirmation adds up to 20% _ weight _ decayed_confidence, capped by `amplification_cap - 1.0`. Cannot initiate alone. |
| `filter`       | Veto power. If a filter emits a signal opposing the primary direction, the composed signal is vetoed (confidence set to 0, `vetoed_by` populated). Cannot create or boost.             |
| `observer`     | Paper-testing only. Runs through the pipeline and produces signals, but they are separated from the composition result. Used to evaluate new factors without risk.                     |

### `[composition]`

| Field                           | Type | Default | Description                                                         |
| ------------------------------- | ---- | ------- | ------------------------------------------------------------------- |
| `require_primary`               | bool | `true`  | If true, at least one Primary factor must fire to produce a signal. |
| `amplification_cap`             | f64  | `1.2`   | Maximum multiplier from confirmations. `1.2` means max 20% boost.   |
| `correlation_warning_threshold` | f64  | `0.7`   | Log a warning when pairwise factor correlation exceeds this.        |

### `[risk]`

| Field                | Type | Default | Description                                                                  |
| -------------------- | ---- | ------- | ---------------------------------------------------------------------------- |
| `max_position_size`  | f64  | `1.0`   | Maximum position size per trade.                                             |
| `max_open_positions` | u32  | `3`     | Maximum concurrent open positions.                                           |
| `stop_loss_pct`      | f64  | `-15.0` | Stop loss percentage (negative). Strategy uses whole numbers (-15.0 = -15%). |
| `take_profit_pct`    | f64  | `50.0`  | Take profit percentage (positive).                                           |

## Composition Rules

1. Pipeline runs all enabled factors sequentially against each `FactorInput`.
2. Signals are categorized by role: Primary, Confirmation, Filter, Observer.
3. Primaries are aggregated: direction determined by weighted buy vs sell confidence.
4. Confirmations boost base confidence if they agree with primary direction.
5. Filters veto if they oppose primary direction.
6. Observers are returned separately (never affect the composed signal).
7. Strategy validation requires at least one enabled factor, and at least one primary if `require_primary` is true.

## Composition Processing Order

Factors are processed in role order: Primary (0) -> Confirmation (1) -> Filter (2) -> Observer (3). This is enforced by `Strategy::enabled_factors_ordered()`.

## Strategy Hot-Reload

In Lab mode, strategies can be reloaded at runtime without restarting:

```
POST /api/strategy/reload
```

This re-reads the strategy TOML file from disk, re-validates it, rebuilds the pipeline with the new factor configuration, and updates the composer. The path is set by `STRATEGY_PATH` env var (default: `strategies/lab/solo-swap-test.toml`).

Engine mode uses a frozen strategy -- no hot-reload endpoint is exposed.

## Replay-Specific Strategies

When designing strategies for replay mode testing, consider:

1. **Auto-execution**: Replay mode enables auto-execution for paper trading. Signals bypass the approval queue and execute immediately.
2. **Shorter TTLs**: Use shorter `ttl_seconds` (30-60s) since replay events arrive in rapid succession.
3. **Looser risk limits**: For initial testing, use wider stop-loss/take-profit ranges to observe factor behavior before tightening.
4. **Observer-heavy**: Enable multiple factors as `observer` to compare their performance without affecting trades.

### Example: `strategies/lab/replay-test.toml`

```toml
[metadata]
name = "replay-test-v1"
description = "Multi-factor strategy for replay mode testing"

[[factors]]
name = "swap-momentum"
enabled = true
scope = []
role = "primary"
weight = 1.0
ttl_seconds = 60

[[factors]]
name = "price-trend"
enabled = true
scope = []
role = "confirmation"
weight = 0.8
ttl_seconds = 60

[[factors]]
name = "order-flow"
enabled = true
scope = []
role = "confirmation"
weight = 0.6
ttl_seconds = 45

[[factors]]
name = "depth-quality"
enabled = true
scope = []
role = "filter"
weight = 1.0
ttl_seconds = 30

[[factors]]
name = "hawkes"
enabled = true
scope = []
role = "observer"
weight = 0.5
ttl_seconds = 60

[[factors]]
name = "amm-state"
enabled = true
scope = []
role = "observer"
weight = 0.5
ttl_seconds = 60

[composition]
require_primary = true
amplification_cap = 1.3
correlation_warning_threshold = 0.7

[risk]
max_position_size = 1.0
max_open_positions = 5
stop_loss_pct = -20.0
take_profit_pct = 40.0
```

Usage:

```bash
# Generate and replay
cargo run -p lab -- --generate crash --steps 120 --token-mint SOL > crash.jsonl
STRATEGY_PATH=strategies/lab/replay-test.toml cargo run -p lab -- --replay crash.jsonl --output-json
```

### Example: `strategies/lab/hierarchical-test.toml`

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

[factors.params]
warmup_ticks = 50

[factors.params.trend.particle]
num_particles = 500

[composition]
require_primary = true
amplification_cap = 1.3
correlation_warning_threshold = 0.7

[risk]
max_position_size = 1.0
max_open_positions = 5
stop_loss_pct = -15.0
take_profit_pct = 50.0
```

## Environment Variables

| Variable           | Default                                                                                       | Description                         |
| ------------------ | --------------------------------------------------------------------------------------------- | ----------------------------------- |
| `STRATEGY_PATH`    | `strategies/lab/solo-swap-test.toml` (lab) or `strategies/engine/production-v1.toml` (engine) | Path to the strategy TOML file.     |
| `PORT`             | `4000`                                                                                        | HTTP server port.                   |
| `REDIS_URL`        | `redis://127.0.0.1:6379`                                                                      | Redis connection URL.               |
| `EVENT_STORE_PATH` | `data/lab-events.jsonl`                                                                       | Path for the append-only event log. |
