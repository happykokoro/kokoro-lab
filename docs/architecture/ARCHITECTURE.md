# System Architecture

## Overview

Quantitative alpha framework for Solana trading. Factor-based signal composition with CIL (Clean Integration Layer) crates provides modular, testable business logic independent of I/O.

Three application tiers:

- **Lab** (research) -- full pipeline with paper trading, correlation tracking, attribution, decision traces
- **Engine** (production) -- frozen strategy, strict risk, real execution, no observers
- **Platform** (port 4000) -- fully operational: JWT auth, Stripe billing, tier gates, gRPC→REST proxy, admin API

## Architecture Diagram

```
Solana Blockchain (WebSocket + RPC)
         |
         v
┌─────────────────┐     ┌──────────────────┐
| Wallet Monitor   |     | Pricing Service   |
| (port 4001)      |     | (port 4002)       |
└────────┬─────────┘     └────────┬──────────┘
         |                        |
         v                        v
┌──────────────────────────────────────────────┐
|          Redis Streams (11 active)            |
| swaps | price-updates | ofi-updates          |
| cluster-events | token-discovery             |
| pool-state | polymarket | equity-bars          |
| approved-signals | arb-opportunities          |
└────────────────────┬─────────────────────────┘
                     |
                     v
┌──────────────────────────────────────────────┐
|     Lab (4100) / Engine (4200) / Platform (4000)|
|  ┌──────────────┐  ┌──────────────────────┐  |
|  | Factor        |  | Factor               |  |
|  | Pipeline      |  | Crates (20+ factors) |  |
|  | (sequential)  |  | swap-momentum, ...   |  |
|  └───────┬───────┘  └──────────────────────┘  |
|          v                                     |
|  ┌──────────────┐  ┌──────────────────────┐  |
|  | Composer      |  | Correlation Monitor  |  |
|  | (role-based)  |  | (pairwise tracking)  |  |
|  └───────┬───────┘  └──────────────────────┘  |
|          v                                     |
|  ┌──────────────┐  ┌──────────────────────┐  |
|  | Prediction    |  | Replay Engine         |  |
|  | Engine        |  | (offline JSONL        |  |
|  | (microstruc.) |  |  event processing)    |  |
|  └───────┬───────┘  └──────────────────────┘  |
|          v                                     |
|  ┌──────────────┐  ┌──────────────────────┐  |
|  | Risk Manager  |  | Attribution Tracker  |  |
|  | (constraints) |  | (per-factor P&L)     |  |
|  └───────┬───────┘  └──────────────────────┘  |
|          v                                     |
|  ┌──────────────┐  ┌──────────────────────┐  |
|  | Execution     |  | Decision Trace       |  |
|  | Pipeline      |  | (audit trail)        |  |
|  | (sizer →      |  |                      |  |
|  |  slippage →   |  |                      |  |
|  |  profitability |  |                      |  |
|  |  → backend →  |  |                      |  |
|  |  validator)   |  |                      |  |
|  └──────────────┘  └──────────────────────┘  |
└──────────────────────────────────────────────┘
                     |
                     v
┌──────────────────────────────────────────────┐
|         Frontend Dashboard (port 3001)        |
|  Market | Signals | Positions | Factors      |
|  Correlation | Canvas | Traces | Events      |
|  Strategy | Wallets | Metrics                 |
└──────────────────────────────────────────────┘
```

## Crate Inventory

### CIL Crates (pure business logic, no I/O)

