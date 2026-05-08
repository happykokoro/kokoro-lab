# System Reference

Single-source reference for the quantitative alpha framework. For deep dives, follow cross-references to detailed docs.

## 1. Executive Summary

A quantitative alpha framework for Solana DEX trading. Detects capital flow from on-chain swap activity, estimates state via physically-meaningful filters, composes multi-factor signals, manages risk, and executes trades — all with full observability.

**Three application tiers:**

| Tier                     | Purpose                                                                 |
| ------------------------ | ----------------------------------------------------------------------- |
| **Lab** (port 4100)      | Research — paper trading, hot-reload, replay mode, full diagnostics     |
| **Engine** (port 4200)   | Production — frozen strategy artifacts, real execution via Jupiter/Jito |
| **Platform** (port 4000) | Gateway — JWT auth, Stripe billing, tier gates, gRPC→REST proxy         |

**Key capabilities:** 20+-factor pipeline with role-based composition, microstructure analysis (order flow, whale detection, cluster coordination), H-infinity state estimation, multi-horizon predictions with conformal calibration, adaptive risk management, modular execution pipeline, signal processing canvas visualization, JSONL replay backtesting.

---

## 2. Architecture Overview

```
Solana Blockchain (WebSocket + RPC)
         │
         ▼
┌──────────────────┐     ┌───────────────────┐
│ Wallet Monitor   │     │ Pricing Service    │
│ (port 4001)      │     │ (port 4002)        │
└────────┬─────────┘     └────────┬───────────┘
         │                        │
         ▼                        ▼
┌──────────────────────────────────────────────────┐
│            Redis Streams (11 active)               │
│ swaps │ price-updates │ ofi-updates               │
│ cluster-events │ token-discovery                  │
│ pool-state │ equity-bars                          │
│ approved-signals │ arb-opportunities              │
└────────────────────┬─────────────────────────────┘
                     │
         ┌───────────┴───────────┐
         ▼                       ▼
┌──────────────────┐   ┌──────────────────┐
│  Lab (4100)      │   │  Engine (4200)   │
│  Paper trading   │   │  Real execution  │
│  Full pipeline   │   │  Frozen strategy │
│  Diagnostics     │   │  Jupiter / Jito  │
└────────┬─────────┘   └──────────────────┘
         │
         ▼
┌──────────────────────────────────────────────────┐
│          Frontend Dashboard (port 3001)            │
│  17 pages: Market, Signals, Positions, Factors,   │
│  Canvas, Predictions, Correlation, Execution ...   │
└──────────────────────────────────────────────────┘
```

### Port Map

| Service         | Port                      | Protocol          |
| --------------- | ------------------------- | ----------------- |
| Redis           | 6379                      | Redis             |
| Wallet Monitor  | 4001                      | HTTP              |
| Pricing Service | 4002                      | HTTP              |
| Lab             | 4100 (HTTP), 50051 (gRPC) | REST + gRPC       |
| Engine          | 4200 (HTTP), 50052 (gRPC) | REST + gRPC       |
| Platform        | 4000                      | REST (gRPC proxy) |
| Frontend        | 3001                      | HTTP              |

### Redis Streams

| Stream                     | Publisher                | Consumer(s)  | Payload           |
| -------------------------- | ------------------------ | ------------ | ----------------- |
| `stream:swaps`             | wallet-monitor           | lab, pricing | `DetectedSwap`    |
| `stream:price-updates`     | pricing-service          | lab          | `PriceUpdate`     |
| `stream:ofi-updates`       | pricing-service          | lab          | OFI snapshots     |
| `stream:cluster-events`    | wallet-monitor           | lab          | Cluster activity  |
| `stream:token-discovery`   | wallet-monitor, pricing  | lab          | New tokens        |
| `stream:approved-signals`  | lab/engine               | (future)     | `TradingSignal`   |
| `stream:arb-opportunities` | arb scanner              | arb executor | Arb opportunities |
| `stream:pool-state`        | pricing-service          | lab          | Pool state data   |
| `stream:equity-bars`       | equity-data adapter      | lab          | Equity bar data   |
| `stream:social-sentiment`  | social-sentiment adapter | lab          | Social sentiment  |

Consumer groups: `wallet-monitor`, `pricing-service`, `lab-consumer-group`.

> See `docs/architecture/ARCHITECTURE.md` for the full diagram with internal Lab components.

