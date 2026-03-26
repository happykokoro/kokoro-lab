# API & Code Map

## REST Endpoints — Lab (port 4100)

All routes registered in `apps/lab/src/api/mod.rs` → `pub fn router()`, with handlers split across sub-modules (`signals.rs`, `positions.rs`, `metrics.rs`, `factors.rs`, `predictions.rs`, `strategy.rs`, `backtest.rs`, `execution.rs`, `microstructure.rs`, `chart_data.rs`, `diagnostics.rs`, `rebalance.rs`, `alerts.rs`, `polymarket.rs`, `custom_factors.rs`, `consensus.rs`, `universe.rs`, `tradfi.rs`, `mev.rs`, `intel.rs`, `copilot.rs`, `quant.rs`).

> **Note:** This table shows the core routes. The full Lab API has 98+ routes — see `apps/lab/src/api/mod.rs` for the complete list. Additional route groups include `/api/alerts/*`, `/api/polymarket/*`, `/api/rebalance/*`, `/api/consensus/*`, `/api/universe/*`, `/api/tradfi/*`, `/api/mev/*`, `/api/intel/*`, `/api/copilot/*`, `/api/custom-factors/*`, `/api/session/*`, `/api/stream`, `/api/filter-config`, `/api/swaps`, `/api/chains/*`, `/api/arbitrage/*`, `/api/quant/*`.

