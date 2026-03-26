# Price Trend

## Purpose

Tracks price deviation from an exponential moving average (EMA). Confirms or contradicts primary signals by detecting established trends.

## Algorithm

EMA update:

```
EMAₜ = α · priceₜ + (1 - α) · EMAₜ₋₁
α = 2 / (period + 1)
```

Deviation:

```
deviation_pct = (price - EMA) / EMA
```

Signal generation:

- `deviation_pct > threshold` → Buy
- `deviation_pct < -threshold` → Sell
- Within threshold → No signal

## Parameters

| Parameter       | Type  | Default | Description                                |
| --------------- | ----- | ------- | ------------------------------------------ |
| `ema_period`    | usize | 20      | EMA smoothing period                       |
| `threshold_pct` | f64   | 0.02    | Deviation threshold (2% = 0.02)            |
| `warmup_ticks`  | usize | 5       | Price observations before reliable signals |

## Signal Behavior

- **Buy**: price > EMA × (1 + threshold)
- **Sell**: price < EMA × (1 - threshold)
- **No signal**: price within threshold band around EMA
- **Confidence**: `(|deviation| / threshold × 0.5).clamp(0.3, 0.9)`
- **TTL**: 120 seconds (default)
- **Metadata**: ema, price, deviation_pct

## Configuration

```toml
[[factors]]
name = "price-trend"
enabled = true
role = "confirmation"
weight = 0.8
ttl_seconds = 120
params = { ema_period = 20, threshold_pct = 0.02 }
```

## Typical Role

**Confirmation** — Validates that a primary signal aligns with the broader price trend. Boosts confidence when trend agrees.

## Example

```json
{
  "factor_name": "price-trend",
  "direction": "Buy",
  "confidence": 0.65,
  "metadata": {
    "ema": 0.001023,
    "price": 0.001089,
    "deviation_pct": 0.0645
  }
}
```