---

## 3. Crate Inventory

### Applications (3)

| Crate      | Port | Purpose                                                       |
| ---------- | ---- | ------------------------------------------------------------- |
| `lab`      | 4100 | Research app — paper trading, hot-reload, replay, diagnostics |
| `engine`   | 4200 | Production execution — frozen strategy, Jupiter/Jito          |
| `platform` | 4000 | Gateway — auth, billing, tier gates, gRPC→REST proxy          |

### CIL Crates (64)

| Crate            | Purpose                                                                                                                                                                                                                                                                                              |
| ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `factor-core`    | AlphaFactor trait, AlphaSignal, Direction, FactorRole, ComposedSignal                                                                                                                                                                                                                                |
| `blackboard`     | Shared read-only state for factor processing                                                                                                                                                                                                                                                         |
| `pipeline`       | Sequential factor execution loop                                                                                                                                                                                                                                                                     |
| `composer`       | Role-based signal composition (Primary/Confirmation/Filter/Observer)                                                                                                                                                                                                                                 |
| `correlation`    | Pairwise factor correlation monitoring via FFT                                                                                                                                                                                                                                                       |
| `attribution`    | Per-factor P&L tracking, prediction accuracy buckets                                                                                                                                                                                                                                                 |
| `decision-trace` | Full audit trail of composition + risk decisions                                                                                                                                                                                                                                                     |
| `event-store`    | Append-only JSONL event log                                                                                                                                                                                                                                                                          |
| `risk`           | Risk manager, circuit breakers, adaptive sizing                                                                                                                                                                                                                                                      |
| `portfolio`      | Global stance, Kelly sizing, risk budget enforcement                                                                                                                                                                                                                                                 |
| `positions`      | Position lifecycle (in-memory)                                                                                                                                                                                                                                                                       |
| `universe`       | Token profiles and lifecycle management                                                                                                                                                                                                                                                              |
| `execution`      | Modular pipeline: Sizer → Slippage → Profitability → Backend → Validator                                                                                                                                                                                                                             |
| `exec-paper`     | Paper trading backend (fixed/linear/depth-aware slippage)                                                                                                                                                                                                                                            |
| `arbitrage`      | Unified arb scanner + executor + backtest                                                                                                                                                                                                                                                            |
| `prediction`     | IMM, RBPF, stochastic vol, conformal prediction, expert aggregation                                                                                                                                                                                                                                  |
| `amm-math`       | Constant product, concentrated liquidity, LVR estimation, fee models                                                                                                                                                                                                                                 |
| `signal-core`    | Facade re-exporting 3 sub-crates: `dsp-filters` (H-inf, UKF, particle, wavelet, Fourier, Hilbert, Mellin, conformal, EMA), `market-detectors` (order flow, whale, cluster, model stress, spectral event), `signal-generator` (confidence, direction, trade gate, predictions, momentum, diagnostics) |
| `quant-core`     | Market-agnostic quant primitives: Monte Carlo, copulas, Black-Scholes + Greeks, Student-t fitting, Markowitz, Brier scoring, GARCH, EWMA, Hurst, ADF, jump detection, k-means                                                                                                                        |

### Factor Crates (20+ factors)

| Crate                     | Factor Name            | Role         | Description                                                 |
| ------------------------- | ---------------------- | ------------ | ----------------------------------------------------------- |
| `factor-swap-momentum`    | `swap-momentum`        | Primary      | Kalman-filtered swap velocity detection                     |
| `factor-price-trend`      | `price-trend`          | Confirmation | SMA/EMA trend detection                                     |
| `factor-order-flow`       | `order-flow`           | Confirmation | Order flow imbalance scoring                                |
| `factor-cluster-activity` | `cluster-activity`     | Primary      | Coordinated wallet cluster detection                        |
| `factor-depth-quality`    | `depth-quality`        | Filter       | Liquidity depth veto filter                                 |
| `factor-enhanced`         | `enhanced-filters`     | Primary      | 3-filter consensus: UKF + Particle + H-inf **(deprecated)** |
| `factor-enhanced`         | `hierarchical-filters` | Primary      | H-inf hierarchy + microstructure + convergence gate         |
| `factor-regime`           | `regime-detection`     | Filter       | Cycle detection, regime classification                      |
| `factor-ai`               | `ai-ensemble`          | Primary      | AI ensemble, DQN, LLM                                       |
| `factor-hawkes`           | `hawkes`               | Confirmation | Hawkes self-exciting process for swap cascades              |
| `factor-amm-state`        | `amm-state`            | Confirmation | LP repositioning + liquidity density signals                |