| Method | Path                                   | Handler                      | Purpose                                                                                                         |
| ------ | -------------------------------------- | ---------------------------- | --------------------------------------------------------------------------------------------------------------- |
| GET    | `/health`                              | `health()`                   | Service health check                                                                                            |
| GET    | `/api/mode`                            | `get_mode()`                 | Application mode (lab/engine)                                                                                   |
| GET    | `/api/signals`                         | `get_signals()`              | All active signals                                                                                              |
| GET    | `/api/signals/pending`                 | `get_pending_signals()`      | Signals awaiting approval                                                                                       |
| POST   | `/api/signals/{id}/approve`            | `approve_signal()`           | Approve a pending signal                                                                                        |
| GET    | `/api/positions`                       | `get_positions()`            | All positions (open + closed). Position includes optional `direction: string \| null` ("long", "short", "flat") |
| GET    | `/api/positions/summary`               | `get_positions_summary()`    | Portfolio summary (PnL, counts)                                                                                 |
| GET    | `/api/metrics`                         | `get_metrics()`              | System metric counters                                                                                          |
| GET    | `/metrics`                             | `get_prometheus_metrics()`   | Prometheus text format metrics                                                                                  |
| GET    | `/api/factors`                         | `get_factors()`              | All factors with scorecards                                                                                     |
| GET    | `/api/factors/{name}/scorecard`        | `get_factor_scorecard()`     | Single factor P&L scorecard                                                                                     |
| GET    | `/api/factors/{name}/accuracy`         | `get_factor_accuracy()`      | Factor prediction accuracy                                                                                      |
| GET    | `/api/predictions`                     | `get_predictions()`          | Pending predictions                                                                                             |
| GET    | `/api/predictions/results`             | `get_prediction_results()`   | Per-factor accuracy summary                                                                                     |
| GET    | `/api/experts/weights`                 | `get_expert_weights()`       | Expert aggregator weights                                                                                       |
| GET    | `/api/correlation`                     | `get_correlation()`          | Pairwise factor correlation                                                                                     |
| GET    | `/api/traces`                          | `get_traces()`               | Recent 50 decision traces                                                                                       |
| GET    | `/api/strategy`                        | `get_strategy()`             | Current strategy config                                                                                         |
| POST   | `/api/strategy/reload`                 | `reload_strategy()`          | Hot-reload strategy from disk                                                                                   |
| GET    | `/api/events`                          | `get_events()`               | Recent 100 events                                                                                               |
| GET    | `/api/tracked-wallets`                 | `get_tracked_wallets()`      | Monitored wallets                                                                                               |
| POST   | `/api/backtest`                        | `run_backtest_endpoint()`    | Run backtest                                                                                                    |
| GET    | `/api/backtest/scenarios`              | `list_scenarios()`           | List synthetic scenarios                                                                                        |
| GET    | `/api/execution/config`                | `get_execution_config()`     | Execution pipeline config                                                                                       |
| POST   | `/api/execution/reload`                | `reload_execution()`         | Reload execution config from disk                                                                               |
| GET    | `/api/execution/history`               | `get_execution_history()`    | Execution history + summary                                                                                     |
| GET    | `/api/microstructure/state`            | `get_microstructure_state()` | Microstructure indicators                                                                                       |
| GET    | `/api/price-history`                   | `get_price_history()`        | OHLCV candles (replay)                                                                                          |
| GET    | `/api/equity-curve`                    | `get_equity_curve()`         | Equity curve points (replay)                                                                                    |
| GET    | `/api/diagnostics/filter-state`        | `get_filter_state()`         | H-inf filter layer states                                                                                       |
| GET    | `/api/diagnostics/confidence`          | `get_confidence()`           | Confidence breakdown components                                                                                 |
| GET    | `/api/diagnostics/predictions`         | `get_predictions()`          | Prediction internals per horizon                                                                                |
| GET    | `/api/diagnostics/convergence-history` | `get_convergence_history()`  | Convergence gate event history                                                                                  |
| POST   | `/api/quant/brier-score`               | `quant_brier_score()`        | Brier score + log loss                                                                                          |
| POST   | `/api/quant/gbm`                       | `quant_gbm()`                | GBM price simulation                                                                                            |
| POST   | `/api/quant/mc-option`                 | `quant_mc_option()`          | Monte Carlo option pricing                                                                                      |
| POST   | `/api/quant/black-scholes`             | `quant_black_scholes()`      | Black-Scholes + Greeks                                                                                          |
| POST   | `/api/quant/fit-t`                     | `quant_fit_t()`              | Student-t MLE fitting                                                                                           |
| POST   | `/api/quant/markowitz`                 | `quant_markowitz()`          | Portfolio optimization                                                                                          |
| POST   | `/api/quant/efficient-frontier`        | `quant_efficient_frontier()` | Efficient frontier                                                                                              |
| POST   | `/api/quant/copula-simulate`           | `quant_copula_simulate()`    | Copula simulation                                                                                               |
| POST   | `/api/quant/garch`                     | `garch_endpoint()`           | GARCH(1,1) volatility fitting + 10-step forecast                                                                |
| POST   | `/api/quant/hurst`                     | `hurst_endpoint()`           | Hurst exponent via R/S analysis (trending/mean-reverting/random walk)                                           |
| POST   | `/api/quant/ewma`                      | `ewma_endpoint()`            | EWMA (RiskMetrics) volatility                                                                                   |
| POST   | `/api/quant/jump-detection`            | `jump_detection_endpoint()`  | Jump detection via bipower variation                                                                            |
| POST   | `/api/quant/autocorrelation`           | `autocorrelation_endpoint()` | Autocorrelation function at multiple lags                                                                       |
| POST   | `/api/quant/adf`                       | `adf_endpoint()`             | Augmented Dickey-Fuller stationarity test                                                                       |
| POST   | `/api/quant/kmeans`                    | `kmeans_endpoint()`          | K-means clustering (k-means++ init)                                                                             |
| POST   | `/api/quant/features`                  | `features_endpoint()`        | Streaming feature extraction (rolling stats, entropy, ROC)                                                      |

## REST Endpoints — Engine (port 4200)

Routes in `apps/engine/src/main.rs` and `apps/engine/src/api/mod.rs`:

