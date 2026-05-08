# Factor System

## Core Abstraction

Every signal source implements the `AlphaFactor` trait (defined in `crates/factor-core/`):

```rust
pub trait AlphaFactor: Send + Sync {
    fn name(&self) -> &str;
    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal>;
    fn warmup_complete(&self) -> bool;
    fn reset(&mut self);
}
```

## AlphaSignal

The output of every factor:

```rust
pub struct AlphaSignal {
    pub factor_name: String,
    pub token_mint: String,
    pub direction: Direction,   // Buy, Sell, Hold
    pub confidence: f64,        // 0.0 - 1.0, clamped on construction
    pub metadata: serde_json::Value,
    pub timestamp: i64,
    pub ttl_seconds: u64,
    pub predicted_price: Option<f64>,         // Predicted price at horizon
    pub prediction_horizon_secs: Option<u64>, // Seconds until prediction due
    pub prediction_bounds: Option<(f64, f64)>,// Conformal prediction interval
    pub predictions: Vec<HorizonPrediction>,  // Multi-horizon predictions
}
```

Signals auto-expire after `ttl_seconds`. Confidence decays linearly toward 0 as the signal ages (`decayed_confidence()`).

The prediction fields (`predicted_price`, `prediction_horizon_secs`, `prediction_bounds`) are optional single-horizon fields. For multi-horizon predictions, use the `predictions: Vec<HorizonPrediction>` field, where each `HorizonPrediction` contains `{ horizon_secs, predicted_price, bounds }`. Use `with_prediction()` for single-horizon or `with_predictions()` for multi-horizon. Direction for each horizon is derived per-horizon from `predicted_price` vs entry price (not from the signal's overall direction).

## FactorInput

Unified input envelope delivered to all factors:

```rust
pub struct FactorInput {
    pub input_type: FactorInputType,  // Swap, PriceUpdate, OfiUpdate, ClusterEvent, TokenDiscovery, DepthUpdate, CexTrade, Orderbook, PredictionMarket, EquityBar, Custom
    pub token_mint: String,
    pub timestamp: i64,
    pub payload: serde_json::Value,
}
```

## Factor Roles

Defined in `FactorRole` enum. Each factor is assigned a role in `strategy.toml`:

| Role             | Can Initiate Trade | Can Boost    | Can Veto | Affects Execution |
| ---------------- | ------------------ | ------------ | -------- | ----------------- |
| **Primary**      | Yes                | --           | --       | Yes               |
| **Confirmation** | No                 | Yes (capped) | --       | Yes               |
| **Filter**       | No                 | No           | Yes      | Yes (veto only)   |
| **Observer**     | No                 | No           | No       | No (paper only)   |

- At least one Primary signal is required to produce a composed signal (when `require_primary = true`).
- Confirmation factors boost confidence by up to 20% per confirming signal, capped by `amplification_cap`.
- Filter factors veto by emitting a signal in the opposite direction of the primary.
- Observer factors run the full pipeline but their signals are separated and recorded without affecting trading.

## Factor Crates

| Crate                     | Name                 | Input Type        | Description                                                                                                                                                                                                                                                                                                                                                                |
| ------------------------- | -------------------- | ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `factor-swap-momentum`    | swap-momentum        | Swap              | Kalman-filtered price estimation from detected swaps. Includes `SafetyChecker` submodule (max price, min confidence).                                                                                                                                                                                                                                                      |
| `factor-price-trend`      | price-trend          | PriceUpdate       | SMA/EMA crossover trend detection with configurable window and threshold.                                                                                                                                                                                                                                                                                                  |
| `factor-order-flow`       | order-flow           | OfiUpdate         | Order flow imbalance scoring. Tracks buy/sell pressure ratio.                                                                                                                                                                                                                                                                                                              |
| `factor-cluster-activity` | cluster-activity     | ClusterEvent      | Detects coordinated trading by wallet clusters. Fires on activity above threshold.                                                                                                                                                                                                                                                                                         |
| `factor-depth-quality`    | depth-quality        | DepthUpdate       | Liquidity depth scoring. Typically used as a Filter to veto thin markets.                                                                                                                                                                                                                                                                                                  |
| `factor-enhanced`         | enhanced-filters     | Swap, PriceUpdate | Advanced signal processing: 3-filter consensus (UKF, particle filter, H-infinity) with wavelet and FFT **(deprecated)**.                                                                                                                                                                                                                                                   |
| `factor-enhanced`         | hierarchical-filters | Swap, PriceUpdate | 3xH-inf (fast/medium/slow) + microstructure (OrderFlowIndicator, WhaleDetector, ClusterDetector) + ModelStress/SpectralEvent detectors with convergence gate. Direction from flow momentum consensus, mean-reversion predictions with indicator override. should_trade gate: `(flow_signal \|\| whale_signal \|\| cluster_signal \|\| price_signal) && confidence > 0.15`. |
| `factor-regime`           | regime-detection     | PriceUpdate       | Market regime classification: Trending, Ranging, Volatile, Unknown. Cycle detection.                                                                                                                                                                                                                                                                                       |
| `factor-ai`               | ai-ensemble          | Various           | AI ensemble: DQN reinforcement learning, LLM-based analysis.                                                                                                                                                                                                                                                                                                               |
| `factor-hawkes`           | hawkes               | Swap              | Hawkes self-exciting process for swap cascade detection. Fires when intensity ratio exceeds cascade threshold.                                                                                                                                                                                                                                                             |
| `factor-amm-state`        | amm-state            | DepthUpdate       | LP repositioning detection + liquidity density imbalance signals from AMM pool state changes.                                                                                                                                                                                                                                                                              |

## Warmup Behavior

Each factor tracks whether it has accumulated enough data to produce reliable signals via `warmup_complete()`. Until warmup completes, signals may be suppressed or have reduced confidence.

| Factor               | Warmup Condition                                |
| -------------------- | ----------------------------------------------- |
| swap-momentum        | >= 20 swap observations (configurable)          |
| price-trend          | >= N price ticks (configurable, default 5)      |
| order-flow           | >= N OFI updates (configurable)                 |
| cluster-activity     | >= N cluster events (configurable)              |
| depth-quality        | >= N depth updates (configurable)               |
| enhanced-filters     | >= N price updates (configurable)               |
| hierarchical-filters | >= 50 ticks + filter convergence (configurable) |
| hawkes               | >= 5 swap events                                |
| amm-state            | >= 2 pool state snapshots                       |

Factors that are not yet warmed up still process inputs (to build internal state) but may return `None` from `process()`.

## Composition Flow

```
FactorInput
    |
    v
Pipeline (sequential execution of all enabled factors)
    |
    v
Vec<AlphaSignal> (one per factor that fires)
    |
    v
Composer (role-based composition)
    |-- 1. Collect primaries -> aggregate direction + base confidence
    |-- 2. Apply confirmations -> boost confidence (capped by amplification_cap)
    |-- 3. Apply filters -> veto if opposing direction
    |-- 4. Separate observers -> record only
    |
    v
ComposedSignal { token_mint, direction, confidence, contributing_factors, vetoed_by }
    |
    v
Risk Manager
    |-- Confidence gate (min_confidence_override)
    |-- Position limits (max_open_positions, max_position_size)
    |-- Token exposure limits
    |-- Rate limits (global + per-token, regime-adaptive)
    |-- Drawdown circuit breaker
    |-- Adaptive stop-loss / take-profit / position sizing
    |
    v
RiskVerdict: AutoExecute | QueueForApproval | Rejected
    |
    v
Paper Executor (Lab) or Real Executor (Engine)
```

## Circuit Breaker

`FactorCircuitBreaker` (in `crates/risk/`) tracks consecutive losses per factor:

- Each losing trade increments the counter for the responsible factor.
- A winning trade resets the counter to 0.
- When consecutive losses >= threshold (configurable per factor via `circuit_breaker_consecutive_losses` in strategy.toml), the factor's signals are rejected.
- Can be manually reset via API.

## Adding a New Factor

1. Create a new crate: `crates/factor-my-new/` with `Cargo.toml` depending on `factor-core`.
2. Implement the `AlphaFactor` trait.
3. Add the crate to the workspace `Cargo.toml` members list.
4. Add as optional dep in `apps/lab/Cargo.toml` with a feature flag.
5. Register in `apps/lab/src/factory.rs` `FactorRegistry::new()` (with `#[cfg(feature = ...)]` guard).
6. Add a `[[factors]]` entry in the strategy TOML with the factor's name.
7. Build and test: `cargo build -p factor-my-new && cargo test -p factor-my-new`.

See [development/DEVELOPER_GUIDE.md](../development/DEVELOPER_GUIDE.md) for a detailed walkthrough.