### Infrastructure Crates (6)

| Crate             | Purpose                                                    |
| ----------------- | ---------------------------------------------------------- |
| `proto`           | Protobuf codegen (prost + tonic) — Rust types + gRPC stubs |
| `artifact`        | Strategy artifact domain logic, TOML↔proto conversion      |
| `data-source`     | DataSourceAdapter + EventBus traits + built-in adapters    |
| `factor-registry` | Shared factor hydration for Lab + Engine                   |
| `pipeline-runner` | Generic pipeline execution loop                            |
| `signal-store`    | Signal storage + composition                               |

### Services (3)

| Crate             | Port | Purpose                                    |
| ----------------- | ---- | ------------------------------------------ |
| `shared-types`    | —    | Cross-service type definitions             |
| `shared`          | —    | Common types, Redis Streams client, config |
| `payment-service` | —    | Payment processing service                 |

> **Note:** `wallet-monitor` (port 4001) and `pricing-service` (port 4002) have been extracted to their own repositories. See `docs/REPOS.md`.

---

## 4. Factor System

### AlphaFactor Trait

```rust
pub trait AlphaFactor: Send + Sync {
    fn name(&self) -> &str;
    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal>;
    fn warmup_complete(&self) -> bool;
    fn reset(&mut self);
}
```

### Factor Roles

| Role         | Initiate Trade | Boost Confidence | Veto | Affects Execution |
| ------------ | -------------- | ---------------- | ---- | ----------------- |
| Primary      | Yes            | —                | —    | Yes               |
| Confirmation | No             | Yes (capped)     | —    | Yes               |
| Filter       | No             | No               | Yes  | Veto only         |
| Observer     | No             | No               | No   | No (paper only)   |

### Composition Flow

```
FactorInput → Pipeline (sequential, all enabled factors)
  → Vec<AlphaSignal>
    → Composer
      1. Aggregate primaries (accuracy-weighted direction + base confidence)
      2. Apply confirmations (boost up to amplification_cap)
      3. Apply filters (single opposing filter → veto, confidence = 0)
      4. Separate observers (record only)
    → ComposedSignal
      → Risk Manager → RiskVerdict → Execution
```

### Factor-to-Physical Thesis Mapping

| Factor               | Physical Referent                                       |
| -------------------- | ------------------------------------------------------- |
| Swap Momentum        | Rate of capital inflow ($/sec)                          |
| Cluster Activity     | Herd behavior intensity (coordinated wallet count)      |
| Order Flow Imbalance | Directional pressure (buy vs sell ratio)                |
| Price Trend          | Trend confirmation (deviation from equilibrium)         |
| Hierarchical Filters | Microstructure consensus (flow + whale + cluster)       |
| Regime Detection     | Phase of capital flow (trending / exhausting / chaotic) |
| Hawkes Process       | Cascade intensity (self-exciting swap sequences)        |
| AMM State            | LP behavior signal (repositioning = expect move)        |

Every state variable maps to a real quantity. The system models the physics of capital propagation, not statistical correlations.

> See `docs/strategy/THESIS.md` for the full causal chain and `docs/strategy/FACTOR_SYSTEM.md` for trait details and warmup requirements.

---

## 5. Signal Processing Pipeline

### H-Infinity Filters

Three-speed hierarchy in `signal-core`:

| Layer  | Purpose                                   |
| ------ | ----------------------------------------- |
| Fast   | High responsiveness, captures rapid moves |
| Medium | Balanced tracking                         |
| Slow   | Noise rejection, trend confirmation       |

Each filter maintains state `[price, velocity]`, P-matrix (uncertainty), innovation sequence, and adaptive gating. Minimax optimal — robust to model misspecification without assuming Gaussian noise.

### Convergence Gate

Both detectors must simultaneously fire to suppress signals:

| Detector      | Method                                                       | Purpose                         |
| ------------- | ------------------------------------------------------------ | ------------------------------- |
| ModelStress   | CUSUM sequential + Bayesian changepoint on H-inf innovations | Detects filter model breakdown  |
| SpectralEvent | Hilbert transform instantaneous frequency/phase coherence    | Detects phase reversal patterns |

