# Signal Composition

## Purpose

Combines multiple factor signals into a single trading decision using role-based composition with accuracy weighting. Ensures that trades require primary conviction, benefit from confirmation, and respect filter vetoes.

## Algorithm

### Processing Order

Factors are processed in strict role order: Primary (0) → Confirmation (1) → Filter (2) → Observer (3).

### Step 1: Aggregate Primaries

For all non-expired primary signals matching the token:

```
For each primary signal:
    config_weight = strategy weight for this factor
    accuracy_mult = max(factor_accuracy, 0.1)  // 10% floor
    effective_weight = config_weight × accuracy_mult
    weighted_conf = decayed_confidence × effective_weight

Buy vs Sell determined by weighted buy_weight vs sell_weight:
    direction = Buy if buy_weight > sell_weight, else Sell
    base_confidence = dominant_weight / total_weight
```

If `require_primary = true` and no primaries fired → no composed signal.

### Step 2: Apply Confirmations

For each confirmation signal matching the direction:

```
boost += decayed_confidence × config_weight × 0.2
```

Total boost capped by `amplification_cap - 1.0` (default: 0.2 = 20% max):

```
boosted_confidence = base_confidence × (1 + min(boost, amplification_cap - 1.0))
final_confidence = min(boosted_confidence, 1.0)
```

### Step 3: Apply Filter Vetoes

If any filter signal opposes the primary direction:

```
composed_signal.confidence = 0.0
composed_signal.vetoed_by = filter_name
```

A single filter veto overrides all primaries and confirmations.

### Step 4: Separate Observers

Observer signals are returned separately. They never affect the composed signal but are recorded for evaluation.

## Output

```rust
ComposedSignal {
    token_mint: String,
    direction: Direction,           // Buy or Sell
    confidence: f64,                // 0.0-1.0 (0.0 if vetoed)
    contributing_factors: Vec<String>,
    vetoed_by: Option<String>,
    timestamp: i64,
}
```

## Parameters

### Composition Config

| Parameter                       | Type | Default | Description                                               |
| ------------------------------- | ---- | ------- | --------------------------------------------------------- |
| `require_primary`               | bool | true    | At least one primary must fire                            |
| `amplification_cap`             | f64  | 1.2     | Max confidence multiplier from confirmations (1.2 = +20%) |
| `correlation_warning_threshold` | f64  | 0.7     | Log warning when factor correlation exceeds this          |

### Per-Factor Config

| Parameter     | Type   | Default  | Description                             |
| ------------- | ------ | -------- | --------------------------------------- |
| `weight`      | f64    | 1.0      | Contribution weight in composition      |
| `role`        | string | required | primary, confirmation, filter, observer |
| `ttl_seconds` | u64    | 120      | Signal expiry time                      |

## Accuracy Weighting

When `compose_with_accuracy()` is used, factor weights are scaled by prediction accuracy:

```
effective_weight = config_weight × max(directional_accuracy, 0.1)
```

The 10% floor prevents factor starvation — even a factor with 0% accuracy retains minimal influence to allow recovery.

## Configuration

```toml
[composition]
require_primary = true
amplification_cap = 1.2
correlation_warning_threshold = 0.7
```

## Example Scenario

1. **swap-momentum** fires Buy at 0.78 confidence (Primary, weight=1.0)
2. **price-trend** fires Buy at 0.65 confidence (Confirmation, weight=0.8)
3. **depth-quality** returns nothing (Filter — no objection)

Result:

- base_confidence from primary = 0.78
- Confirmation boost: 0.65 x 0.8 x 0.2 = 0.104, capped at 0.2
- boosted_confidence = 0.78 x (1 + 0.104) = 0.861
- No veto → final confidence = 0.861
