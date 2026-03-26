# Hawkes Process

## Purpose

Models swap arrival as a self-exciting point process. When one swap triggers follow-on swaps (a cascade), the intensity spikes above baseline. Detects and signals active cascades.

## Algorithm

Conditional intensity function:

```
λ(t) = μ + Σᵢ α · exp(-β · (t - tᵢ))
```

Where:

- `μ` = baseline intensity (background swap rate)
- `α` = excitation (how much each event boosts future rate)
- `β` = decay (how fast excitation fades)
- `tᵢ` = timestamps of recent events

Intensity ratio: `ratio = λ(t) / μ`

Predicted intensity at horizon h:

```
λ̂(t+h) = μ + (λ(t) - μ) · exp(-β · h)
```

Signal condition: ratio > cascade_threshold AND predicted_intensity > current_intensity (cascade is accelerating).

## Parameters

| Parameter            | Type | Default | Description                                 |
| -------------------- | ---- | ------- | ------------------------------------------- |
| `baseline_intensity` | f64  | 0.1     | Background swap rate μ                      |
| `excitation_alpha`   | f64  | 0.5     | Per-event excitation boost α                |
| `decay_beta`         | f64  | 0.1     | Excitation decay rate β                     |
| `cascade_threshold`  | f64  | 3.0     | Intensity ratio threshold to trigger signal |
| `ttl_seconds`        | u64  | 120     | Signal time-to-live                         |

## Signal Behavior

- **Buy**: Cascade detected (ratio > threshold) AND cascade is accelerating (predicted > current)
- **Hold/No signal**: Below threshold or cascade is decaying
- **Never emits Sell**: Only detects momentum cascades, not reversals
- **Confidence**: `((ratio - threshold) / threshold).clamp(0, 1) × 0.8` (capped at 0.8)
- **Warmup**: 5 swap events minimum
- **Event pruning**: Events older than 5/β seconds are removed

## Configuration

```toml
[[factors]]
name = "hawkes"
enabled = true
role = "confirmation"
weight = 0.5
ttl_seconds = 120
params = { baseline_intensity = 0.1, excitation_alpha = 0.5, decay_beta = 0.1, cascade_threshold = 3.0 }
```

## Typical Role

**Confirmation** — Confirms that detected swap activity is part of a cascade pattern, not isolated trades. Supplements swap-momentum signals.

## Example

```json
{
  "factor_name": "hawkes",
  "direction": "Buy",
  "confidence": 0.64,
  "metadata": {
    "intensity": 0.85,
    "intensity_ratio": 8.5,
    "predicted_60s": 0.92,
    "event_count": 12
  }
}
```