| Crate              | Purpose                                                                                                                                                                                                                                                                                                                    |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `factor-core`      | AlphaFactor trait, AlphaSignal, Direction, FactorRole, FactorConfig, ComposedSignal                                                                                                                                                                                                                                        |
| `blackboard`       | Shared read-only state for factor processing                                                                                                                                                                                                                                                                               |
| `pipeline`         | Sequential factor execution, collects signals                                                                                                                                                                                                                                                                              |
| `composer`         | Role-based signal composition (Primary/Confirmation/Filter/Observer)                                                                                                                                                                                                                                                       |
| `correlation`      | Pairwise factor correlation monitoring                                                                                                                                                                                                                                                                                     |
| `attribution`      | Per-factor P&L attribution tracking                                                                                                                                                                                                                                                                                        |
| `decision-trace`   | Full audit trail of composition + risk decisions                                                                                                                                                                                                                                                                           |
| `event-store`      | Append-only JSONL event log                                                                                                                                                                                                                                                                                                |
| `risk`             | Risk manager, circuit breakers, position store, market context                                                                                                                                                                                                                                                             |
| `portfolio`        | Global stance, Kelly sizing                                                                                                                                                                                                                                                                                                |
| `positions`        | Position lifecycle (in-memory)                                                                                                                                                                                                                                                                                             |
| `universe`         | Token profiles, lifecycle management                                                                                                                                                                                                                                                                                       |
| `execution`        | Modular execution pipeline: `OrderSizer`, `SlippageEstimator`, `ProfitabilityFilter`, `ExecutionBackend`, `PostTradeValidator` traits + `ExecutionPipeline` orchestrator                                                                                                                                                   |
| `exec-paper`       | Paper trading backend with configurable slippage model (fixed/linear/depth-aware)                                                                                                                                                                                                                                          |
| `arbitrage`        | Unified arb scanner + executor + backtest                                                                                                                                                                                                                                                                                  |
| `prediction`       | IMM, RBPF, stochastic vol, conformal prediction, expert aggregation, auto-tuning, SignalTier/ProfitabilityBucket classification, EV-based evaluation                                                                                                                                                                       |
| `amm-math`         | Constant product, concentrated liquidity, LVR estimation, fee models                                                                                                                                                                                                                                                       |
| `signal-core`      | Facade re-exporting 3 sub-crates: `dsp-filters` (H-inf, UKF, particle, wavelet, Fourier, Hilbert, Mellin, conformal, EMA), `market-detectors` (order flow, whale, cluster, model stress, spectral event, swap/volume trackers), `signal-generator` (confidence, direction, trade gate, predictions, momentum, diagnostics) |
| `dsp-filters`      | DSP filter library: H-inf, UKF, particle filter, wavelet, Fourier, Hilbert, Mellin, conformal prediction, precision fusion, EMA utility, streaming feature extraction                                                                                                                                                      |
| `market-detectors` | Market event detectors: order flow, whale, cluster, model stress, spectral event, swap tracker, volume tracker, reversal monitor                                                                                                                                                                                           |
| `signal-generator` | Signal generation engine: confidence calculation, direction determination, trade gating, predictions, momentum, diagnostics                                                                                                                                                                                                |
| `quant-core`       | Market-agnostic quant primitives: Monte Carlo, GBM, copulas, Black-Scholes + Greeks, Student-t fitting, Markowitz, Brier scoring, GARCH(1,1), EWMA, Hurst exponent, ADF, jump detection, k-means clustering                                                                                                                |
| `proto`            | Protobuf codegen (prost + tonic) — Rust types + gRPC stubs                                                                                                                                                                                                                                                                 |
| `artifact`         | Strategy artifact domain logic, TOML↔proto conversion                                                                                                                                                                                                                                                                      |
| `data-source`      | DataSourceAdapter + EventBus traits + built-in adapters                                                                                                                                                                                                                                                                    |
| `factor-registry`  | Shared factor hydration for Lab + Engine                                                                                                                                                                                                                                                                                   |
| `pipeline-runner`  | Generic pipeline execution loop                                                                                                                                                                                                                                                                                            |
| `signal-store`     | Signal storage + composition                                                                                                                                                                                                                                                                                               |

### Factor Crates (implement AlphaFactor trait)

| Crate                     | Factor Name          | Registered | Description                                                                |
| ------------------------- | -------------------- | :--------: | -------------------------------------------------------------------------- |
| `factor-swap-momentum`    | swap-momentum        |    Yes     | Kalman-filtered swap detection + safety checks                             |
| `factor-price-trend`      | price-trend          |    Yes     | SMA/EMA trend detection                                                    |
| `factor-order-flow`       | order-flow           |    Yes     | Order flow imbalance analysis                                              |
| `factor-cluster-activity` | cluster-activity     |    Yes     | Coordinated wallet cluster detection                                       |
| `factor-depth-quality`    | depth-quality        |    Yes     | Liquidity depth scoring                                                    |
| `factor-enhanced`         | enhanced-filters     |    Yes     | 3-filter consensus: UKF + Particle + H-inf **(deprecated)**                |
| `factor-enhanced`         | hierarchical-filters |    Yes     | Microstructure-based: H-inf filters + order flow + whale/cluster detection |
| `factor-regime`           | regime-detection     |    Yes     | Cycle detection, regime classification                                     |
| `factor-ai`               | ai-ensemble          |    Yes     | AI ensemble, DQN, LLM                                                      |
| `factor-hawkes`           | hawkes               |    Yes     | Hawkes self-exciting process for swap cascade modeling                     |
| `factor-amm-state`        | amm-state            |    Yes     | LP repositioning + liquidity density change signals                        |