### Microstructure Modules

| Module               | Source                                              | Purpose                           |
| -------------------- | --------------------------------------------------- | --------------------------------- |
| `OrderFlowIndicator` | Rolling window flow direction + `flow_momentum_ema` | Primary direction signal          |
| `WhaleDetector`      | Large-value transaction identification              | Override signal on whale activity |
| `ClusterDetector`    | Coordinated wallet activity detection               | Herd behavior confirmation        |

**Direction determination:** `flow_momentum_ema.signum()` when flow data active; falls back to `velocity_ema_medium`.

**Trade gate:** `(flow_signal ∥ whale_signal ∥ cluster_signal ∥ price_signal) && confidence > threshold`

### Confidence Calculation

Adaptive fusion of components including: `innovation_quality`, `velocity_freshness`, `filter_agreement`, `uncertainty_conf`, `regime_clarity`, `regime_penalty`, `reversal_penalty`, `swap_pressure_mult`, `volume_conf_mult`.

Exposed via `GET /api/diagnostics/confidence`.

### Prediction Engine

Five competing models with online learning:

| Model              | Technique                                              | Purpose                          |
| ------------------ | ------------------------------------------------------ | -------------------------------- |
| IMM                | 3 parallel Kalman branches (trending/ranging/volatile) | Regime-aware state estimation    |
| RBPF               | 200 particles with discrete regime + Kalman            | Stochastic regime switching      |
| Dual Filter        | Coupled price + volatility filters                     | Stochastic volatility modeling   |
| Conformal          | Distribution-free calibrated intervals                 | Prediction bounds (95% coverage) |
| Expert Aggregation | Hedge algorithm with exponential weight decay          | Model combination                |

**Horizons:** 300s, 1800s, 3600s — all using Hurst-driven mean-reversion with horizon-specific lookback windows.

**Validation loop:** Predictions validated at horizon → errors feed back to conformal wrapper, expert weights, and factor attribution → composer uses accuracy-weighted composition.

> See `docs/algorithms/prediction-engine.md` for formulas and `docs/algorithms/enhanced-filters.md` for hierarchical filter internals.

---

## 6. Risk Management

### Risk Check Pipeline (evaluated in order)

| Layer | Check                                                         | Action on Failure                    |
| ----- | ------------------------------------------------------------- | ------------------------------------ |
| 1     | Drawdown circuit breaker (3-tier: warning/critical/halt)      | Halve sizes → block buys → block all |
| 2     | Confidence gate                                               | Reject below threshold               |
| 3     | Position limits (max open, per-token exposure, total capital) | Reject buys                          |
| 4     | Rate limits (global per-hour + per-token, regime-adaptive)    | Reject                               |
| 5     | Adaptive parameters (stop-loss, take-profit, sizing)          | Adjust values                        |

### Adaptive Sizing

- **Stop-loss:** `base × regime_multiplier × vol_ratio`
- **Take-profit:** `base × regime_multiplier`
- **Position size:** `base × confidence × heat_factor × regime_factor × drawdown_factor`

### Per-Factor Circuit Breaker

Consecutive losing trades per factor → threshold reached → factor signals rejected. Win resets counter.

### Risk Verdict

```
AutoExecute(TradingSignal)   — passes all checks, auto-trade
QueueForApproval(signal)     — needs manual approval
Rejected(reason)             — blocked with reason string
```

> See `docs/algorithms/risk-management.md` for the full 5-layer pipeline and adaptive formulas.

---

## 7. Execution Pipeline

### 5-Stage Pipeline

```
ComposedSignal → OrderSizer → SlippageEstimator → ProfitabilityFilter
  → ExecutionBackend → PostTradeValidator → PostTradeReport
```

| Stage               | Trait                 | Purpose                       |
| ------------------- | --------------------- | ----------------------------- |
| OrderSizer          | `OrderSizer`          | Determine trade size          |
| SlippageEstimator   | `SlippageEstimator`   | Estimate expected slippage    |
| ProfitabilityFilter | `ProfitabilityFilter` | Reject unprofitable trades    |
| ExecutionBackend    | `ExecutionBackend`    | Execute trade (paper or real) |
| PostTradeValidator  | `PostTradeValidator`  | Validate fill quality         |

### Paper Trading Backend

Three slippage models in `exec-paper`:

