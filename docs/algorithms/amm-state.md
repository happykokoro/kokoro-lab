# AMM State

## Purpose

Detects LP repositioning and liquidity density imbalances in AMM pools. Sophisticated LPs repositioning their liquidity is a directional conviction signal; thin liquidity zones ahead indicate potential for large price moves.

## Algorithm

Two sub-signals from pool tick data:

### 1. LP Repositioning Detection

Compares directional liquidity distribution between consecutive snapshots:

```
shift = current_ratio - prev_ratio
where ratio = liquidity_ahead / total_liquidity
```

Signal if `|shift| > reposition_threshold`:

- Positive shift (LPs moved liquidity upward) → Buy
- Negative shift (LPs moved liquidity downward) → Sell
- Confidence: `(|shift| / threshold).min(1.0) × 0.7`

### 2. Liquidity Density Imbalance

Compares liquidity ahead vs behind current tick:

```
ratio = ahead / behind (or behind / ahead)
```

Signal if ratio > imbalance_threshold:

- Thick ahead, thin behind → Buy (price supported)
- Thin ahead, thick behind → Sell (bearish structure)
- Confidence: `((ratio - threshold) / threshold).min(1.0) × 0.5`

Repositioning signals take priority over density signals.

## Parameters

| Parameter                | Type | Default | Description                                      |
| ------------------------ | ---- | ------- | ------------------------------------------------ |
| `reposition_threshold`   | f64  | 0.1     | Minimum liquidity distribution shift to signal   |
| `density_lookback_ticks` | u32  | 50      | Tick range for directional liquidity calculation |
| `imbalance_threshold`    | f64  | 2.0     | Ahead/behind ratio threshold for density signal  |
| `ttl_seconds`            | u64  | 120     | Signal time-to-live                              |

## Signal Behavior

- **Buy**: LPs shifted liquidity upward OR thick liquidity ahead supporting price
- **Sell**: LPs shifted liquidity downward OR thin liquidity ahead
- **No signal**: Stable distribution, insufficient data, or no significant imbalance
- **Warmup**: >= 2 pool state snapshots (need previous for comparison)

## Configuration

```toml
[[factors]]
name = "amm-state"
enabled = true
role = "confirmation"
weight = 0.5
ttl_seconds = 120
params = { reposition_threshold = 0.1, imbalance_threshold = 2.0 }
```

## Typical Role

**Confirmation** — Confirms signals by detecting smart LP behavior. LP repositioning is an independent information source from swap activity.

## Example

```json
{
  "factor_name": "amm-state",
  "direction": "Buy",
  "confidence": 0.49,
  "metadata": {
    "signal_type": "lp_repositioning",
    "shift": 0.15,
    "prev_ratio": 0.45,
    "current_ratio": 0.6
  }
}
```
