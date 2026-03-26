# Risk Management

## Purpose

Multi-layer risk gating that enforces position limits, rate limits, drawdown circuit breakers, and adaptive parameter adjustment. Every composed signal must pass all risk checks before execution.

## Risk Check Pipeline

Checks are evaluated in order. First failure rejects the signal.

### Layer 1: Drawdown Circuit Breaker

Three-tier drawdown protection with hysteresis:

| Threshold               | Default | Effect                         |
| ----------------------- | ------- | ------------------------------ |
| `drawdown_warning_pct`  | -15%    | Halve position sizes           |
| `drawdown_critical_pct` | -25%    | Block new buys (sells allowed) |
| `drawdown_halt_pct`     | -35%    | Halt ALL new entries           |

Hysteresis: once halted at -35%, trading only resumes after recovery to `drawdown_restart_pct` (-25%).

### Layer 2: Confidence Gate

```
IF signal.confidence < min_confidence_override → Rejected
```

Default: 0.5 (50% minimum confidence for any trade).

### Layer 3: Position Limits (Buy only)

```
IF open_positions >= max_open_positions → Rejected
IF token_exposure + amount > max_position × max_exposure_per_token_pct → Rejected
IF total_deployed + amount > max_position × max_open_positions → Rejected
IF amount > max_position_size → capped to max
```

### Layer 4: Rate Limits

**Global**: max trades per hour (regime-adaptive):

| Regime   | Multiplier |
| -------- | ---------- |
| Trending | 1.5x       |
| Ranging  | 0.75x      |
| Volatile | 0.5x       |
| Unknown  | 1.0x       |

**Per-token**: 3 trades per token per hour (hardcoded).

### Layer 5: Adaptive Parameters

When adaptive risk is enabled, stop-loss, take-profit, and position sizing adjust to market regime:

**Stop-Loss**:

```
adjusted_sl = base_sl × regime_multiplier × vol_ratio
vol_ratio = (current_volatility / baseline_volatility).clamp(0.5, 3.0)
```

| Regime   | SL Multiplier  |
| -------- | -------------- |
| Volatile | 2.0x (wider)   |
| Trending | 1.2x           |
| Ranging  | 0.8x (tighter) |
| Unknown  | 1.0x           |

Clamped to [min_stop_loss_pct, max_stop_loss_pct] (default: [-50%, -5%]).

**Take-Profit**:

```
adjusted_tp = base_tp × regime_multiplier
```

| Regime            | TP Multiplier            |
| ----------------- | ------------------------ |
| Trending (strong) | 2.0x (let winners run)   |
| Trending (weak)   | 1.5x                     |
| Ranging           | 0.5x (take profit early) |
| Volatile          | 0.7x                     |

Clamped to [min_take_profit_pct, max_take_profit_pct] (default: [10%, 200%]).

**Position Sizing**:

```
adjusted_size = base_size × confidence × heat_factor × regime_factor × drawdown_factor
```

Where:

- `heat_factor = (1 - portfolio_heat).clamp(0.1, 1.0)`
- `regime_factor`: Volatile=0.5, Trending=1.0, Ranging=0.7, Unknown=0.8
- `drawdown_factor`: 0.5 if drawdown <= warning threshold, else 1.0

Minimum: 0.01 SOL.

## Per-Factor Circuit Breaker

Independent of the global risk manager, each factor has a circuit breaker tracking consecutive losses:

```
losing trade → increment counter
winning trade → reset counter to 0
counter >= threshold → factor's signals rejected
```

Configurable per factor via `circuit_breaker_consecutive_losses` in strategy TOML.

## Risk Verdict

```rust
enum RiskVerdict {
    AutoExecute(TradingSignal),          // Passes all checks, auto_execute=true
    QueueForApproval(RiskCheckedSignal), // Passes all checks, awaiting manual approval
    Rejected(String),                     // Failed a check (reason provided)
}
```

## Parameters

### Risk Manager Config

| Parameter                    | Type   | Default | Description                                    |
| ---------------------------- | ------ | ------- | ---------------------------------------------- |
| `max_open_positions`         | usize  | 10      | Maximum concurrent open positions              |
| `max_position_size`          | f64    | 5.0     | Maximum position size (denomination-dependent) |
| `denomination`               | String | "SOL"   | Position size denomination (e.g. SOL, USD)     |
| `max_exposure_per_token_pct` | f64    | 0.15    | Max 15% of capital per token                   |
| `max_trades_per_hour`        | u32    | 20      | Global rate limit (regime-adjusted)            |
| `min_confidence_override`    | f64    | 0.5     | Minimum signal confidence                      |
| `auto_execute`               | bool   | false   | Auto-execute or queue for approval             |
| `approval_ttl_secs`          | i64    | 300     | Pending signal expiry (5 min)                  |
| `stop_loss_pct`              | f64    | -0.15   | Default stop loss (-15%)                       |
| `take_profit_pct`            | f64    | 0.50    | Default take profit (+50%)                     |
| `slippage_tolerance_pct`     | f64    | 1.0     | Maximum acceptable slippage                    |

### Adaptive Risk Config

| Parameter               | Type | Default | Description                          |
| ----------------------- | ---- | ------- | ------------------------------------ |
| `enabled`               | bool | true    | Enable adaptive adjustments          |
| `min_stop_loss_pct`     | f64  | -0.50   | Minimum stop loss (-50%)             |
| `max_stop_loss_pct`     | f64  | -0.05   | Maximum stop loss (-5%)              |
| `min_take_profit_pct`   | f64  | 0.10    | Minimum take profit (+10%)           |
| `max_take_profit_pct`   | f64  | 2.00    | Maximum take profit (+200%)          |
| `drawdown_warning_pct`  | f64  | -0.15   | Position size reduction threshold    |
| `drawdown_critical_pct` | f64  | -0.25   | New buys blocked threshold           |
| `drawdown_halt_pct`     | f64  | -0.35   | All entries halted threshold         |
| `drawdown_restart_pct`  | f64  | -0.25   | Recovery threshold to resume trading |
| `baseline_volatility`   | f64  | 0.03    | Reference volatility for scaling     |

## Configuration

Risk parameters are set in the strategy TOML `[risk]` section:

```toml
[risk]
max_position_size = 1.0
max_open_positions = 3
stop_loss_pct = -15.0
take_profit_pct = 50.0
```

Note: The strategy TOML `stop_loss_pct` and `take_profit_pct` use whole-number percentages (e.g., -15.0 means -15%), which are converted internally.
