# Swap Momentum

## Purpose

Detects capital inflow velocity from detected swaps using a Kalman filter. The primary signal source — when a tracked wallet executes a swap on Jupiter/Raydium/Orca/PumpFun, this factor estimates the implied price and computes momentum.

## Algorithm

Maintains a per-token Kalman filter with state vector `[price, velocity]`:

**Predict step**:

```
x̂ₖ = F · xₖ₋₁
P̂ₖ = F · Pₖ₋₁ · Fᵀ + Q
```

**Update step**:

```
K = P̂ₖ · Hᵀ · (H · P̂ₖ · Hᵀ + R)⁻¹
xₖ = x̂ₖ + K · (zₖ - H · x̂ₖ)
Pₖ = (I - K · H) · P̂ₖ
```

Where `zₖ` is the price proxy estimated from swap amounts (amount_in/amount_out ratio).

Safety check runs first for buy signals — token must pass SafetyChecker (mint authority revoked, freeze authority revoked, sufficient liquidity, holder count).

## Parameters

| Parameter           | Type  | Default           | Description                                  |
| ------------------- | ----- | ----------------- | -------------------------------------------- |
| `min_confidence`    | f64   | constructor arg   | Minimum confidence to emit buy signal        |
| `q_price`           | f64   | from KalmanConfig | Process noise for price state                |
| `q_velocity`        | f64   | from KalmanConfig | Process noise for velocity state             |
| `measurement_noise` | f64   | from KalmanConfig | Observation noise R                          |
| `min_observations`  | usize | 20                | Warmup: observations before reliable signals |

## Signal Behavior

- **Buy**: Swap action is Buy AND confidence >= min_confidence AND safety check passes
- **Sell**: Swap action is Sell (no safety check required)
- **No signal**: Non-swap input, failed safety check, or confidence below threshold
- **Confidence**: Derived from Kalman filter innovation sequence
- **Metadata**: momentum, velocity, source_wallet, dex, safety_score

## Configuration

```toml
[[factors]]
name = "swap-momentum"
enabled = true
role = "primary"
weight = 1.0
ttl_seconds = 120
```

## Typical Role

**Primary** — This is the core signal source. It directly observes capital flow from tracked wallets. Typically the first factor to fire.

## Example

```json
{
  "factor_name": "swap-momentum",
  "direction": "Buy",
  "confidence": 0.78,
  "metadata": {
    "momentum": 0.0034,
    "velocity": 0.0012,
    "dex": "Jupiter",
    "safety_score": 0.92
  }
}
```