| Model       | Behavior                     |
| ----------- | ---------------------------- |
| Fixed       | Constant basis points        |
| Linear      | Proportional to trade size   |
| Depth-aware | Uses AMM tick liquidity data |

### Engine Execution

- **Jupiter swap adapter** — optimal route aggregation
- **Jito bundle adapter** — MEV protection via bundle submission
- Configurable tip amount for Jito priority

---

## 8. Applications

### Lab (port 4100)

Full research environment with paper trading:

- **Factor pipeline** with all 20+ factors, hot-reload via `POST /api/strategy/reload`
- **Observer mode** — run factors without affecting trades
- **Replay mode** — offline JSONL event processing (`--replay <path>`)
- **Scenario generation** — synthetic crash/ramp/sideways data (`--generate <scenario>`)
- **Diagnostics** — 4 endpoints exposing filter state, confidence, predictions, convergence
- **Attribution** — per-factor P&L tracking and prediction accuracy
- **Decision traces** — full audit trail of every trading decision

CLI flags: `--replay`, `--generate`, `--output-json`, `--detail-log`, `--list-factors`, `--enable-factors`, `--disable-factors`

### Engine (port 4200)

Production execution with frozen strategy:

- No hot-reload, no observers
- Real execution via Jupiter swap and Jito bundles
- gRPC streaming: `DeployBot`, `StopBot`, `GetBotStatus`, `StreamPositions`, `StreamTrades`, `GetClusterHealth`
- Strict risk management

### Platform (port 4000)

Commercial gateway:

- JWT authentication, Stripe billing integration
- Tier-based access gates
- gRPC→REST proxy to Engine

---

## 9. API Reference

### Lab REST Endpoints (98+ routes)

| Method | Path                                   | Purpose                                   |
| ------ | -------------------------------------- | ----------------------------------------- |
| GET    | `/health`                              | Service health                            |
| GET    | `/api/mode`                            | Application mode (lab/engine)             |
| GET    | `/api/signals`                         | All active signals                        |
| GET    | `/api/signals/pending`                 | Signals awaiting approval                 |
| POST   | `/api/signals/{id}/approve`            | Approve pending signal                    |
| GET    | `/api/positions`                       | All positions (open + closed)             |
| GET    | `/api/positions/summary`               | Portfolio summary (PnL, counts, win rate) |
| GET    | `/api/metrics`                         | System metric counters                    |
| GET    | `/metrics`                             | Prometheus text format metrics            |
| GET    | `/api/factors`                         | All factors with scorecards               |
| GET    | `/api/factors/{name}/scorecard`        | Single factor P&L scorecard               |
| GET    | `/api/factors/{name}/accuracy`         | Factor prediction accuracy                |
| GET    | `/api/predictions`                     | Pending predictions                       |
| GET    | `/api/predictions/results`             | Per-factor accuracy summary               |
| GET    | `/api/experts/weights`                 | Expert aggregator weights                 |
| GET    | `/api/correlation`                     | Pairwise factor correlation matrix        |
| GET    | `/api/traces`                          | Recent 50 decision traces                 |
| GET    | `/api/events`                          | Recent 100 events                         |
| GET    | `/api/strategy`                        | Current strategy config                   |
| POST   | `/api/strategy/reload`                 | Hot-reload strategy from disk             |
| GET    | `/api/tracked-wallets`                 | Monitored wallets                         |
| POST   | `/api/backtest`                        | Run backtest (scenario or file)           |
| GET    | `/api/backtest/scenarios`              | List synthetic scenarios                  |
| GET    | `/api/execution/config`                | Execution pipeline config                 |
| POST   | `/api/execution/reload`                | Reload execution config                   |
| GET    | `/api/execution/history`               | Execution history + summary               |
| GET    | `/api/microstructure/state`            | Order flow, whales, clusters, convergence |
| GET    | `/api/price-history`                   | OHLCV candles                             |
| GET    | `/api/equity-curve`                    | Equity curve points                       |
| GET    | `/api/diagnostics/filter-state`        | H-inf filter layers (fast/medium/slow)    |
| GET    | `/api/diagnostics/confidence`          | Confidence component breakdown            |
| GET    | `/api/diagnostics/predictions`         | Per-horizon prediction internals          |
| GET    | `/api/diagnostics/convergence-history` | Convergence gate event timeline           |
| POST   | `/api/quant/brier-score`               | Brier score + log loss                    |
| POST   | `/api/quant/gbm`                       | GBM price simulation                      |
| POST   | `/api/quant/mc-option`                 | Monte Carlo option pricing                |
| POST   | `/api/quant/black-scholes`             | Black-Scholes + Greeks                    |
| POST   | `/api/quant/fit-t`                     | Student-t MLE fitting                     |
| POST   | `/api/quant/markowitz`                 | Portfolio optimization                    |
| POST   | `/api/quant/efficient-frontier`        | Efficient frontier                        |
| POST   | `/api/quant/copula-simulate`           | Copula simulation                         |