### Applications

| App             | Port | Purpose                                                                             |
| --------------- | ---- | ----------------------------------------------------------------------------------- |
| `apps/lab`      | 4100 | Research: full pipeline, paper trading, observers, hot-reload, dashboards           |
| `apps/engine`   | 4200 | Production: frozen strategy, real execution, no observers                           |
| `apps/platform` | 4000 | Fully operational: JWT auth, Stripe billing, tier gates, gRPC→REST proxy, admin API |

### Active Services (I/O adapters)

> **Note:** `wallet-monitor` and `pricing-service` have been extracted to their own repositories (`kokoro-wallet-monitor` and `kokoro-pricing-service`). The `services/wallet-monitor/` and `services/pricing-service/` directories in this repo are read-only reference copies. All active development happens in the standalone repos. See `docs/REPOS.md` for the full repository topology.

| Service           | Port | Purpose                                            |
| ----------------- | ---- | -------------------------------------------------- |
| `services/shared` | --   | Common types, Redis Streams client, config loading |

> **Note:** Wallet Monitor (port 4001) and Pricing Service (port 4002) have been extracted to their own repositories (`kokoro-wallet-monitor` and `kokoro-pricing-service`). Frontend (port 3001) has been extracted to `kokoro-lab-frontend`. See `docs/REPOS.md` for the full repository topology.

Dashboard tabs: Dashboard, Market, Signals, Positions, Factors, Predictions, Correlation, Execution, Microstructure, Filters, Canvas, Traces, Events, Strategy, Controls, Reports, Metrics.

### Signal Processing Canvas

Interactive node-graph editor for composing and visualizing signal processing pipelines. 23 module types across 8 categories, 17 visualization components, 8 pre-built templates.

**Module categories** (23 types): Data Sources (4), Filters (1), Spectral (2), Detectors (2), Microstructure (3), Aggregation (3), Decision (2), Diagnostics (6).

**Diagnostic modules** (passive, display-only): Innovation Monitor, Momentum Consensus, Convergence Monitor, Precision Mode, Prediction Decomposer, Filter Comparison.

**Templates** (8): Standard Pipeline, Microstructure Analysis, Full Pipeline, Spectral Research, Anomaly Detection Pipeline, Regime-Aware Microstructure, Prediction Deep Dive, Replay Analysis.

All data sourced from existing diagnostics endpoints (`/api/diagnostics/*`, `/api/microstructure/state`). Engine polls at 2s intervals and distributes snapshot data to nodes based on module type. Implementation: `frontend/app/lib/canvas/` (types, modules, engine, templates, api) + `frontend/app/components/canvas/viz/` (17 visualization components).

### Type Safety

All API responses are typed Rust structs (`apps/lab/src/api/responses/`). Key types annotated with `#[typeshare]` enable automatic TypeScript generation via `scripts/generate-types.sh` → `frontend/app/lib/generated-types.ts`. This eliminates hand-written type drift between backend and frontend.

### Diagnostics Subsystem

Four endpoints expose algorithm internals from the hierarchical-filters signal metadata:

- `/api/diagnostics/filter-state` — H-infinity filter layers (fast/medium/slow): state vector, P-matrix, innovation, gain, gating status
- `/api/diagnostics/confidence` — 11-component confidence breakdown (innovation quality, velocity freshness, filter agreement, etc.)
- `/api/diagnostics/predictions` — Per-horizon prediction internals (300s/1800s/3600s): drift, mean-reversion, damping, conformal bands, Hurst exponent
- `/api/diagnostics/convergence-history` — Convergence gate timeline: model stress, spectral event magnitude, signal suppression events

