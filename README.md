# Kokoro Lab

[![CI](https://github.com/happykokoro/kokoro-lab/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/happykokoro/kokoro-lab/actions/workflows/ci.yml)
[![License: PolyForm Noncommercial 1.0.0](https://img.shields.io/badge/License-PolyForm--NC%201.0.0-blue.svg)](LICENSE)
[![Rust 1.95](https://img.shields.io/badge/rust-1.95-orange.svg)](rust-toolchain.toml)

A Rust quantitative trading framework for crypto and traditional markets:
20+ factor crates, a backtest engine with walk-forward and Monte Carlo
analysis, paper-trading execution with configurable slippage, an
event-sourced research workbench (Lab) and a separate live execution
robot (Engine), plus a Python research mirror over the same Redis
Streams and protobuf interfaces.

This is the self-hosted, open-source edition. It runs against historical
or local data out of the box; live on-chain pipelines require external
data services that are not bundled (see _Self-hosting_ below).

---

## Status

Under active development. APIs and crate boundaries still evolve.
Nothing here constitutes investment advice, and the framework is not
audited for production trading use. The proprietary SaaS shell
(multi-tenancy, billing, hosted UI) is not part of this repository.

`cargo check`, `cargo clippy --workspace -- -D warnings`, and
`cargo test --workspace` all pass against the pinned toolchain.

---

## What's inside

### Factor library — 20+ crates

Group | Crates | Techniques
--- | --- | ---
Trend / momentum | `factor-price-trend`, `factor-swap-momentum`, `factor-order-flow` | Moving averages, Kalman / UKF / particle filtering, order-flow imbalance
Microstructure | `factor-depth-quality`, `factor-amm-state` | Order-book depth analysis, AMM reserve and impermanent-loss modelling
On-chain behavioural | `factor-hawkes`, `factor-smart-money`, `factor-whale-flow`, `factor-cluster-activity`, `factor-social` | Hawkes self-exciting point processes for swap-cascade detection, smart-money / whale tracking, Louvain wallet clustering, on-chain social signal aggregation
Regime / risk | `factor-regime` | Volatility-and-trend regime classification (trending / ranging / volatile)
Traditional markets | `factor-equity`, `factor-options`, `factor-forex` | Equity factor signals, gamma-scalping setups, FX carry
AI / composite | `factor-ai`, `factor-enhanced`, `factor-consensus` | Learned factor ensembles, multi-sub-signal composites, crowd-aggregated predictors
Infrastructure | `factor-core`, `factor-registry`, `factor-sdk`, `factor-wasm` | The `AlphaFactor` trait, registry, in-tree SDK, and a WebAssembly runtime for user-uploaded factor modules

The `factor-hawkes` crate models swap arrival intensity as
`λ(t) = μ + Σ α exp(−β (t − tᵢ))` with configurable baseline,
excitation, decay, and cascade threshold
(`crates/factor-hawkes/src/lib.rs`).

### Quant tooling — `crates/quant-core`

- **Black–Scholes** option pricing with analytical Greeks (delta, gamma,
  theta, vega, rho) and a Newton–Raphson implied-volatility solver
  (`crates/quant-core/src/options.rs`).
- **Monte Carlo** with five variance-reduction techniques: importance
  sampling, antithetic variates, stratified sampling, control variates,
  and GBM path generation (`crates/quant-core/src/montecarlo.rs`).
- **Copulas** — Gaussian, Student-t, and Clayton families with
  rank-based fitting (`crates/quant-core/src/copula.rs`).
- **Time-series**: GARCH(1,1) with grid-search fitting and variance
  targeting, Hurst exponent (rescaled-range), EWMA volatility, jump
  detection, autocorrelation, ADF stationarity, k-means
  (`crates/quant-core/src/timeseries.rs`).
- **Portfolio**: Markowitz mean-variance, efficient frontier
  (`crates/quant-core/src/portfolio.rs`).
- **Scoring**: Brier score, ROC-AUC
  (`crates/quant-core/src/scoring.rs`).

### Prediction module — `crates/prediction`

- **IMM** (Interacting Multiple Model) — regime-conditional Kalman
  filters with persistent / mean-reverting / random-walk velocity
  models and probabilistic regime mixing.
- **RBPF** (Rao-Blackwellized Particle Filter) — particle filtering
  with marginalised Kalman updates and effective-sample-size
  resampling.
- **Stochastic-volatility** dual filter.
- **Conformal prediction** wrappers for calibrated intervals.
- **Expert aggregation** of heterogeneous predictors with weights
  tuned via Nelder–Mead optimisation
  (`crates/prediction/src/autotune.rs`).

### AMM math — `crates/amm-math`

Constant-product (`xy = k`) slippage and price-impact, concentrated-
liquidity tick traversal with per-level liquidity consumption, and
fixed-or-volatility-scaled fee models (`crates/amm-math/src/lib.rs`).

### Backtest engine — `crates/backtest-engine`

- **`BacktestRunner`** — single-pass replay over historical price data.
- **`ParameterOptimizer`** — grid or random search over factor and
  composition parameter ranges.
- **`WalkForwardAnalyzer`** — rolling train / test windows with
  parameter retraining at each step.
- **`MonteCarloSimulator`** — randomised path generation for
  confidence intervals on backtest outcomes.

Exposed at the API as `POST /api/backtest`,
`POST /api/backtest/walk-forward`, `POST /api/backtest/optimize`,
`POST /api/backtest/monte-carlo`, plus an async job queue
(`POST /api/backtest/submit` → `GET /api/backtest/jobs/{id}`).

### Paper trading — `crates/exec-paper`

Three slippage models, all configurable per strategy:

- `Fixed { bps }` — constant basis-point slippage.
- `Linear { base, size_factor }` — base + size-proportional impact.
- `DepthAware { base, depth, exponent }` — square-root impact model
  parameterised by liquidity depth.

Orders that exceed a configured slippage tolerance are rejected before
the simulated fill (`crates/exec-paper/src/lib.rs`).

### Event store and replay — `crates/event-store`

Append-only JSONL log of `Signal`, `CompositionDecision`,
`RiskDecision`, `TradeExecution`, `ParameterChange`, `FactorEnabled` /
`Disabled`, `StrategyReload`, `PositionOpened`, `PositionClosed`. Query
by event type, time range, or limit. The full decision pipeline can be
replayed deterministically against a recorded JSONL stream — this is
how regression tests for factor changes work.

### Custom factors via WebAssembly

`apps/lab/src/api/custom_factors.rs` accepts multipart uploads of
compiled WASM modules (max 5 MB) that implement the factor SDK
contract; `crates/factor-wasm` provides the runtime. Strategies can
reference user-uploaded factors by ID alongside the in-tree ones.

### Alerts — `apps/lab/src/alerts/channels.rs`

Telegram (MarkdownV2), Discord (embeds), Slack (formatted blocks), and
generic webhooks (custom headers). Each channel exposes test and
status verification endpoints. Routing rules and thresholds are
configured at runtime.

### Lab HTTP / WebSocket API — `apps/lab`

Axum-based, ~30 route groups including:

- `/api/signals/*` — pending / approved signals, manual approve / reject
- `/api/positions/*` — open positions, history, summary, force-close
- `/api/factors/*` — factor list and per-factor scorecard / accuracy
- `/api/predictions/*` — current predictions and historical accuracy
- `/api/backtest/*` — single-pass, async job queue, walk-forward, Monte Carlo, optimise
- `/api/execution/*` — current execution config, reload, fill history
- `/api/diagnostics/*` — filter state, confidence distribution, prediction diagnostics, convergence history
- `/api/rebalance/*` — drift, plan, targets, execute
- `/api/alerts/*` — channel CRUD, preferences, history, test
- `/api/custom-factors/*` — WASM factor upload / list / delete
- `/api/consensus/*` — crowd-signal aggregation across contributors
- `/api/quant/*` — Black–Scholes, MC option pricing, GBM, fit-T, Markowitz,
  efficient frontier, copula simulation, GARCH, Hurst, EWMA, jump
  detection, autocorrelation, ADF, k-means, feature extraction
- `/api/price-history` — OHLCV in TradingView widget format
  (`{time, open, high, low, close, volume}`)
- `/api/equity-curve` — equity curve points
- `/api/mev/*` — MEV bot deploy / list / stop / status
- `/api/intel/*` — whale, smart-money, token-flow, wallet-cluster intel
- `/api/copilot/*` — chat, history, trace analysis, factor / strategy generation (BYOK LLM)
- `/api/strategy/*`, `/api/correlation`, `/api/traces`, `/api/events` — strategy and trace inspection
- `/api/replay/run` — replay a strategy TOML over a JSONL event recording.
  This is the hook the external visual canvas builder calls — strategy
  TOML can be authored programmatically, by hand, or serialised from a
  node-graph editor.
- `/api/universe/*` — token-universe coverage and per-token profiles
- `/api/chains/*`, `/api/arbitrage/cross-chain` — multi-chain stats
- `/api/tradfi/*` — equity / options / forex positions, Greeks, VaR, stress
- `/api/session/*` — research session save / restore
- `/api/stream` — Server-Sent Events for real-time updates
- `/api/metrics`, `/metrics`, `/health` — Prometheus and health

Per-IP rate-limited at 20 req / 60 s; permissive CORS by default
(restrict at deploy time).

### Engine — `apps/engine`

A separate, lean live-execution binary. Loads a frozen strategy
artifact (`.binpb`, `.json`, or `.toml`), initialises the factor
registry, consumes approved signals from Redis Streams, runs the
composition and risk pipeline, and dispatches orders through one of
the venue adapters:

- **Jito** — Solana bundle submission with tip optimisation and
  bundle-landed metrics (`apps/engine/src/venue/jito.rs`).
- **Jupiter** — Solana DEX aggregator quote / swap / dynamic compute
  units (`apps/engine/src/venue/jupiter.rs`).
- **Alpaca** and **Interactive Brokers** — placeholder traits for
  US equities / multi-asset; not production-tested.

Auto-execution is disabled by default; require `AUTO_EXECUTE=true` to
arm. Bot count is capped (default 10).

### Strategy format

TOML with `metadata`, `factors` (with role: primary, confirmation,
filter, observer), `composition` (require-primary, amplification cap,
correlation-warning threshold), and `risk` (per-position cap, max open,
stop-loss, take-profit). Sample templates in `strategies/templates/`
(`balanced`, `aggressive`, `conservative`, `equity`, `hierarchical`).

`crates/artifact` serialises strategies to a binary protobuf
(`.binpb`) the Engine consumes — same content, faster to parse,
cryptographically hashable.

### Python research workbench — `lab-py`

A FastAPI mirror of the Lab API in Python
(`lab-py/src/kokoro_lab/app.py`, default port 4100). Ports a subset of
the factors and the full quant toolkit (Black–Scholes, Monte Carlo,
statistics, portfolio, copulas, GARCH); consumes the same Redis
Streams as the Rust Lab and produces signals in the same format.
Useful for fast iteration on factor logic before promoting changes
back into Rust.

### Multi-chain primitives

`crates/chain-adapter` defines the trait. `crates/evm-adapter`
contains configuration scaffolding for Ethereum, Base, Arbitrum, and
Polygon — RPC integration is at the service layer rather than in this
crate. Solana is the only chain currently exercised end-to-end.

### Tests

`find . -name '*.rs' -exec grep -hc '#\[test\]\|#\[tokio::test\]' {} +`
totals **1,044 test functions across 182 test files** at release.
Categories: unit (factor logic, quant primitives, composition rules),
integration (pipeline end-to-end, API routes), backtest replay tests,
and Python ↔ Rust signal-format parity tests.

---

## Getting started

### Build

```bash
git clone https://github.com/happykokoro/kokoro-lab.git
cd kokoro-lab
cargo build --workspace
cargo test --workspace
```

The repo pins Rust 1.95 via `rust-toolchain.toml`; rustup will install
it on first invocation.

### Run the Lab locally

```bash
docker compose -f docker/docker-compose.yml up -d redis postgres
cargo run -p lab
```

Lab listens on `:4100` by default. With no live data feed, only the
static and replay endpoints (`/api/replay/run`, `/api/backtest/*`,
`/api/quant/*`) are useful — point
[kokoro-pricing-service](https://github.com/happykokoro/kokoro-pricing-service) and
[kokoro-wallet-monitor](https://github.com/happykokoro/kokoro-wallet-monitor)
at the same Redis to populate live streams.

### Run a backtest from the CLI

The Lab can synthesize a deterministic price scenario, then replay it
through the full factor and signal pipeline:

```bash
# Generate a synthetic sideways scenario.
cargo run -p lab --release -- --generate sideways --steps 120 > /tmp/sideways.jsonl

# Replay it. Use --output-json for a machine-readable summary.
cargo run -p lab --release -- --replay /tmp/sideways.jsonl --output-json
```

Other built-in scenarios: `ramp`, `cycle`, `noise`. See `apps/lab/src/replay/`
for the full list.

### Run the Python Lab

```bash
cd lab-py
uv sync
uv run uvicorn kokoro_lab.app:app --port 4100
```

---

## Self-hosting

The bundled `docker-compose.yml` brings up Redis and Postgres locally.
For live on-chain data, point at the two companion services (also
open-source):

- **[kokoro-pricing-service](https://github.com/happykokoro/kokoro-pricing-service)** —
  multi-DEX price aggregator (Jupiter, Raydium, Orca, Pyth) that
  publishes price updates, OFI, and pool state to Redis Streams.
- **[kokoro-wallet-monitor](https://github.com/happykokoro/kokoro-wallet-monitor)** —
  Solana wallet-monitor that subscribes to tracked wallets, parses
  Jupiter / Raydium / Orca / PumpFun swaps, and publishes detected
  swaps and wallet-cluster events to Redis Streams.

Without those, the Lab and Engine still build, test, and run
backtests against historical or synthesized data — they just won't
see live on-chain events.

For AI-assistant access to the Lab and pricing data via the Model
Context Protocol, see
**[lab-mcp](https://github.com/happykokoro/lab-mcp)** — a
TypeScript MCP server exposing 95+ tools (signals, factors,
predictions, backtests, quant primitives, and more) to any
MCP-compatible client.

### Components not in this open-source release

- **Frontend dashboard** (the React Flow visual strategy canvas, the
  signals/positions/factors UI) — still being polished and not
  publicly available yet. If you need access for evaluation or to
  build something against the API, contact the maintainer (see
  `SECURITY.md` for the disclosure email or open a discussion). The
  strategy schema is in this repo (`crates/artifact`); any frontend
  that produces a valid strategy TOML can drive the Lab via
  `POST /api/replay/run` and the `POST /api/backtest/*` endpoints.
- **Liquidation bot and other DeFi yield strategies** — moved to the
  Capricorn project, a DeFi brokerage / aggregation platform. See
  [capricorn.happykokoro.com](https://capricorn.happykokoro.com) for
  the project home.

---

## Architecture at a glance

```
┌──────────────┐     Redis Streams      ┌──────────────┐
│ Lab          │ ── pending-signals ───▶│ Engine       │
│ (research)   │ ◀── trade-executions ──│ (live)       │
│ port 4100    │                        │ port 4200    │
└──────┬───────┘                        └──────┬───────┘
       │ HTTP / WS                             │
       ▼                                       ▼
   Postgres                                 Venues:
   (history)                                Jito / Jupiter
                                            Alpaca / IB
```

Lab and Engine share the factor registry, composition rules, risk
manager, and event store. Lab is read-mostly + paper trading; Engine
is live execution. Neither depends on the other at runtime.

```
Cargo workspace layout:
  apps/
    lab/        — research workbench (HTTP/WS API, paper trading)
    engine/     — live execution robot
  crates/
    factor-*    — 20+ factor implementations
    signal-*    — signal pipeline (filters, composer, generator, store)
    prediction  — IMM, RBPF, conformal, expert aggregation
    quant-core  — Black–Scholes, MC, copulas, GARCH, k-means, VaR
    amm-math    — on-chain pricing primitives
    backtest-*  — replay, walk-forward, MC, optimise
    exec-*      — execution adapters (paper, alpaca, ib, options)
    chain-adapter, evm-adapter, onchain-intel
    factor-sdk, factor-wasm — extension points
  services/
    shared      — Redis Streams, config loader
    shared-types— proto / serde
  proto/        — protobuf definitions
  lab-py/       — Python research mirror
  strategies/   — TOML templates
  docker/       — compose files, Dockerfiles, Prometheus config
  config/       — devnet defaults
```

---

## Contributing

Pull requests welcome under the same license. Please:

1. Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`,
   and `cargo test --workspace` before opening a PR. The pinned Rust
   1.95 toolchain in `rust-toolchain.toml` ensures local and CI agree.
2. For new factors, implement `AlphaFactor` (`crates/factor-core`) and
   register in `crates/factor-registry`. Include tests at unit and
   replay-integration levels.
3. For execution adapter changes, mirror the existing `crates/exec-*`
   crate structure and keep paper-trading behaviour identical to live
   except for the fill source.

See `SECURITY.md` for vulnerability disclosure.

---

## License

PolyForm Noncommercial 1.0.0. The full text is in `LICENSE`. In
short: you may use, modify, and redistribute the software for any
**non-commercial** purpose. Commercial use — including offering this
software (or a derivative) as part of a paid service — requires a
separate licence from the copyright holder.