| Method | Path                       | Purpose                                                         |
| ------ | -------------------------- | --------------------------------------------------------------- |
| GET    | `/health`                  | `{"status": "ok", "service": "engine"}`                         |
| GET    | `/api/mode`                | `{"mode": "engine"}`                                            |
| GET    | `/metrics`                 | Prometheus metrics (uptime, events, signals, trades, positions) |
| POST   | `/api/stop`                | Emergency stop — halt all processing                            |
| POST   | `/api/resume`              | Resume processing after emergency stop                          |
| GET    | `/api/safety`              | Safety state (emergency stop, daily PnL, position ceiling)      |
| GET    | `/api/positions`           | All engine positions                                            |
| GET    | `/api/positions/summary`   | Open position count + total PnL                                 |
| GET    | `/api/signals`             | Active signals                                                  |
| GET    | `/api/bots`                | List deployed bots                                              |
| GET    | `/api/bots/{id}/status`    | Single bot status                                               |
| GET    | `/api/bots/{id}/positions` | Positions for a specific bot                                    |
| GET    | `/api/attribution`         | Factor attribution scorecards                                   |

## Application Entry Points

### Lab — `apps/lab/src/main.rs`

1. Parse CLI args (clap): `--replay`, `--generate`, `--output-json`, `--output-tier`, `--enable-factors`, `--disable-factors`, `--list-factors`, `--diagnostics-file`
2. `--list-factors`: print compiled-in factors via `FactorRegistry`, exit
3. `--generate <scenario>`: write synthetic JSONL to stdout, exit
4. Load strategy from `STRATEGY_PATH` env var
5. Construct `AppState` (pipeline + composer + risk + positions + attribution)
6. `--replay <path>`: run offline pipeline, print results, exit
7. Live mode: spawn Redis Stream consumers, bind Axum HTTP server

### Engine — `apps/engine/src/main.rs`

1. Load frozen strategy from `STRATEGY_PATH`
2. Validate strategy, spawn Redis consumers
3. Bind Axum HTTP server (minimal routes)

## CIL Crate Public API

### Core Framework

| Crate         | Key Exports                                                                                                                                                                                             | Purpose                                                     |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| `factor-core` | `AlphaFactor` (trait), `AlphaSignal`, `Direction`, `FactorRole`, `FactorInput`, `FactorInputType`, `FactorConfig`, `ComposedSignal`, `CompositionConfig`, `CompositionDiagnostics`, `HorizonPrediction` | Trait definitions, signal types, config types               |
| `blackboard`  | `Blackboard`, `SharedBlackboard`, `new_shared_blackboard()`                                                                                                                                             | Thread-safe type-erased shared state                        |
| `pipeline`    | `Pipeline`                                                                                                                                                                                              | Sequential factor runner (`add_factor`, `process`, `reset`) |
| `composer`    | `Composer`, `Strategy`, `RiskConfig`, `StrategyMetadata`                                                                                                                                                | Role-based signal composition, strategy parsing             |

### Risk & Positions

| Crate       | Key Exports                                                                                                                                                                 | Purpose                                                              |
| ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| `risk`      | `RiskManager`, `RiskManagerConfig`, `AdaptiveRiskConfig`, `RiskVerdict`, `RiskCheckedSignal`, `SignalStatus`, `MarketContext`, `MarketRegime`, `PositionStore` (risk-level) | Signal evaluation against risk rules                                 |
| `portfolio` | `StanceEngine`, `GlobalStance`, `StanceMultipliers`, `KellySizer`, `RiskBudgetEnforcer`                                                                                     | Global stance management, Kelly sizing, budget enforcement           |
| `positions` | `PositionStore`                                                                                                                                                             | Position lifecycle (open, update PnL, close with SL/TP confirmation) |

### Observability

| Crate            | Key Exports                                                     | Purpose                                      |
| ---------------- | --------------------------------------------------------------- | -------------------------------------------- |
| `correlation`    | `CorrelationMonitor`, `CorrelationEntry`, `CorrelationMatrix`   | Pairwise factor correlation via FFT          |
| `attribution`    | `AttributionTracker`, `BucketedAccuracy`, `ProfitabilityBucket` | Per-factor P&L tracking, prediction accuracy |
| `decision-trace` | `DecisionTrace`, `TraceStore`, `FinalAction`                    | Full audit trail of trade decisions          |
| `event-store`    | `EventStore`, `Event`, `EventType`                              | Append-only JSONL event log                  |