All responses use typed Rust structs with `#[typeshare]` → TypeScript codegen.

### Engine gRPC RPCs

| RPC                | Purpose                 |
| ------------------ | ----------------------- |
| `DeployBot`        | Deploy a strategy bot   |
| `StopBot`          | Stop a running bot      |
| `GetBotStatus`     | Query bot status        |
| `StreamPositions`  | Stream position updates |
| `StreamTrades`     | Stream trade events     |
| `GetClusterHealth` | Cluster health check    |

### Engine REST (minimal)

| Method | Path        | Purpose              |
| ------ | ----------- | -------------------- |
| GET    | `/health`   | Health check         |
| GET    | `/api/mode` | `{"mode": "engine"}` |
| GET    | `/metrics`  | Prometheus metrics   |

> See `docs/development/API_MAP.md` for handler locations and `docs/operations/API.md` for full response schemas.

---

## 10. Frontend Dashboard

### Tech Stack

- **Next.js 16** (App Router, Turbopack) at port 3001
- **React 19** with TypeScript strict mode
- **Recharts** for data visualizations
- **TradingView Lightweight Charts v5** for candlestick charts
- **Tailwind CSS** with dark theme

### Pages (17)

| Page           | Path              | Description                                                       |
| -------------- | ----------------- | ----------------------------------------------------------------- |
| Dashboard      | `/`               | Overview: metrics, equity curve, positions summary, factor scores |
| Market         | `/market`         | TradingView candlestick charts, token snapshots, rotation heatmap |
| Signals        | `/signals`        | Live signal feed with pending approval workflow                   |
| Positions      | `/positions`      | Position table with P&L, stop-loss/take-profit tracking           |
| Factors        | `/factors`        | Factor scorecards, accuracy stats, confidence breakdown           |
| Predictions    | `/predictions`    | Prediction results, expert weights, multi-horizon internals       |
| Correlation    | `/correlation`    | Pairwise factor correlation heatmap                               |
| Execution      | `/execution`      | Execution history, slippage analysis, pipeline config             |
| Microstructure | `/microstructure` | Order flow, whale signals, cluster activity, convergence          |
| Filters        | `/filters`        | H-inf filter state, P-matrix convergence, confidence waterfall    |
| Traces         | `/traces`         | Decision audit trail                                              |
| Events         | `/events`         | Append-only event log browser                                     |
| Strategy       | `/strategy`       | Strategy TOML viewer with hot-reload                              |
| Controls       | `/controls`       | Risk parameters, position summary, quick actions                  |
| Reports        | `/reports`        | Portfolio performance report                                      |
| Canvas         | `/canvas`         | Signal processing node-graph editor                               |
| Metrics        | `/metrics`        | System metric counters                                            |

### API Proxy Architecture

```
Browser → Next.js Proxy (/api/*) → Rust Lab Backend (:4100)
```

All API calls proxy through `app/lib/proxy.ts`. Frontend contains no business logic.

### Type Safety Pipeline

```
Rust structs (#[typeshare]) → scripts/generate-types.sh → frontend/app/lib/generated-types.ts (24 types)
```

---

## 11. Signal Processing Canvas

Interactive node-graph editor at `/canvas` built on React Flow.

### 23 Module Types (8 categories)

| Category           | Modules                                                                                                               |
| ------------------ | --------------------------------------------------------------------------------------------------------------------- |
| Data Sources (4)   | Price Feed, Swap Feed, OFI Feed, Cluster Feed                                                                         |
| Filters (1)        | H-inf Filter (fast/medium/slow variants)                                                                              |
| Spectral (2)       | Hilbert Transform, Mellin Transform                                                                                   |
| Detectors (2)      | CUSUM Detector, Spectral Event Detector                                                                               |
| Microstructure (3) | Order Flow, Whale Detector, Cluster Detector                                                                          |
| Aggregation (3)    | Confidence Calculator, Prediction Engine, Signal Composer                                                             |
| Decision (2)       | Trade Gate, Risk Manager                                                                                              |
| Diagnostics (6)    | Innovation Monitor, Momentum Consensus, Convergence Monitor, Precision Mode, Prediction Decomposer, Filter Comparison |