Handlers in `apps/lab/src/api/diagnostics.rs` extract from `AppState.active_signals` metadata. Convergence events recorded in `consumers/signal_storage.rs`.

## Redis Streams

### Active Streams (11)

| Stream                     | Publisher                       | Consumer(s)          | Payload                  |
| -------------------------- | ------------------------------- | -------------------- | ------------------------ |
| `stream:swaps`             | wallet-monitor                  | lab, pricing-service | `DetectedSwap`           |
| `stream:price-updates`     | pricing-service                 | lab                  | `PriceUpdate`            |
| `stream:ofi-updates`       | pricing-service                 | lab                  | OFI snapshots            |
| `stream:cluster-events`    | wallet-monitor                  | lab                  | Cluster trading activity |
| `stream:token-discovery`   | wallet-monitor, pricing-service | lab                  | New token notifications  |
| `stream:approved-signals`  | lab/engine                      | (future executor)    | `TradingSignal`          |
| `stream:arb-opportunities` | arb scanner                     | arb executor         | Arbitrage opportunities  |
| `stream:pool-state`        | pricing-service                 | lab                  | Pool state snapshots     |
| `stream:polymarket`        | polymarket-data adapter         | lab                  | Prediction market data   |
| `stream:equity-bars`       | equity-data adapter             | lab                  | Equity bar data          |
| `stream:social-sentiment`  | social-sentiment adapter        | lab                  | Social sentiment data    |

### Deprecated Streams (deferred with cluster-coordinator)

`stream:cluster-opportunities`, `stream:cluster-results`, `stream:cluster-heartbeat`

### Consumer Groups

Each service uses its own consumer group:

| Service         | Consumer Group       |
| --------------- | -------------------- |
| wallet-monitor  | `wallet-monitor`     |
| pricing-service | `pricing-service`    |
| lab             | `lab-consumer-group` |

## Factor System

See [strategy/FACTOR_SYSTEM.md](../strategy/FACTOR_SYSTEM.md) for the full factor reference (trait, roles, warmup, composition flow) and [strategy/THESIS.md](../strategy/THESIS.md) for the trading thesis and factor-to-physical mapping. Strategy TOML reference: [strategy/STRATEGY_GUIDE.md](../strategy/STRATEGY_GUIDE.md).

## Deferred Services

The following are preserved in `deferred/` and excluded from the workspace build:

| Directory                                                          | Reason                                                  |
| ------------------------------------------------------------------ | ------------------------------------------------------- |
| `signal-engine/`                                                   | Original monolith, replaced by CIL crates + apps        |
| `auth-service/`                                                    | Commercial auth stack, deferred until Platform          |
| `cluster-coordinator/`                                             | Bot fleet management, deferred until horizontal scaling |
| `position-tracker/`                                                | Migrated to `crates/positions/`                         |
| `arbitrage-scanner/`, `arbitrage-executor/`, `arbitrage-backtest/` | Merged into `crates/arbitrage/`                         |
| `contract/`                                                        | Anchor smart contract, maintained independently         |
| `polymarket-arb/`                                                  | Standalone, unrelated to core alpha framework           |

## Infrastructure

> **Note:** Wallet Monitor and Pricing Service are deployed from their own repositories (`kokoro-wallet-monitor`, `kokoro-pricing-service`). They communicate with Lab/Engine exclusively via Redis Streams -- no source-level dependency on this repo at runtime.

| Service         | Port | Purpose                            | Repo                      |
| --------------- | ---- | ---------------------------------- | ------------------------- |
| Redis           | 6379 | Message broker (Streams)           | Infrastructure            |
| Wallet Monitor  | 4001 | WebSocket + swap detection (Rust)  | kokoro-wallet-monitor     |
| Pricing Service | 4002 | Multi-DEX price aggregation (Rust) | kokoro-pricing-service    |
| Lab             | 4100 | Research application (Rust)        | kokoro-lab (this)   |
| Engine          | 4200 | Production execution (Rust)        | kokoro-lab (this)   |
| Frontend        | 3001 | Next.js dashboard (TypeScript)     | kokoro-lab-frontend |
