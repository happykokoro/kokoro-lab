# Order Flow

## Purpose

Classifies buy/sell pressure from order flow imbalance (OFI) data. Detects when buying or selling pressure is abnormally strong.

## Algorithm

Uses pre-computed normalized OFI from the pricing service. Classification thresholds:

```
normalized_ofi > 2.0  → Buy,  confidence = 0.85 (strong)
normalized_ofi > 0.5  → Buy,  confidence = 0.50 (mild)
normalized_ofi < -2.0 → Sell, confidence = 0.85 (strong)
normalized_ofi < -0.5 → Sell, confidence = 0.50 (mild)
otherwise             → Hold (no signal)
```

## Parameters

| Parameter            | Type  | Default         | Description                              |
| -------------------- | ----- | --------------- | ---------------------------------------- |
| `warmup_ticks`       | usize | constructor arg | OFI observations before reliable signals |
| Strong buy threshold | f64   | 2.0             | Hardcoded                                |
| Mild buy threshold   | f64   | 0.5             | Hardcoded                                |

## Signal Behavior

- **Buy**: normalized_ofi > 0.5
- **Sell**: normalized_ofi < -0.5
- **No signal**: OFI between -0.5 and 0.5
- **Confidence**: Fixed at 0.85 (strong) or 0.50 (mild) based on threshold
- **TTL**: 60 seconds
- **Metadata**: normalized_ofi, ofi_1m, ofi_5m, pressure

## Configuration

```toml
[[factors]]
name = "order-flow"
enabled = true
role = "confirmation"
weight = 0.6
ttl_seconds = 60
```

## Typical Role

**Confirmation** — Validates primary signals against directional flow pressure. Can also be used as Observer for monitoring.

## Example

```json
{
  "factor_name": "order-flow",
  "direction": "Buy",
  "confidence": 0.85,
  "metadata": {
    "normalized_ofi": 2.8,
    "ofi_1m": 280.0,
    "ofi_5m": 224.0,
    "pressure": "StrongBuy"
  }
}
```