### Prediction & Math

| Crate        | Key Exports                                                                                                                                                 | Purpose                                                    |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| `prediction` | `ConformalWrapper`, `ExpertAggregator`, `ImmFilter`, `RbpfFilter`, `DualFilter`, `NelderMead`, `PredictionStore`, `SignalTier`                              | Multi-model prediction, conformal calibration, auto-tuning |
| `amm-math`   | `constant_product_slippage()`, `concentrated_slippage()`, `estimate_lvr()`, `FeeModel`, `SlippageResult`, `liquidity_in_range()`, `directional_liquidity()` | AMM math models, slippage, LVR estimation                  |

### Specialized

| Crate        | Key Exports                                                                                                                                                                                                                                                                                                                                                                     | Purpose                                           |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------- |
| `universe`   | `TokenUniverseEngine`, `ProfileRegistry`, `UniverseConfig`                                                                                                                                                                                                                                                                                                                      | Token lifecycle management, attention scoring     |
| `execution`  | `ExecutionPipeline`, `OrderSizer` (trait), `SlippageEstimator` (trait), `ProfitabilityFilter` (trait), `ExecutionBackend` (trait), `PostTradeValidator` (trait), `ValidatedOrder`, `BackendExecutionResult`, `PostTradeReport`, `PipelineResult`, `ExecutionContext`, `CostModel`; legacy: `ExecutionAdapter` (deprecated), `PaperExecutor`, `TradeDecision`, `ExecutionResult` | Modular execution pipeline with composable traits |
| `exec-paper` | `PaperBackend` (`ExecutionBackend` impl), slippage models (fixed/linear/depth-aware)                                                                                                                                                                                                                                                                                            | Paper trading backend                             |
| `arbitrage`  | `scanner`, `executor`, `backtest` (modules)                                                                                                                                                                                                                                                                                                                                     | Cross-DEX arbitrage detection and execution       |

### Factor Crates

All implement the `AlphaFactor` trait from `factor-core`.

| Crate                     | Struct                                             | Typical Role | Input Type        |
| ------------------------- | -------------------------------------------------- | ------------ | ----------------- |
| `factor-swap-momentum`    | `SwapMomentumFactor`                               | Primary      | Swap              |
| `factor-price-trend`      | `PriceTrendFactor`                                 | Primary      | PriceUpdate       |
| `factor-order-flow`       | `OrderFlowFactor`                                  | Confirmation | OfiUpdate         |
| `factor-cluster-activity` | `ClusterActivityFactor`                            | Primary      | ClusterEvent      |
| `factor-depth-quality`    | `DepthQualityFactor`                               | Filter       | DepthUpdate       |
| `factor-enhanced`         | `EnhancedFilterFactor`, `HierarchicalFilterFactor` | Primary      | Swap, PriceUpdate |
| `factor-regime`           | `RegimeFactor`                                     | Observer     | PriceUpdate       |
| `factor-ai`               | `AIEnsembleFactor`                                 | Primary      | Various           |
| `factor-hawkes`           | `HawkesProcessFactor`                              | Primary      | Swap              |
| `factor-amm-state`        | `AmmStateFactor`                                   | Primary      | DepthUpdate       |

## API Response Types

All API handlers return typed response structs defined in `apps/lab/src/api/responses/`. Each struct derives `Serialize` for automatic JSON serialization. Key response types are annotated with `#[typeshare]` for automatic TypeScript type generation.

**Codegen pipeline:** Run `scripts/generate-types.sh` to regenerate `frontend/app/lib/generated-types.ts` from the Rust response structs. The frontend `apiClient.ts` imports from the generated types file.

**Response struct locations:**

- API responses: `apps/lab/src/api/responses/`
- State types (ConvergenceEvent, LabMode): `apps/lab/src/state.rs`
- Generated TypeScript: `frontend/app/lib/generated-types.ts`