### 8 Pre-built Templates

1. Standard Pipeline
2. Microstructure Analysis
3. Full Pipeline
4. Spectral Research
5. Anomaly Detection Pipeline
6. Regime-Aware Microstructure
7. Prediction Deep Dive
8. Replay Analysis

### 17 Visualization Components

Each module has a dedicated Canvas2D visualization (200x120px) using `React.memo`. Located in `frontend/app/components/canvas/viz/`. Data sourced from existing diagnostics APIs — no backend changes required.

**CanvasEngine:** Polls at 2-second intervals, distributes snapshots to all active module visualizations.

---

## 12. Replay & Backtesting

### JSONL Event Format

Each line: `{"event_type": "<type>", "timestamp": <unix_seconds>, "payload": {…}}`

| event_type   | Consumed By                               | Key Payload Fields                                                     |
| ------------ | ----------------------------------------- | ---------------------------------------------------------------------- |
| `price`      | price-trend, hierarchical-filters, regime | `token_mint`, `price`, `timestamp`                                     |
| `swap`       | swap-momentum, hawkes                     | `wallet`, `action`, `token_in`, `token_out`, `amount_in`, `amount_out` |
| `ofi`        | order-flow                                | `token_mint`, `buy_volume`, `sell_volume`, `net_flow`                  |
| `cluster`    | cluster-activity                          | `token_mint`, `coordination_score`, `wallet_count`, `cluster_id`       |
| `pool_state` | depth-quality, amm-state                  | `pool_address`, `dex`, `current_tick`, `sqrt_price`, `tick_data`       |

Requirements: timestamps must be monotonically non-decreasing; price events must cover the full prediction horizon (up to +3600s after last signal).

### Replay CLI

```bash
cargo run -p lab -- --replay data.jsonl                        # Basic replay
cargo run -p lab -- --replay data.jsonl --output-json          # JSON output
cargo run -p lab -- --generate crash --steps 120 > crash.jsonl # Generate scenario
```

### Scenario Generation

| Scenario   | Behavior                   | Default Duration |
| ---------- | -------------------------- | ---------------- |
| `crash`    | Ramp +25%, then crash -60% | 120 steps (2h)   |
| `ramp`     | Steady +150% uptrend       | 200 steps (3.3h) |
| `sideways` | Oscillating +/-5%          | 100 steps (1.7h) |

Synthetic scenarios produce `price` + `ofi` events only. Factors requiring `swap`, `cluster`, or `pool_state` will not fire.

### 5-Stage Validation Pipeline

```
Stage 1: Smoke Test (synthetic) → pipeline runs, factors fire, no crashes
Stage 2: Single-Scenario Baseline (real data) → establish accuracy baseline
Stage 3: Multi-Scenario Stress Test → crash + ramp + sideways, no regressions
Stage 4: Cross-Asset Validation → different price scales
Stage 5: Parameter Sensitivity (optional) → sweep key parameters
```

Primary metric: `ev_bps` (Expected Value in basis points after 30bps round-trip costs).

> See `docs/operations/BACKTESTING.md` for the full manual including pass criteria and validation flow.

---

## 13. Strategy Configuration

### TOML Format

```toml
[metadata]
name = "strategy-name"
description = "..."

[[factors]]
name = "swap-momentum"        # Must match registered factor name
enabled = true
scope = ["SOL/*"]             # Token pair filter (empty = all)
role = "primary"              # primary | confirmation | filter | observer
weight = <weight>             # Confidence aggregation weight
ttl_seconds = <seconds>       # Signal time-to-live
# Optional: circuit_breaker_consecutive_losses, risk_budget_pct, params

[composition]
require_primary = true        # At least one primary must fire
amplification_cap = <cap>     # Max confirmation boost multiplier
correlation_warning_threshold = <threshold>

[risk]
max_position_size = <size>
max_open_positions = <count>
stop_loss_pct = <negative_pct>
take_profit_pct = <positive_pct>
```

