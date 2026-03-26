# Prediction Engine

## Purpose

Generates calibrated price predictions with confidence intervals. Uses multiple physically meaningful state-space models that compete via online learning. Every prediction is validated at its horizon and the results feed back to factor weights.

## Components

### Interacting Multiple Model (IMM)

Runs parallel Kalman filters per regime with Markov transition probabilities:

**Regimes**:

| Regime   | Velocity Model             | Meaning                   |
| -------- | -------------------------- | ------------------------- |
| Trending | Persistent (decay=0.98)    | Price momentum continues  |
| Ranging  | Mean-Reverting (kappa=0.1) | Price reverts to mean     |
| Volatile | Random Walk                | No directional prediction |

**State**: `[price, velocity]` per branch

**Transition matrix** (default):

```
         → Trend  Range  Volatile
Trending    0.90   0.07   0.03
Ranging     0.10   0.85   0.05
Volatile    0.05   0.10   0.85
```

**Process**: Interact (mix states) → Predict (regime-specific dynamics) → Update (Bayes weight update from innovation likelihood)

**Key property**: Presents separate branches with probabilities, NOT a blended average. If trending says +10% and ranging says -3%, both predictions are available with their weights.

### Rao-Blackwellized Particle Filter (RBPF)

Hybrid discrete/continuous inference:

- 200 particles, each carrying a discrete regime label AND a Kalman filter
- Stochastic regime switching (5% probability per update)
- Systematic resampling when effective N < 50% of particle count
- Combined prediction: weight-averaged forecast across all particles

**Parameters**:

| Parameter            | Type  | Default | Description                          |
| -------------------- | ----- | ------- | ------------------------------------ |
| `num_particles`      | usize | 200     | Number of particles                  |
| `resample_threshold` | f64   | 0.5     | Resample when Neff < threshold x N   |
| `regime_switch_prob` | f64   | 0.05    | Per-update regime switch probability |

### Dual Filter (Stochastic Volatility)

Two coupled Kalman filters:

- **Price filter**: state = `[price, velocity]`, measurement = raw price
- **Volatility filter**: state = `[log_vol, vol_velocity]`, measurement = squared residual

Coupling: vol filter output feeds back into price filter's Q matrix, causing confidence bounds to widen proactively when volatility accelerates.

**Parameters**:

| Parameter                 | Type     | Default       | Description             |
| ------------------------- | -------- | ------------- | ----------------------- |
| `price_process_noise`     | [f64; 2] | [0.01, 0.001] | Price filter Q diagonal |
| `price_measurement_noise` | f64      | 0.1           | Price filter R          |
| `velocity_decay`          | f64      | 0.98          | Velocity decay factor   |
| `vol_process_noise`       | [f64; 2] | [0.1, 0.01]   | Vol filter Q diagonal   |
| `vol_measurement_noise`   | f64      | 1.0           | Vol filter R            |
| `vol_mean_reversion`      | f64      | 0.05          | Vol mean reversion rate |

### Conformal Prediction

Distribution-free calibrated prediction intervals:

```
bounds = predicted +/- quantile(|errors|, coverage)
```

Maintains a rolling window of absolute prediction errors. The coverage quantile (default 95%) determines the prediction interval radius.

**Guarantee**: Over time, the actual price falls within bounds >= 95% of the time (regardless of the distribution).

**Parameters**:

| Parameter  | Type  | Default | Description                 |
| ---------- | ----- | ------- | --------------------------- |
| `window`   | usize | 100     | Rolling error window size   |
| `coverage` | f64   | 0.95    | Target coverage probability |

### Expert Aggregation

Weighted hedge algorithm for combining predictions from multiple filters:

```
wᵢ <- wᵢ · exp(-η · lossᵢ)
normalize: wᵢ <- wᵢ / Σwⱼ
```

Where loss = (predicted - actual)². Filters that predict well gain weight; those that predict poorly lose weight.

**Parameters**:

| Parameter       | Type | Default | Description                     |
| --------------- | ---- | ------- | ------------------------------- |
| `learning_rate` | f64  | 0.1     | Hedge algorithm learning rate η |

### Nelder-Mead Auto-Tuning

Derivative-free simplex optimizer for filter parameters:

- Minimizes prediction error (MAE/RMSE) over validation data
- Respects parameter bounds
- Default: 200 iterations, tolerance 1e-6
- Simplex coefficients: reflection=1.0, expansion=2.0, contraction=0.5, shrink=0.5

## Multi-Horizon Prediction Recording

