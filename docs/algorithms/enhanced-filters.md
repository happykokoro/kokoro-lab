# Enhanced Filters

> **Deprecated**: `EnhancedFilterFactor` is deprecated in favor of `HierarchicalFilterFactor`. The enhanced-filters factor remains functional but its predictions were proven unreliable in the diagnostics audit (2026-02-17). Use `hierarchical-filters` instead.

## Purpose

Meta-filter combining three advanced state estimation algorithms (UKF, Particle Filter, H-infinity) with wavelet and FFT analysis. Produces high-confidence signals when multiple filter estimates agree on direction.

## Algorithm

The `EnhancedSignalGenerator` runs three parallel filters on each price observation:

**Unscented Kalman Filter (UKF)**: Nonlinear state estimation using sigma points. State: `[price, velocity, acceleration]`.

**Particle Filter**: Monte Carlo approximation of the posterior distribution. Each particle represents a possible state trajectory.

**H-infinity Filter**: Minimax optimal filter that minimizes worst-case estimation error. Robust to model misspecification.

Signal generation:

```
should_trade = consensus across filters
direction = sign(velocity)
confidence = agreement measure across filter estimates
```

## Parameters

| Parameter           | Type     | Default             | Description                                |
| ------------------- | -------- | ------------------- | ------------------------------------------ |
| `warmup_ticks`      | usize    | constructor arg     | Price observations before reliable signals |
| `process_noise`     | [f64; 4] | from UkfConfig      | UKF process noise diagonal                 |
| `measurement_noise` | f64      | from UkfConfig      | UKF observation noise                      |
| `num_particles`     | usize    | from ParticleConfig | Particle filter particle count             |
| `gamma`             | f64      | from HInfConfig     | H-infinity disturbance attenuation         |

## Signal Behavior

- **Buy**: Positive velocity consensus across filters, should_trade = true
- **Sell**: Negative velocity consensus, should_trade = true
- **No signal**: Filters disagree or signal not strong enough
- **Metadata**: filtered_price, velocity, acceleration, trend_strength, regime, hinf_price

## Configuration

```toml
[[factors]]
name = "enhanced-filters"
enabled = true
role = "confirmation"
weight = 0.7
ttl_seconds = 120
params = { process_noise = [0.02, 0.002, 0.0002, 0.0002], measurement_noise = 0.2 }
```

## Typical Role

**Confirmation** — Provides independent confirmation using different estimation techniques. Agreement across UKF/Particle/H-infinity is a strong signal.

## Example

```json
{
  "factor_name": "enhanced-filters",
  "direction": "Buy",
  "confidence": 0.72,
  "metadata": {
    "filtered_price": 0.001045,
    "velocity": 0.000012,
    "acceleration": 0.0000003,
    "trend_strength": 0.68,
    "regime": "Trending",
    "hinf_price": 0.001043
  }
}
```

---

# Hierarchical Filters

## Purpose

Three-speed hierarchical signal generator using fast/medium/slow H-infinity filters for multi-timeframe state estimation. Augmented with market microstructure modules (order flow, whale detection, cluster detection) and anomaly detectors (ModelStress, SpectralEvent) with a convergence gate. Produces signals with adaptive confidence fusion and multi-horizon predictions including mean-reversion at longer horizons.

## Architecture

```
Price observation
    |
    v
H-infinity Filters (3 speeds)
    |-- Fast:   γ=1.2, high responsiveness
    |-- Medium: γ=1.5, balanced tracking
    |-- Slow:   γ=2.0, noise rejection
    |-- Output: filtered prices, velocities per timeframe
    |
    v
Microstructure Layer
    |-- OrderFlowIndicator: flow momentum, intensity, event count
    |-- WhaleDetector: large-value transaction identification
    |-- ClusterDetector: coordinated wallet activity
    |
    v
Anomaly Detection Layer
    |-- ModelStress: CUSUM sequential + Bayesian changepoint
    |-- SpectralEvent: Hilbert transform + phase coherence
    |-- Convergence Gate: both must fire → suppress signals
    |
    v
Signal Generation
    |-- Direction: flow_momentum_ema when flow active, else velocity_ema_medium
    |-- Velocity: conditioned on direction consensus
    |-- Confidence: adaptive 9-component fusion
    |-- Predictions: Hurst-driven mean-reversion [300s, 1800s, 3600s]
```

## Signal Generation

**Direction**: Determined by `flow_momentum_ema.signum()` when order flow is active (sufficient flow intensity and event count). Falls back to `velocity_ema_medium` (medium-term velocity EMA from the filter stack) when flow data is insufficient.

