# Depth Quality

## Purpose

Liquidity veto filter. Prevents trading in thin markets where slippage would destroy profitability. Only emits Sell (veto) signals — silence means no objection.

## Algorithm

Two veto conditions:

**1. Low Depth Score**:

```
IF depth_score < 0.3 → Sell signal (veto), confidence = 0.9
```

**2. High Slippage**:

```
IF slippage_at_1_SOL > 200 bps → Sell signal (veto), confidence = 0.8
```

If neither condition is met, returns None (no objection).

## Parameters

| Parameter          | Type  | Default         | Description                                               |
| ------------------ | ----- | --------------- | --------------------------------------------------------- |
| `min_depth_score`  | f64   | 0.3             | Depth score below this triggers veto                      |
| `max_slippage_bps` | u32   | 200             | Slippage (basis points at 1 SOL) above this triggers veto |
| `warmup_ticks`     | usize | constructor arg | Depth updates before reliable signals                     |

## Signal Behavior

- **Sell (veto)**: Low depth score OR high slippage at 1 SOL trade size
- **No signal**: Depth is acceptable (this means "no objection", not "buy")
- **Never emits Buy**: This is a filter — it can only reject, not approve

When used as a Filter role, a Sell signal from this factor vetoes any primary Buy signal, setting the composed signal's confidence to 0.

## Configuration

```toml
[[factors]]
name = "depth-quality"
enabled = true
role = "filter"
weight = 1.0
ttl_seconds = 60
```

## Typical Role

**Filter** — Pure veto filter. Protects against entering illiquid markets. Should almost always be enabled as a filter.

## Example

```json
{
  "factor_name": "depth-quality",
  "direction": "Sell",
  "confidence": 0.9,
  "metadata": {
    "veto_reason": "low_depth_score",
    "depth_score": 0.15
  }
}
```
