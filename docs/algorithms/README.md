# Algorithm Reference

This directory contains detailed documentation for each algorithm in the factor pipeline, prediction engine, and signal composition system.

## Factor Pipeline

Every signal source implements the [`AlphaFactor`](../strategy/FACTOR_SYSTEM.md) trait. Factors are composed by role into trading decisions.

### Primary Factors

These can initiate trades. At least one primary must fire for a composed signal.

| Algorithm            | Doc                                        | Description                                                             |
| -------------------- | ------------------------------------------ | ----------------------------------------------------------------------- |
| Swap Momentum        | [swap-momentum.md](swap-momentum.md)       | Kalman-filtered capital inflow velocity from detected swaps             |
| Cluster Activity     | [cluster-activity.md](cluster-activity.md) | Coordinated wallet cluster detection via Louvain community analysis     |
| Hierarchical Filters | [enhanced-filters.md](enhanced-filters.md) | Two-stage TrendFilter + PrecisionFilter with mean-reversion predictions |

### Confirmation Factors

These boost primary signal confidence but cannot initiate trades alone.

| Algorithm                     | Doc                                        | Description                                            |
| ----------------------------- | ------------------------------------------ | ------------------------------------------------------ |
| Price Trend                   | [price-trend.md](price-trend.md)           | EMA deviation-based trend detection                    |
| Order Flow                    | [order-flow.md](order-flow.md)             | Buy/sell pressure ratio from order flow imbalance      |
| Enhanced Filters (deprecated) | [enhanced-filters.md](enhanced-filters.md) | 3-filter consensus: UKF + Particle Filter + H-infinity |
| Hawkes Process                | [hawkes.md](hawkes.md)                     | Self-exciting point process for swap cascade modeling  |
| AMM State                     | [amm-state.md](amm-state.md)               | LP repositioning and liquidity density imbalance       |

### Filter Factors

These have veto power only — can reject signals but cannot create or boost.

| Algorithm     | Doc                                  | Description                               |
| ------------- | ------------------------------------ | ----------------------------------------- |
| Depth Quality | [depth-quality.md](depth-quality.md) | Liquidity depth scoring and slippage veto |

## Prediction Engine

| Component         | Doc                                          | Description                                                 |
| ----------------- | -------------------------------------------- | ----------------------------------------------------------- |
| Prediction Engine | [prediction-engine.md](prediction-engine.md) | IMM, RBPF, DualFilter, conformal bounds, expert aggregation |

## Signal Composition & Risk

| Component       | Doc                                      | Description                                           |
| --------------- | ---------------------------------------- | ----------------------------------------------------- |
| Composition     | [composition.md](composition.md)         | Role-based signal composition with accuracy weighting |
| Risk Management | [risk-management.md](risk-management.md) | Multi-layer risk gating with adaptive parameters      |

## Signal Flow

```
FactorInput → Pipeline (11 factors) → Vec<AlphaSignal>
    → Composer (Primary → Confirmation → Filter → Observer)
        → Prediction Engine (IMM, RBPF, conformal, expert)
            → Risk Manager (constraints, circuit breakers)
                → Paper Executor (Lab) or Real Executor (Engine)
```

See [ARCHITECTURE.md](../architecture/ARCHITECTURE.md) for the full system architecture.