**Should-trade gate**: `(flow_signal || whale_signal || cluster_signal || price_signal) && confidence > 0.15`. At least one microstructure or price indicator must be active, combined with a minimum confidence threshold. This replaces the previous velocity-relative threshold.

**Adaptive confidence fusion** (9 components):

```
- innovation_quality     (H-inf innovation consistency)
- velocity_freshness     (velocity sign age)
- filter_agreement       (fast/medium/slow consensus)
- uncertainty_conf       (precision filter uncertainty)
- regime_clarity         (regime classification confidence)
- regime_penalty         (regime change dampening)
- reversal_penalty       (reversal flag dampening)
- swap_pressure_mult     (swap microstructure multiplier)
- volume_conf_mult       (volume-based confidence multiplier)
```

Components are fused with adaptive weighting based on current market conditions.

## Predictions

The hierarchical generator produces multi-horizon predictions. As of 2026-02-17, horizons are [300s, 1800s, 3600s] (30s and 60s removed in the microstructure redesign).

| Horizon | Strategy               | Details                                                           |
| ------- | ---------------------- | ----------------------------------------------------------------- |
| 300s    | Hurst-driven reversion | 120-tick lookback, `dynamic_reversion_factor()` = `(1 - H)`       |
| 1800s   | Scaled Hurst reversion | 160-tick lookback, `(1 - H) * long_horizon_reversion_scale * 0.7` |
| 3600s   | Scaled Hurst reversion | 200-tick lookback, `(1 - H) * long_horizon_reversion_scale`       |

All horizons use Hurst-driven mean-reversion where the reversion factor adapts to the price series' statistical properties: H < 0.5 (mean-reverting) leads to stronger reversion, H > 0.5 (trending) leads to weaker reversion. The `long_horizon_reversion_scale` (default 1.4, configurable) boosts reversion for longer horizons since they have more time for mean-reversion to manifest. Direction at each horizon is now driven by the microstructure layer (flow momentum consensus) rather than pure velocity extrapolation.

Historical accuracy (SOL 24h dense replay, 2026-02-16, old horizons): 30s=63.6%, 60s=61.3%, 300s=69.8%, 3600s=66.6%. These numbers predate the microstructure redesign; the current system uses different horizons and indicator-based direction logic. Evaluation now uses Expected Value (EV) in bps as the primary metric rather than raw direction accuracy.

The `mean_reversion_drift()` helper computes: `(current_price - price_N_ticks_ago) / current_price`.

## Warmup Gating

Signals are suppressed until warmup completes:

- **warmup_ticks**: 50 (default) -- price observations before any signal emission
- **min_observations**: 20 (WarmupTracker in factor-core)
- In `lib.rs`, an explicit `if !gen.is_warmed_up() { return None; }` gate prevents early signals

This prevents noisy early-stage filter output from polluting accuracy metrics and triggering bad trades.

## Microstructure Modules (2026-02-17)

Three modules added to the hierarchical filter provide market microstructure context for direction and trade gating:

**OrderFlowIndicator** (`order_flow.rs`): Tracks swap transaction flow in a rolling window. Computes flow direction (net buy vs sell pressure), flow intensity (transaction rate), and event count. The `flow_momentum_ema` is the primary direction signal when flow data is sufficient.

**WhaleDetector** (`whale_detector.rs`): Identifies large-value transactions that exceed a configurable threshold. Whale activity can override normal direction signals and contributes to the should_trade gate via `whale_signal`.

**ClusterDetector** (`cluster_detector.rs`): Detects coordinated wallet activity and herding behavior. When multiple wallets execute similar transactions in a short window, this indicates informed trading. Contributes `cluster_signal` to the should_trade gate.

Each module contributes a boolean signal to the composite should_trade gate and enriches the prediction metadata with `flow_intensity`, `flow_event_count`, `whale_active`, and `cluster_active` fields.

## Anomaly Detection (2026-02-19)

Two anomaly detectors provide reversal/manipulation detection with a convergence gate:

**ModelStress** (`signal-core/src/detectors/model_stress.rs`): Monitors H-infinity filter innovations for systematic bias. Uses CUSUM sequential detection (drift k=0.1, tuned for H-inf innovation magnitudes typically <0.5σ) combined with Bayesian changepoint detection (hazard_lambda=50). Fires when stress_threshold (0.3) is exceeded.