Factors can attach multiple horizon predictions to a single signal via the `AlphaSignal.predictions: Vec<HorizonPrediction>` field. Each `HorizonPrediction` contains:

```rust
pub struct HorizonPrediction {
    pub horizon_secs: u64,
    pub predicted_price: f64,
    pub bounds: Option<(f64, f64)>,
}
```

In `consumers.rs`, when a signal with predictions arrives, each horizon prediction is recorded as a separate `PredictionRecord` in the `PredictionStore`. The standard horizons are [300, 1800, 3600] seconds (changed from [30, 60, 300, 3600] in 2026-02-17). Individual factors may define their own horizon sets.

### Per-Horizon Direction Derivation

**Critical**: The direction for each prediction record is derived per-horizon from the predicted price, NOT from the signal's overall direction field. This is because a signal may predict short-term upward movement (Buy direction) but longer-horizon mean-reversion (Sell direction at 3600s).

```
For each HorizonPrediction:
    if predicted_price > entry_price  -> direction = Buy
    if predicted_price < entry_price  -> direction = Sell
    if predicted_price == entry_price -> direction = Hold
```

This per-horizon derivation was a critical bug fix -- previously all horizons used the signal's trend direction, which caused 300s/3600s accuracy to measure short-term trend correctness rather than actual per-horizon predictive accuracy.

### Prediction Validation

When `PredictionStore::validate()` is called at each prediction's horizon timestamp:

1. The actual price at the horizon time is compared to the predicted price
2. `direction_correct` is computed: did the actual price move in the same direction as predicted? Specifically, if direction was Buy, was `actual_price > entry_price`? If Sell, was `actual_price < entry_price`?
3. Absolute error `|predicted_price - actual_price|` is recorded
4. `ValidationResult` now also computes: `price_move_pct` (actual % move), `predicted_move_pct` (predicted % move), `signed_pnl_bps` (directional P&L in basis points), `pnl_after_costs_bps` (signed P&L minus 30bps round-trip cost), and `signal_tier` (classification of the prediction's signal quality context)
5. Results feed back to `ConformalWrapper` (error calibration), `ExpertAggregator` (weight updates), and `Attribution` (factor accuracy)

## Signal Quality Classification (2026-02-17)

Each `PredictionRecord` now carries signal quality context from the microstructure layer:

- `confidence`: overall signal confidence at prediction time
- `innovation_spike`: whether the H-infinity filter detected an innovation spike (outlier observation)
- `innovation_amplitude`: magnitude of the innovation z-score
- `flow_intensity`: order flow transaction rate
- `flow_event_count`: number of flow events in the rolling window
- `whale_active`: whether a large-value transaction was detected
- `cluster_active`: whether coordinated wallet activity was detected
- `signal_tier`: classification label from `SignalTier`

**SignalTier** classifies each prediction into one of four categories based on whether an innovation spike and sufficient flow density are present:

| Tier            | Innovation Spike | Flow Density | Interpretation                         |
| --------------- | ---------------- | ------------ | -------------------------------------- |
| NoiseAndDensity | Yes              | Yes          | Highest quality — spike + confirmation |
| NoiseOnly       | Yes              | No           | Spike without flow confirmation        |
| DensityOnly     | No               | Yes          | Flow activity without filter spike     |
| Baseline        | No               | No           | Normal conditions, no special signal   |

**ProfitabilityBucket**: Aggregates validation results per SignalTier. Tracks:

- Expected Value (EV) in bps — the primary evaluation metric
- Win rate (fraction of predictions with positive P&L after costs)
- Sharpe ratio (mean EV / std EV)
- Profit factor (gross wins / gross losses)

The 30bps round-trip cost is subtracted from every signed P&L to ensure only predictions with genuine edge are counted as profitable.

## Prediction Flow

```
Factor signal with .with_prediction(price, horizon, bounds)
  OR signal with .predictions vec (multi-horizon)
    -> PredictionStore.record()
        -> Per-horizon direction derived from predicted_price vs entry_price
        -> At validate_at timestamp:
            -> PredictionStore.validate(predicted, actual)
                -> direction_correct = (direction matches actual move from entry)
                -> ConformalWrapper.record_error()
                -> ExpertAggregator.update_weights()
                -> Attribution.record_prediction_result()
                    -> Factor accuracy updated
                        -> Composer uses accuracy-weighted composition
```

## API

```bash
# Pending predictions
curl http://localhost:4000/api/predictions | jq

# Accuracy results per factor
curl http://localhost:4000/api/predictions/results | jq

# Expert aggregator weights
curl http://localhost:4000/api/experts/weights | jq
```
