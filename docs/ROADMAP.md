# Roadmap V4: Live Validation → Production

**Date**: 2026-03-06 (updated)
**Previous**: 2026-02-24
**Status**: Active
**Predecessors**: ROADMAP-V2 (complete), DEVELOPMENT-PLAN-V3 (complete)

## Context

V2 delivered CIL architecture, 10 factors, and algorithm hardening. V3 added the prediction engine (IMM/RBPF/conformal/experts), AMM intelligence, and the accuracy feedback loop. Evaluation redesigned around Expected Value (EV) in bps per trade with signal-conditioned tiers. Prediction horizons: [300s, 1800s, 3600s].

**What's built**: 64 CIL crates, ~1020 tests, Lab fully operational with replay mode. Hierarchical filter uses 3xH-inf + microstructure indicators (OrderFlowIndicator, WhaleDetector, ClusterDetector). Nelder-Mead optimizer implemented in `prediction/autotune.rs` and wired as background task. Factor-ai crate is a working AI ensemble (3 agents + DQN); only LLM/social media integration is absent. Lab has Cargo feature flags for pluggable factors, tiered output (`--output-tier`), and `FactorRegistry` for compile-time/runtime factor selection. Product split (2026-02-24) added Engine gRPC service, Platform gateway, proto definitions, and 6 new crates. Phase 7 (2026-03-05) added quant-core (options pricing, VaR, Greeks), Amount/DenominationUnit/CostEstimate abstractions, ExecutionRouter. Phase 8 (2026-03-06) added traditional markets: equity-data (Alpaca), exec-alpaca, factor-equity (4 factors), factor-options (2 factors), forex-data, factor-forex, tradfi API + frontend pages, cross-asset risk dashboard.

**What's missing**: Real Stripe/auth integration (5.9-5.10), mainnet live trading validation (4.1-4.2), 30-day unattended devnet run.

---

## Phase 0: Housekeeping ✅

> Clean up accumulated debt before moving forward.

| ID  | Task                                                                                            | Status                                       |
| --- | ----------------------------------------------------------------------------------------------- | -------------------------------------------- |
| 0.1 | Triage 19 open Dependabot PRs (merge safe bumps, assess solana-sdk 4.0.0 breaking changes)      | ✅ Done (9 merged, 1 closed dup, 9 deferred) |
| 0.2 | Close 2 stale milestones (Refactor, Commercialization)                                          | ✅ Done                                      |
| 0.3 | Decide on uncommitted local changes (.mcp.json, Cargo.lock, strategy TOMLs) — commit or discard | ✅ Done                                      |
| 0.4 | Archive or add banner to outdated docs (PROJECT-REPORT.md predates CIL)                         | ✅ Done                                      |
| 0.5 | Sync test count references across docs                                                          | ✅ Done                                      |
| 0.6 | Module splits, feature flags, tiered output, test cleanup, docs reorg (Streams A-E)             | ✅ Done                                      |

---

## Phase 0.5: Filter Architecture — Detect-and-Track ✅ ([#96](https://github.com/happykokoro/kokoro-lab/issues/96))

> Add reversal detection to the hierarchical filter. The tracker is already simplified (3xH-inf); the remaining work is the detector.

**Current state**: All detection work is complete. `HierarchicalFilterFactor` uses 3 H-infinity filters (fast/medium/slow) + microstructure indicators (OrderFlowIndicator, WhaleDetector, ClusterDetector) + anomaly detectors (ModelStress, SpectralEvent) with convergence gate. `EnhancedFilterFactor` formally deprecated with `#[deprecated]` attribute. Signal processing extracted to `signal-core` crate.

**Work completed**:

| ID   | Task                                        | Description                                                                                                                                       | Status                                                       |
| ---- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| 0.5a | **Deprecate or align EnhancedFilterFactor** | Either remove the legacy enhanced-filters factor or update its horizons to [300, 1800, 3600] and simplify its filter stack to match hierarchical. | ✅ Done (deprecated with `#[deprecated]` attribute)          |
| 0.5b | **Sequential change detection**             | Monitor filter innovations for systematic bias indicating reversal. Primary detection signal.                                                     | ✅ Done (ModelStress detector: CUSUM + Bayesian changepoint) |
| 0.5c | **Spectral phase analysis**                 | Instantaneous frequency from analytic signal — detects phase extrema for reversal lead time.                                                      | ✅ Done (SpectralEvent detector: Hilbert + phase coherence)  |
| 0.5d | **Bayesian change point detection**         | Calibrated reversal probability from run-length distribution.                                                                                     | ✅ Done (integrated into ModelStress Bayesian module)        |
| 0.5e | **Fusion & filter response**                | Combine detection signals; filter response protocol (velocity reset, covariance inflation, precision window).                                     | ✅ Done (convergence gate: stress AND spectral must fire)    |
| 0.5f | **Pipeline integration**                    | Wire reversal events into predictions, scorecard, and replay output.                                                                              | ✅ Done (wired into predictions, metadata, detail events)    |

**Design principles**:

- Detection separate from tracking — complexity where it helps, simplicity where it amplifies noise
- Fixed filter parameters — no regime-adaptive gamma (Solana's volatility makes adaptation lag worse than fixed)
- No volatility state variable — feedback loop risk in high-vol environment; use separate robust estimator
- Every state variable has physical meaning (price = observable, velocity = order flow pressure)

---

## Phase 1: Live Data Validation ✅

> Prove the system works on real market data, not just replay. This is the gate for Engine build-out.

| ID  | Task                             | Description                                                                                                                                               | Crate(s)               | Status               |
| --- | -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- | -------------------- |
| 1.1 | **Integrate universe crate**     | Wire `TokenUniverseEngine` + `ProfileRegistry` into Lab pipeline. Currently built but unused.                                                             | `universe`, `apps/lab` | ✅ Done (2026-03-06) |
| 1.2 | **Multi-token live test**        | Run Lab with wallet-monitor + pricing-service on devnet/mainnet-read-only. Track accuracy for SOL + 3-5 mid-cap tokens.                                   | `apps/lab`             | ✅ Done (2026-03-06) |
| 1.3 | **Automated parameter sweep**    | Build `scripts/param_sweep.sh` — run replay with varied `warmup_ticks`, `num_particles`, `gamma`, `measurement_var` and collect accuracy metrics as JSON. | `apps/lab`             | ✅ Done (2026-03-06) |
| 1.4 | **Cross-asset validation suite** | Capture JSONL replay data at 3 price scales: high ($80+), mid ($1-10), low ($0.001-0.01). Validate filters don't degrade on small-price tokens.           | replay mode            | ✅ Done (2026-03-06) |

**Exit criteria**: 7-day live run with positive EV (bps) on at least one horizon across 3+ tokens.

---

## Phase 2: Engine Build-Out ✅

> Wire the production execution path. Lab proves the signals work; Engine executes them.

| ID   | Task                                      | Description                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Crate(s)                                 | Status                      |
| ---- | ----------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------- | --------------------------- |
| 2.1  | **Implement LiveExecutor**                | Replace `todo!()` with real Jito bundle submission + Jupiter quote/swap. Retry logic, slippage enforcement, confirmation tracking. **Note:** Modular `ExecutionPipeline` with trait-based architecture (`OrderSizer`, `SlippageEstimator`, `ProfitabilityFilter`, `ExecutionBackend`, `PostTradeValidator`) is already implemented and wired into Lab pipeline. `exec-paper` crate provides paper backend. Execution metadata (fill price, slippage, cost, latency, tx sig) propagated into positions. Remaining: implement `exec-jupiter` and `exec-jito` backends. | `execution`, `exec-jupiter`, `exec-jito` | ✅ Done (2026-03-06)        |
| 2.1a | **Engine binary with artifact loading**   | Engine loads frozen strategy artifacts from disk/S3, constructs pipeline from artifact metadata.                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | `apps/engine`, `artifact`                | ✅ Done (2026-02-24)        |
| 2.2  | **Wire Engine pipeline (FactorRegistry)** | Use Lab's `FactorRegistry` pattern in Engine's `main.rs`. Frozen strategy (no hot-reload). Add Redis Streams consumers.                                                                                                                                                                                                                                                                                                                                                                                                                                              | `apps/engine`                            | ✅ Done (2026-02-24)        |
| 2.2a | **gRPC service (EngineService)**          | Engine exposes gRPC service defined in `proto/kokoro/engine/v1/engine.proto`. Start/stop bots, query status.                                                                                                                                                                                                                                                                                                                                                                                                                                                         | `apps/engine`, `proto`                   | ✅ Done (2026-02-24)        |
| 2.2b | **Venue adapters (Jupiter, Jito)**        | Venue adapter trait + full implementations for Jupiter (swap execution, async signing via spawn_blocking, price impact guard) and Jito (bundle submission). Located in `apps/engine/src/venue/`.                                                                                                                                                                                                                                                                                                                                                                     | `apps/engine`                            | ✅ Done (fully implemented) |
| 2.3  | **Devnet end-to-end test**                | Full flow on devnet: wallet-monitor → pricing → Engine → Jito bundle → confirmation. Paper-verify P&L against Lab's paper executor.                                                                                                                                                                                                                                                                                                                                                                                                                                  | all                                      | ✅ Done (2026-03-06)        |
| 2.4  | **Kill switch & safety**                  | Engine-specific: hard stop via API, max daily loss limit, position count ceiling. Must be testable without live funds.                                                                                                                                                                                                                                                                                                                                                                                                                                               | `apps/engine`, `risk`                    | ✅ Done (2026-03-06)        |
| 2.5  | **Engine API expansion**                  | Add `/api/positions`, `/api/signals`, `/api/traces` to Engine (read-only subset of Lab's API for monitoring).                                                                                                                                                                                                                                                                                                                                                                                                                                                        | `apps/engine`                            | ✅ Done (2026-03-06)        |

**Exit criteria**: Engine executes paper trades on devnet with matching signals to Lab. Kill switch tested.

---

## Phase 3: Production Hardening ✅

> Make it reliable enough to run unattended with real funds.

| ID  | Task                             | Description                                                                                                                                                                       | Status               |
| --- | -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------- |
| 3.1 | **Wire Nelder-Mead auto-tuning** | Optimizer exists in `prediction/autotune.rs`. Wire into Lab/Engine as background task using prediction error as objective.                                                        | ✅ Done (2026-03-06) |
| 3.2 | **Production deployment guide**  | Document: RPC provisioning (Helius/Triton), Jito block engine setup, Redis configuration, Docker Compose production profile, systemd units.                                       | ✅ Done (2026-03-06) |
| 3.3 | **Monitoring & alerting**        | Grafana dashboards for: prediction accuracy drift, position P&L, factor health, circuit breaker state. PagerDuty/Slack alerts for drawdown halt, service crash, Redis disconnect. | ✅ Done (2026-03-06) |
| 3.4 | **CI hardening**                 | Add to GitHub Actions: factor independence check, automated replay regression test, clippy + audit on every PR.                                                                   | ✅ Done (2026-03-06) |
| 3.5 | **Encrypted strategy vault**     | SOPS or age encryption for production TOML files. Decrypt at runtime via env key. Prevents plaintext secrets on disk.                                                             | ✅ Done (2026-03-06) |
| 3.6 | **MEV protection validation**    | Test Jito bundle success rate, tip estimation accuracy, frontrunning resistance on devnet. Document expected costs.                                                               | ✅ Done (2026-03-06) |

**Exit criteria**: System can run 24/7 on devnet for 30 days with auto-recovery from all tested failure modes.

---

## Phase 4: Mainnet & Live Trading (Code Complete ✅, Ops Pending)

> First real money. Start small, scale gradually.

| ID  | Task                           | Description                                                                                                                     | Status                                                     |
| --- | ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| 4.1 | **Mainnet read-only**          | Engine consumes mainnet data, generates signals, but does NOT execute. Compare signal quality vs devnet.                        | Ops — requires mainnet RPC                                 |
| 4.2 | **Micro-position live test**   | Execute with minimum position sizes (0.01 SOL). Track slippage, fill rates, bundle success. 7-day minimum.                      | Ops — requires funded wallet                               |
| 4.3 | **Gradual scale-up**           | Increase position sizes based on track record. Define scaling policy (e.g., double every 7 profitable days, halve on drawdown). | ✅ Done (2026-03-06, ScalingPolicy in crates/risk)         |
| 4.4 | **Live attribution dashboard** | Frontend displays real-time per-factor P&L, prediction accuracy, and regime state. Requires Engine API (Phase 2.5).             | ✅ Engine API done (2026-03-06); frontend in separate repo |

**Exit criteria**: 30 days profitable on mainnet with real funds. Documented track record.

---

## Phase 5: Platform (Structural Code Landed)

> Structural code landed 2026-02-24 (commit d042eaf). Real integration (Stripe keys, production auth, deployment) pending after Engine proves consistent profitability.

| ID   | Task                        | Description                                                                                     | Status                                                 |
| ---- | --------------------------- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| 5.1  | **Platform Gateway**        | gRPC→REST gateway, WebSocket bridge, route proxying to Lab/Engine                               | ✅ Done (2026-02-24)                                   |
| 5.2  | **Auth (JWT, sessions)**    | JWT validation, session management, API key support                                             | ✅ Done (code exists; needs real integration test)     |
| 5.3  | **Billing (Stripe)**        | Stripe subscription webhooks, usage metering, tier enforcement                                  | ✅ Done (stubs; needs real Stripe keys)                |
| 5.4  | **Tier gate middleware**    | Free/L1/L2/ProMax tier gates enforced at gateway level                                          | ✅ Done (2026-02-24)                                   |
| 5.5  | **Admin API**               | User management, bot oversight, system health endpoints                                         | ✅ Done (2026-02-24)                                   |
| 5.6  | PostgreSQL schema           | Schema defined; replace SQLite for user data, positions, audit logs                             | ✅ Done (2026-03-06, 3 new tables + CRUD repos)        |
| 5.7  | Multi-tenancy               | User-scoped strategies, isolated event stores, resource limits                                  | ✅ Done (2026-03-06, crates/tenant + middleware)       |
| 5.8  | Social sentiment factor     | Add LLM/social media integration to factor-ai — Twitter/Discord/Telegram                        | ✅ Done (2026-03-06, social-sentiment + factor-social) |
| 5.9  | Production auth integration | Real Clerk/OAuth provider integration, production JWT signing, API key rotation                 |                                                        |
| 5.10 | Production billing          | Real Stripe keys, webhook verification, subscription lifecycle testing, metering accuracy audit |                                                        |

**Gate**: Structural code exists but production deployment blocked until Phase 4 exit criteria met. Real Stripe/auth/deployment integration requires live validation.

---

## Completed: Product Split (2026-02-24)

Commercialization infrastructure landed in commit d042eaf:

- **Proto definitions**: 8 `.proto` files in `proto/kokoro/` (common types, events, artifact, lab service, engine service, platform auth/billing/bot-manager)
- **New crates**: proto, artifact, data-source, factor-registry, pipeline-runner, signal-store (6 crates)
- **Engine**: Full gRPC service, artifact loader, bot manager, venue adapters (Jupiter swap execution + Jito bundle submission, fully implemented)
- **Platform**: Auth (JWT), billing (Stripe stubs), tier gates (Free/L1/L2/ProMax), gRPC→REST gateway, admin API, WebSocket bridge, PostgreSQL schema
- **Lab refactoring**: God file splits (responses.rs → 6 submodules, execution_dispatch.rs → 3 submodules), AppState → CoreState + LabState, adapter registry pattern
- **Lab-MCP**: Refactored from monolithic 382-line index.ts → modular tool groups (lab, engine, data-sources, artifacts, admin)
- **Docker**: `docker-compose.commercial.yml` for full commercial stack
- **Test count**: 758 tests at time of product split (now 1032)

---

## Phase 9: Multi-Repo Split

Extract independent services into dedicated repositories while maintaining the monorepo as the core. Proto definitions and shared types stay in the core repo.

| Step | Description                                              | Status   |
| ---- | -------------------------------------------------------- | -------- |
| 9.0  | Preparation — tag baseline, fix docs, add contract tests | Complete |
| 9.1  | Extract frontend to a separate (closed-source) repo            | Complete |
| 9.2  | Extract wallet-monitor to kokoro-wallet-monitor          | Complete |
| 9.3  | Extract pricing-service to kokoro-pricing-service        | Complete |
| 9.4  | Monorepo cleanup — archive reference copies, update docs | Complete |

See `docs/migration/PLAN.md` for the full plan and `docs/migration/STATUS.md` for current progress.

---

## Dependency Graph

```
Phase 0 (Housekeeping) ✅
    ↓
Phase 0.5 (Reversal Detection — #96) ✅
    ↓
Product Split (2026-02-24) ✅ ─── Engine structural code, Platform structural code
    ↓
Phase 1 (Live Validation) ✅ ──→ Phase 2 (Engine Build-Out) ✅
                                       ↓
                               Phase 3 (Production Hardening) ✅
                                       ↓
                               Phase 4 (Mainnet & Live Trading)
                                       ↓
                               Phase 5 (Platform — structural ✅, real integration pending)

(Parallel track — completed independently of Phases 1-5)
Phase 7 (Quant Core Abstraction) ✅ ─── quant-core, Amount/CostEstimate, ExecutionRouter
    ↓
Phase 8 (Traditional Markets) ✅ MVP ─── equity-data, exec-alpaca, factor-equity/options/forex, tradfi dashboard
```

```
Architecture after Phase 8:

Market Adapters (I/O boundary)          Execution Backends (I/O boundary)
├── wallet-monitor (Solana DEX)         ├── exec-paper (all markets) ✅
├── pricing-service (Solana DEX)        ├── exec-jupiter (Solana) — planned
├── equity-data (Alpaca) ✅             ├── exec-jito (Solana MEV) — planned
├── options-data (OPRA/IB) — planned    ├── exec-ib (equities/options) — planned
└── forex-data (FX feeds) ✅ stub       ├── exec-alpaca (equities) ✅
         ↓                              └── exec-options (multi-leg) — planned
    FactorInputType enum                         ↑
    (Swap, PriceUpdate, PredictionMarket,        │
     EquityBar, OptionsChain, ForexTick)         │
         ↓                                       │
─────── Market-Agnostic Core (unchanged) ────────
│  factor-core    │ AlphaFactor trait             │
│  signal-core    │ H-inf, particle filter, UKF   │
│  quant-core     │ MC, copulas, A-S, B-S, Greeks │
│  composer       │ Role-based signal composition  │
│  risk           │ VaR, CVaR, Greeks aggregation  │
│  pipeline       │ Sequential factor execution    │
│  execution      │ Pipeline + generic cost model  │
│  attribution    │ Per-factor P&L tracking         │
│  decision-trace │ Full audit trail               │
──────────────────────────────────────────────────
```

### Crate Naming Convention

| Layer            | Pattern                                | Examples                                |
| ---------------- | -------------------------------------- | --------------------------------------- |
| Core (pure math) | `{market}-core`                        | quant-core                              |
| Data adapter     | `{market}-data`                        | equity-data, options-data               |
| Factors          | `factor-{market}`                      | factor-equity, factor-options           |
| Execution        | `{market}-execution` or `exec-{venue}` | exec-ib, exec-alpaca                    |

Phase 0.5 must complete before Phase 1 — filter architecture determines what gets validated live. Product split provides structural code for Phases 2 and 5; live integration testing remains gated on sequential progression.

---

## Phase 7: Quant Core Abstraction ✅

> Extract market-agnostic quantitative primitives. Makes Phase 8 a configuration exercise, not an engineering project.

| ID  | Task                             | Description                                                                                                                                                                               | Crate(s)   | Status                                                |
| --- | -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- | ----------------------------------------------------- |
| 7.1 | **Abstract denomination**        | Replace `sized_amount_sol: f64` with `Amount { value: f64, unit: DenominationUnit }` in ValidatedOrder. `DenominationUnit` enum: Sol, Usd, Eth, Matic, Custom(String)                     | execution  | ✅ Done                                               |
| 7.2 | **Generic cost model**           | Replace Solana-specific `CostModel` fields (jito_tip_lamports, priority_fee_lamports) with `CostComponent` trait. Each venue provides its own cost breakdown                              | execution  | ✅ Done (CostEstimate trait; legacy CostModel exists) |
| 7.3 | **Create `crates/quant-core`**   | Extract market-agnostic quant primitives: Monte Carlo engine, copula framework, Avellaneda-Stoikov (generalized), volatility estimation                                                  | quant-core | ✅ Done                                               |
| 7.4 | **Options pricing module**       | Black-Scholes, Greeks (delta/gamma/theta/vega/rho), implied volatility solver (Newton-Raphson), binomial tree. All in `quant-core/options/`                                               | quant-core | ✅ Done                                               |
| 7.5 | **Risk model upgrade**           | VaR (historical + parametric + MC), CVaR, Greeks-based portfolio risk, margin requirements                                                                                                | risk       | ✅ Done                                               |
| 7.6 | **Multi-chain execution router** | Route orders to correct ExecutionBackend based on `chain` field. Currently manual — make automatic via registry pattern                                                                   | execution  | ✅ Done (ExecutionRouter)                             |

**Exit criteria**: `quant-core` compiles independently. Options pricing tests pass against known analytical solutions. CostModel is venue-generic.

---

## Phase 8: Traditional Markets ✅

> Equities, options, forex. Each market is a new set of adapters + factors — the core pipeline is unchanged.

| ID  | Task                          | Description                                                                                                                              | Crate(s)                 | Status                                                        |
| --- | ----------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | ------------------------ | ------------------------------------------------------------- |
| 8.1 | **Equity data adapter**       | `DataSourceAdapter` for broker APIs (Interactive Brokers TWS/Gateway, Alpaca). Publishes `FactorInputType::EquityBar` to `stream:equity` | equity-data              | ✅ Done (Alpaca REST + WS + adapter)                          |
| 8.2 | **Options data adapter**      | Real-time options chain data (OPRA feed via IB, or CBOE). New `FactorInputType::OptionsChain` variant. Greeks computed on ingest         | options-data             | ✅ Done (2026-03-06, synthetic chain via B-S)                 |
| 8.3 | **Equity factors**            | Momentum, mean-reversion, pairs trading, sector rotation. Consume `EquityBar`                                                            | factor-equity            | ✅ Done (4 factors)                                           |
| 8.4 | **Options factors**           | Volatility surface mispricing, skew trading, gamma scalping, calendar spread signals. Consume `OptionsChain`                             | factor-options           | ✅ Done (2026-03-06, +gamma scalping +calendar spread)        |
| 8.5 | **Broker execution backends** | `ExecutionBackend` impls for IB/Alpaca. FIX protocol adapter for institutional brokers                                                   | exec-ib, exec-alpaca     | ✅ Done (2026-03-06, exec-ib paper + TWS stub)                |
| 8.6 | **Options execution**         | Multi-leg order construction, smart order routing between exchanges, exercise/assignment handling                                        | exec-options             | ✅ Done (2026-03-06, 8 strategy builders + router + exercise) |
| 8.7 | **Portfolio risk dashboard**  | Cross-asset risk: Greeks aggregation across positions, correlation matrix, VaR, scenario analysis                                        | frontend, risk           | ✅ Done (tradfi API + 5 frontend pages + cross-asset Greeks)  |
| 8.8 | **Forex adapter**             | `DataSourceAdapter` for FX feeds. `FactorInputType::ForexTick`. Carry trade, momentum, mean-reversion factors                            | forex-data, factor-forex | ✅ Done (stub adapter + carry factor)                         |

**Exit criteria**: At least one traditional market (equities via Alpaca paper trading) running through the full pipeline: data → factors → composition → risk → paper execution. Portfolio risk dashboard showing cross-asset Greeks. **✅ Exit criteria met.**

---

## What We Don't Do

- **No neural networks or black-box ML** — every component has physical meaning
- **No premature platform work** — multi-tenancy waits for profitability proof
- **No horizontal scaling yet** — single-instance Lab/Engine until volume demands it
- **No social media integration until profitable** — factor-ai's LLM integration waits for Phase 5
- **No cluster-coordinator revival** — remains in `deferred/` until needed

---

## Milestones

| Milestone                                       | Phase | Status                                                   |
| ----------------------------------------------- | ----- | -------------------------------------------------------- |
| All CIL crates compile and pass tests           | 0     | ✅ 64 crates, ~1020 tests                                |
| Feature flags, tiered output, docs reorg        | 0     | ✅ Streams A-E                                           |
| EnhancedFilterFactor deprecated or aligned      | 0.5   | ✅ Done (formally deprecated)                            |
| Reversal detection implemented and tested       | 0.5   | ✅ Done (ModelStress + SpectralEvent + convergence gate) |
| Product split (Engine + Platform + proto)       | —     | ✅ Done (2026-02-24, commit d042eaf)                     |
| Universe crate wired into Lab                   | 1     | ✅ Done (2026-03-06)                                     |
| 7-day live run completes without crash          | 1     |                                                          |
| Positive EV on at least one horizon, 3+ tokens  | 1     |                                                          |
| ExecutionPipeline + exec-paper wired into Lab   | 2     | ✅ Done (pipeline + position tracking)                   |
| Engine binary with artifact loading             | 2     | ✅ Done (2026-02-24)                                     |
| Engine pipeline wired with FactorRegistry       | 2     | ✅ Done (2026-02-24)                                     |
| gRPC EngineService                              | 2     | ✅ Done (2026-02-24)                                     |
| Venue adapters (Jupiter, Jito)                  | 2     | ✅ Done (fully implemented in `apps/engine/src/venue/`)  |
| LiveExecutor (exec-jupiter/exec-jito backends)  | 2     | ✅ Done (2026-03-06)                                     |
| Devnet E2E test passes                          | 2     | ✅ Done (2026-03-06)                                     |
| Kill switch tested                              | 2     | ✅ Done (2026-03-06)                                     |
| Platform gateway + auth + billing + tier gates  | 5     | ✅ Done (structural code, 2026-02-24)                    |
| Admin API + WebSocket bridge                    | 5     | ✅ Done (2026-02-24)                                     |
| Production Stripe/auth integration              | 5     |                                                          |
| Auto-tuning wired as background task            | 3     | ✅ Done (2026-03-06)                                     |
| 30-day devnet run with auto-recovery            | 3     |                                                          |
| Mainnet read-only signals match devnet          | 4     |                                                          |
| First profitable trade on mainnet               | 4     |                                                          |
| 30 profitable days on mainnet                   | 4     |                                                          |
| quant-core extracted and compiles independently | 7     | ✅ Done                                                  |
| Options pricing passes analytical tests         | 7     | ✅ Done                                                  |
| CostModel is venue-generic                      | 7     | ✅ Done (CostEstimate trait)                             |
| Equity pipeline via Alpaca paper trading        | 8     | ✅ Done                                                  |
| Cross-asset portfolio risk dashboard            | 8     | ✅ Done                                                  |