**SpectralEvent** (`signal-core/src/detectors/spectral_event.rs`): Applies Hilbert transform to extract instantaneous frequency and phase coherence from price series. Detects phase extrema indicating reversal. event_threshold=6.0, min_warmup_ticks=50 (detector calls, x20 = 1000 price ticks with default update_interval). Phase deceleration guard uses a separate `phase_velocity_ema_window` (default 50, independent of `fast_ema_window`) for smoothing phase velocity; deceleration fires when the smoothed phase velocity magnitude drops below 80% of its previous value, with a minimum magnitude threshold of 1e-4 to avoid noise triggers.

**Convergence Gate**: Both ModelStress AND SpectralEvent must simultaneously fire to suppress trading signals. This prevents false positives from either detector acting alone. When the gate fires, `convergence_block` metadata is set and signals are suppressed.

## Parameters

| Parameter                      | Type  | Default | Description                                               |
| ------------------------------ | ----- | ------- | --------------------------------------------------------- |
| `warmup_ticks`                 | usize | 50      | Minimum observations before signals                       |
| `velocity_ema_window`          | usize | 5       | EMA window for velocity smoothing                         |
| `reversal_threshold`           | f64   | -0.5    | Acceleration/velocity ratio for reversal detection        |
| `max_extrapolation_secs`       | f64   | 120.0   | Cap on short-term velocity extrapolation horizon          |
| `vol_high_threshold`           | f64   | 0.02    | Realized volatility threshold for Volatile regime         |
| `trending_sign_age`            | usize | 10      | Velocity sign age required for Trending regime            |
| `enable_swap_pressure`         | bool  | false   | Enable swap microstructure tracking                       |
| `swap_window_secs`             | f64   | 120.0   | Rolling window for swap pressure metrics                  |
| `long_horizon_reversion_scale` | f64   | 1.4     | Multiplier for Hurst-driven reversion at 3600s horizon    |
| `gamma` (H-inf)                | f64   | 1.2     | H-infinity disturbance attenuation                        |
| `innovation_gate_reject`       | f64   | 4.0     | Innovation z-score threshold for gating (reject outliers) |
| `innovation_gate_inflate`      | f64   | 2.5     | Innovation z-score threshold for covariance inflation     |
| `phase_velocity_ema_window`    | usize | 50      | EMA window for phase velocity smoothing (SpectralEvent)   |

### ReversalMonitorConfig

| Parameter         | Type  | Default | Description                                                       |
| ----------------- | ----- | ------- | ----------------------------------------------------------------- |
| `stress_weight`   | f64   | 0.35    | Weight for CUSUM stress component in fused reversal probability   |
| `spectral_weight` | f64   | 0.25    | Weight for spectral phase deceleration component                  |
| `bayesian_weight` | f64   | 0.40    | Weight for Bayesian changepoint component                         |
| `threshold`       | f64   | 0.6     | Fused probability threshold for reversal detection                |
| `recovery_ticks`  | usize | 10      | Ticks to hold filter parameter overrides after reversal detection |

UKF noise parameters are price-relative: actual process noise = `value * initial_price^2` for price/velocity/accel dimensions. This ensures filters work correctly across different price scales.

## Configuration

```toml
[[factors]]
name = "hierarchical-filters"
enabled = true
role = "primary"
weight = 1.0
ttl_seconds = 300

[factors.params]
warmup_ticks = 50
velocity_ema_window = 5
max_extrapolation_secs = 120.0
vol_high_threshold = 0.005
trending_sign_age = 10
enable_swap_pressure = true
swap_window_secs = 120.0
long_horizon_reversion_scale = 1.4

[factors.params.hinf]
gamma = 1.2
innovation_gate_reject = 4.0
innovation_gate_inflate = 2.5
inflate_factor = 3.0
```

## Typical Role

**Primary** -- The hierarchical architecture provides directional signals with built-in regime awareness. The multi-speed H-inf design with microstructure overlays avoids the consensus-failure modes of the flat enhanced-filters approach.

## Metadata

```json
{
  "factor_name": "hierarchical-filters",
  "direction": "Buy",
  "confidence": 0.65,
  "metadata": {
    "filtered_price": 148.52,
    "trend_velocity": 0.0023,
    "conditioned_velocity": 0.0023,
    "trend_acceleration": 0.00001,
    "trend_confidence": 0.65,
    "filter_confidence": 0.72,
    "regime": "Trending",
    "regime_change": false,
    "reversal_flag": false,
    "velocity_sign_age": 15,
    "precision_uncertainty": 0.003,
    "statistical": {
      "hurst_exponent": 0.55,
      "fractal_dimension": 1.45,
      "sample_entropy": 0.82,
      "dynamic_reversion_factor": 0.45
    }
  }
}
```