### Hot-Reload (Lab only)

```bash
POST /api/strategy/reload     # Re-reads TOML, rebuilds pipeline
```

Path configured by `STRATEGY_PATH` env var. Engine mode uses frozen strategies — no hot-reload.

### Strategy Artifact Lifecycle

Lab (experiment, iterate, hot-reload) → Freeze (TOML→proto artifact) → Engine (deploy frozen, real execution)

> See `docs/strategy/STRATEGY_GUIDE.md` for full field reference and example configurations.

---

## 14. Infrastructure & Deployment

### Service Startup Order

1. **Redis** (6379) — must start first
2. **Wallet Monitor** (4001) — subscribes to Solana WebSocket, publishes swap/cluster events
3. **Pricing Service** (4002) — aggregates DEX prices, publishes price/OFI updates
4. **Lab or Engine** — consumes all streams, runs factor pipeline
5. **Frontend** (3001) — optional, connects to Lab/Engine API

### Environment Variables

| Variable           | Default                              | Description                          |
| ------------------ | ------------------------------------ | ------------------------------------ |
| `STRATEGY_PATH`    | `strategies/lab/solo-swap-test.toml` | Strategy TOML file                   |
| `PORT`             | `4000`                               | HTTP server port                     |
| `REDIS_URL`        | `redis://127.0.0.1:6379`             | Redis connection                     |
| `EVENT_STORE_PATH` | `data/lab-events.jsonl`              | Event log path                       |
| `RUST_LOG`         | `info`                               | Log level filter                     |
| `SOLANA_RPC_URL`   | —                                    | Solana RPC endpoint (wallet-monitor) |
| `HELIUS_API_KEY`   | —                                    | Helius API key (optional)            |
| `JITO_ENABLED`     | `false`                              | Enable Jito MEV protection           |

### Build & Test

```bash
cargo build --workspace                # Build all crates
cargo test --workspace                 # Run all tests
cargo clippy --workspace               # Lint
cd frontend && npm install && npm run dev  # Frontend
```

### Docker

```bash
cd docker && cp .env.example .env && docker compose up --build
```

### Monitoring

- **Prometheus metrics:** `GET /metrics` (text format)
- **Structured logging:** `RUST_LOG=debug cargo run -p lab`
- **Event store:** append-only JSONL at `EVENT_STORE_PATH`
- **Decision traces:** `GET /api/traces`
- **Grafana dashboards:** port 3010 (Docker deployment)

> See `docs/operations/OPERATIONS.md` for full deployment procedures and `docs/operations/DEPLOYMENT.md` for Docker configuration.

---

## Cross-Reference Index

| Topic                         | Detailed Document                      |
| ----------------------------- | -------------------------------------- |
| Architecture diagram          | `docs/architecture/ARCHITECTURE.md`    |
| Trading thesis                | `docs/strategy/THESIS.md`              |
| Factor system                 | `docs/strategy/FACTOR_SYSTEM.md`       |
| Strategy TOML                 | `docs/strategy/STRATEGY_GUIDE.md`      |
| API routes & handlers         | `docs/development/API_MAP.md`          |
| API response schemas          | `docs/operations/API.md`               |
| Operations & deployment       | `docs/operations/OPERATIONS.md`        |
| Backtesting manual            | `docs/operations/BACKTESTING.md`       |
| Developer guide               | `docs/development/DEVELOPER_GUIDE.md`  |
| Swap momentum algorithm       | `docs/algorithms/swap-momentum.md`     |
| Price trend algorithm         | `docs/algorithms/price-trend.md`       |
| Order flow algorithm          | `docs/algorithms/order-flow.md`        |
| Cluster activity algorithm    | `docs/algorithms/cluster-activity.md`  |
| Depth quality algorithm       | `docs/algorithms/depth-quality.md`     |
| Enhanced/hierarchical filters | `docs/algorithms/enhanced-filters.md`  |
| Hawkes process                | `docs/algorithms/hawkes.md`            |
| AMM state                     | `docs/algorithms/amm-state.md`         |
| Prediction engine             | `docs/algorithms/prediction-engine.md` |
| Signal composition            | `docs/algorithms/composition.md`       |
| Risk management               | `docs/algorithms/risk-management.md`   |
| Docker deployment             | `docs/operations/DEPLOYMENT.md`        |
| Frontend & canvas             | `frontend/README.md`                   |
