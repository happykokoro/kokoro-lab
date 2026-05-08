# Kokoro Alpha Lab — Technical Architecture

> A production-grade quantitative alpha research platform for Solana DeFi, built from scratch by a solo developer. 170K lines of code across 70 Rust workspace members and 80 Next.js pages.

---

## At a Glance

| Metric                    | Value                                                                                                    |
| ------------------------- | -------------------------------------------------------------------------------------------------------- |
| Total source code         | **170,000+ lines**                                                                                       |
| Rust code                 | **76,000 lines** across **70 workspace members** (64 crates + 3 apps + 3 services)                       |
| Frontend code             | **61,000 lines** of TypeScript/React                                                                     |
| Binary services           | **4** in this workspace (Lab, Engine, Platform, Payment). Wallet Monitor and Pricing are separate repos. |
| API endpoints             | **132** route registrations                                                                              |
| Frontend pages            | **80** distinct pages                                                                                    |
| gRPC services             | **5** services, **31 RPC methods**                                                                       |
| Signal processing factors | **17** pluggable factor modules                                                                          |
| SQL migrations            | **14** schema versions                                                                                   |
| Redis event streams       | **11** active pub/sub channels                                                                           |
| Unit tests                | **~1020**                                                                                                |
| Docker services           | **10** containers orchestrated                                                                           |
| Proto definitions         | **9** .proto files                                                                                       |
| Rust dependencies         | **905** packages (transitive)                                                                            |

---

## System Architecture

```
                    ┌──────────────────────────────────────────────────┐
                    │                   Frontend                       │
                    │        Next.js 16 · React 19 · 80 pages         │
                    │     shadcn/ui · Tailwind 4 · Framer Motion      │
                    └─────────────┬──────────────┬────────────────────┘
                                  │ REST/SSE     │ REST
                    ┌─────────────▼──────┐ ┌─────▼─────────────┐
                    │     Lab  :4100     │ │  Platform  :4000   │
                    │  Factor Pipeline   │ │  Auth · Billing    │
                    │  gRPC :50051       │ │  Tier Gates · Proxy│
                    └────────┬───────────┘ └────────┬───────────┘
                             │ gRPC                  │ gRPC
                    ┌────────▼───────────┐           │
                    │   Engine  :4200    │◄──────────┘
                    │  Frozen Strategy   │
                    │  Live Execution    │
                    │  gRPC :50052       │
                    └────────────────────┘
                             │
              ┌──────────────┼──────────────┐
              │              │              │
    ┌─────────▼────┐ ┌──────▼──────┐ ┌────▼──────────┐
    │Wallet Monitor│ │  Pricing    │ │   Payment     │
    │  WebSocket   │ │  Jupiter    │ │   USDC/Stripe │
    │  :4001       │ │  Raydium    │ │   Codes       │
    └──────┬───────┘ │  Orca :4002 │ └───────────────┘
           │         └──────┬──────┘
           │                │
    ┌──────▼────────────────▼──────┐
    │        Redis Streams         │
    │  11 event channels, pub/sub  │
    └──────────────────────────────┘
```

---

## Backend — Rust

### Why Rust

- **Zero-cost abstractions** — signal processing filters (H-infinity, Kalman, Particle) run in tight loops with no GC pauses
- **Type-safe financial logic** — direction enums, tier types, and position states are enforced at compile time
- **Fearless concurrency** — async Tokio runtime handles WebSocket streams, gRPC, Redis consumers, and HTTP servers in a single binary
- **Single build, 6 binaries** — one `cargo build --release` compiles the entire workspace; each service is a slim statically-linked binary

### Workspace Structure (70 members)

```
apps/           3 application binaries
  lab/            Research lab — factor pipeline, paper trading, hot-reload strategies
  engine/         Execution engine — frozen strategies, real DEX execution (Jupiter/Jito)
  platform/       Gateway — auth (Argon2 + JWT), billing, tier gates, gRPC-to-REST proxy

services/       3 shared libraries + payment service
  payment-service/  USDC on-chain payments, activation codes, Stripe integration
  shared/           Redis Streams client, common types, config
  shared-types/     Cross-service type definitions

crates/         64 library crates (Clean Integration Layer)
  (see Factor System and Signal Processing sections below)

lab-py/         Python Lab (FastAPI port of Rust Lab)
```

### Clean Integration Layer (CIL)

The core business logic lives in **64 pure library crates** with zero I/O dependencies. This means:

- Every crate is independently testable without mocking databases or network
- The same factor code runs identically in Lab (paper trading) and Engine (live execution)
- Strategies can be backtested offline using `--replay events.jsonl`
- Custom factors can be compiled to WASM and loaded at runtime

---

## Signal Processing Pipeline

```
Solana WebSocket (Geyser) → Wallet Monitor → Redis Streams
  → Factor Pipeline (N pluggable factors via AlphaFactor trait)
    → Composer (role-based signal composition)
      → Risk Manager (constraints, circuit breakers, Kelly sizing)
        → Paper Executor (Lab) or DEX Adapter (Engine: Jupiter/Jito)
```

### Factor System (17 modules)

Each factor implements the `AlphaFactor` trait and is assigned a role:

| Factor               | Role         | Algorithm                                                                        |
| -------------------- | ------------ | -------------------------------------------------------------------------------- |
| **swap-momentum**    | Primary      | Kalman-filtered swap velocity and direction detection                            |
| **price-trend**      | Primary      | EMA-based trend deviation with confidence scaling                                |
| **order-flow**       | Confirmation | Normalized order flow imbalance (OFI) thresholding                               |
| **cluster-activity** | Confirmation | Coordinated wallet cluster scoring (coordination > 0.7)                          |
| **smart-money**      | Confirmation | Multi-wallet consensus from historically profitable wallets                      |
| **whale-flow**       | Confirmation | Large exchange inflow/outflow tracking (accumulation vs distribution)            |
| **hawkes**           | Confirmation | Self-exciting point process: λ(t) = μ + Σ α·exp(-β·(t-tᵢ)) for cascade intensity |
| **amm-state**        | Confirmation | LP repositioning conviction + liquidity density gap detection                    |
| **depth-quality**    | Filter       | Liquidity depth veto: blocks signals when depth < 0.3 or slippage > 200bps       |
| **enhanced**         | Filter       | Hierarchical H-infinity + microstructure adapter                                 |
| **regime**           | Observer     | Cycle detection: trend / mean-reversion / ranging / volatile classification      |
| **ai**               | Observer     | AI ensemble: trend-following + mean-reversion + risk + DQN agents with voting    |
| **consensus**        | Observer     | Privacy-preserving community directional aggregation                             |
| **factor-sdk**       | Extension    | WASM-targeting SDK for user-built custom factors                                 |
| **factor-wasm**      | Extension    | Runtime WASM module loader → native AlphaFactor trait objects                    |

### Composition Engine

Factors are composed using a **role-based system**:

- **Primary** — generates directional signals (buy/sell)
- **Confirmation** — amplifies primary signals when agreeing, dampens when disagreeing
- **Filter** — veto power: blocks signals that fail quality checks
- **Observer** — metadata enrichment, no direct signal influence

Configuration per strategy:

```toml
[composition]
require_primary = true
amplification_cap = 1.2
correlation_warning_threshold = 0.65
```

### Advanced Signal Processing (`signal-core`)

A chain-agnostic, zero-I/O signal processing library implementing:

**Filters:**

- H-infinity (robust optimal) filter
- Unscented Kalman Filter (UKF)
- Particle Filter (Sequential Monte Carlo)
- Hodrick-Prescott trend decomposition
- Precision-weighted signal fusion
- Fourier spectral analysis
- Wavelet transform
- Hilbert transform (instantaneous amplitude/phase)
- Mellin transform (scale-invariant frequency analysis)

**Detectors:**

- Coordinated cluster trading detection
- Order flow imbalance calculation
- Price reversal monitoring
- Spectral anomaly event detection
- Swap velocity and momentum tracking
- Volume profile analysis
- Whale wallet activity detection
- Model stress / regime stress indicators

**Other:**

- Conformal prediction intervals
- Filter warmup state management
- Full diagnostic instrumentation (convergence history, confidence tracking)

---

## Platform Gateway

### Authentication

- **Password hashing**: Argon2id (memory-hard, timing-safe)
- **Access tokens**: JWT HS256, 5-minute expiry
- **Refresh tokens**: JWT in httpOnly Secure cookie, 7-day expiry, automatic rotation
- **Token reuse detection**: If a revoked refresh token is replayed, ALL user sessions are immediately revoked (security measure against token theft)
- **Login throttling**: Per-email rate limiting to prevent brute force
- **2FA**: TOTP-based (Google Authenticator compatible), with backup codes

### Billing & Monetization

- **USDC on-chain payments**: Solana SPL token transfers monitored by vault watcher
- **Stripe integration**: Credit card checkout sessions
- **Activation codes**: KKR-XXXX format, admin-generated, time-limited
- **Tier system**: Free → Starter → Pro → Enterprise → Developer Beta
- **Usage metering**: API call tracking per user, per day

### Tier-Gated Access

- Middleware extracts JWT, resolves user tier
- Each API endpoint declares minimum tier requirement
- Admin access via `ADMIN_USER_IDS` environment variable (decoupled from billing tier)

### gRPC Proxy

- Platform acts as a REST-to-gRPC gateway for Lab and Engine
- Frontend makes REST calls → Platform translates to gRPC → routes to internal services
- WebSocket bridge for real-time streaming (signals, positions, trades)

---

## Frontend — Next.js 16

### Stack

- **Framework**: Next.js 16 (App Router) with React 19
- **Language**: TypeScript (strict mode)
- **UI**: shadcn/ui component library + Tailwind CSS 4
- **State**: Zustand stores (auth, SSE, workspace preferences)
- **Animations**: Framer Motion (page transitions, scroll reveals)
- **Charts**: Recharts + TradingView widget embeds
- **Icons**: Lucide React
- **Real-time**: Server-Sent Events (SSE) for live signal/position streaming
- **Canvas**: ReactFlow for node-based strategy editor

### Page Count: 80 pages

| Workspace   | Pages | Description                                                                                                                                                                                                                          |
| ----------- | ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Lab         | 23    | Dashboard, signals, factors, predictions, copilot, backtest (runner/jobs/results), strategy (editor/compare), events, traces, filters, canvas, workspace, correlation, reports, consensus, custom factors, rebalance, audit, metrics |
| Market      | 17    | Crypto spot/futures/options, stocks, indices, ETFs, forex, bonds, commodities, movers, macro, calendar, news, technicals, NFTs, on-chain intel                                                                                       |
| Engine      | 8     | Dashboard, positions, execution, controls, MEV bots, wallets, services health, live feed, metrics                                                                                                                                    |
| Marketplace | 5     | Browse, strategy detail, leaderboard, my strategies, publish                                                                                                                                                                         |
| Billing     | 6     | Overview, USDC payment wizard, redeem codes, my codes, usage, pricing                                                                                                                                                                |
| Settings    | 4     | Preferences, security (2FA), API keys, alerts                                                                                                                                                                                        |
| Auth        | 2     | Login, register                                                                                                                                                                                                                      |
| Other       | 4     | Landing page, dashboard, pricing, 404                                                                                                                                                                                                |
| Admin       | 4     | Users, subscriptions, revenue/usage, system health                                                                                                                                                                                   |

### Frontend-Backend Proxy Architecture

- Next.js API routes act as a Backend-for-Frontend (BFF) proxy
- `AUTH_BACKEND_URL` → Platform (auth, billing, admin)
- `BACKEND_URL` → Lab (signals, positions, factors)
- Cookie forwarding for httpOnly refresh tokens
- API key injection for service-to-service auth

---

## Data Infrastructure

### PostgreSQL 16

- 14 schema migrations (users, sessions, payments, marketplace, usage metering, on-chain intelligence)
- Platform-managed via sqlx compile-time migration embedding
- Row-level security through application-layer tier checks

### Redis 7

- 11 active event streams (pub/sub):

| Stream                     | Publisher                | Consumer     |
| -------------------------- | ------------------------ | ------------ |
| `stream:swaps`             | Wallet Monitor           | Lab, Pricing |
| `stream:price-updates`     | Pricing Service          | Lab          |
| `stream:ofi-updates`       | Pricing Service          | Lab          |
| `stream:cluster-events`    | Wallet Monitor           | Lab          |
| `stream:token-discovery`   | Wallet Monitor, Pricing  | Lab          |
| `stream:pool-state`        | Pricing Service          | Lab          |
| `stream:equity-bars`       | Equity Data Adapter      | Lab          |
| `stream:social-sentiment`  | Social Sentiment Adapter | Lab          |
| `stream:approved-signals`  | Lab / Engine             | Executor     |
| `stream:arb-opportunities` | Arb Scanner              | Arb Executor |

- Consumer groups with delivery guarantees
- 512MB memory limit with eviction policy

---

## Protocol Buffers & gRPC

9 proto definitions, 5 gRPC services, 31 RPC methods:

| Service             | Methods                                                   | Notable                    |
| ------------------- | --------------------------------------------------------- | -------------------------- |
| `LabService`        | Signals, positions, factors, strategy reload, diagnostics | 3 server-streaming methods |
| `EngineService`     | Deploy/stop bots, stream positions and trades             | Hot-deploy from artifact   |
| `AuthService`       | Register, login, refresh, 2FA                             | Token rotation             |
| `BotManagerService` | Bot lifecycle, cluster health                             | Multi-bot orchestration    |
| `PaymentService`    | USDC orders, code redemption                              | On-chain verification      |

Type generation: `prost` + `tonic` for Rust, `ts-proto` for TypeScript frontend types.

---

## Deployment

### Docker

- **10 containerized services** in a single `docker-compose.yml`
- Multi-stage Rust Dockerfile: one build stage compiles all 6 binaries
- **BuildKit cache mounts** for cargo registry and target directory (incremental rebuilds: ~2 min instead of ~20 min)
- Health checks on all services (HTTP `/health` endpoints)
- Dependency ordering with `depends_on` + `condition: service_healthy`

### Production

- DigitalOcean VPS
- HTTPS via Caddy reverse proxy (automatic Let's Encrypt)
- Maintenance mode with secret bypass (cookie-based)
- Prometheus + Grafana monitoring stack

---

## Strategy System

Strategies are defined in TOML and hot-reloadable in Lab mode:

```toml
[metadata]
name = "balanced-template"
description = "Balanced: primary + confirmation + filter, moderate risk"

[[factors]]
name = "swap-momentum"
role = "primary"
weight = 1.0
ttl_seconds = 120
circuit_breaker_consecutive_losses = 4
risk_budget_pct = 70

[[factors]]
name = "order-flow"
role = "confirmation"
weight = 0.6

[[factors]]
name = "depth-quality"
role = "filter"
weight = 1.0

[composition]
require_primary = true
amplification_cap = 1.2
correlation_warning_threshold = 0.65

[risk]
max_position_sol = 1.0
max_open_positions = 4
stop_loss_pct = -12.0
take_profit_pct = 40.0
```

### Lab → Engine Workflow

1. **Research** in Lab: tune factors, run backtests, analyze with AI copilot
2. **Export** as artifact: `POST /api/artifact/export` freezes the strategy configuration
3. **Deploy** to Engine: gRPC `DeployBot` loads the frozen artifact for live execution
4. **Monitor** via dashboard: real-time positions, trades, P&L, risk metrics

---

## Marketplace

A built-in strategy marketplace where users can:

- **Publish** strategies with description, tags, risk level
- **Browse** and search strategies by category
- **Fork** strategies to customize parameters
- **Review** and rate community strategies
- **Leaderboard** ranks strategies by performance metrics

---

## Additional Systems

### Arbitrage Engine (`crates/arbitrage`)

- Unified arbitrage scanner + executor + backtester
- Multi-DEX price comparison (Jupiter, Raydium, Orca)
- MEV strategy support (sandwich, liquidation, arbitrage)

### AI Copilot (`crates/copilot`)

- Strategy analysis assistant integrated into Lab workspace as chat interface
- Built-in rule-based analyzers: factor advisor, risk explainer, trace analyzer, strategy generator
- **BYOK (Bring Your Own Key)**: users provide their own OpenAI/Anthropic API key for LLM-powered natural language responses — zero LLM cost to the platform

### Portfolio Orchestrator (`crates/portfolio-orchestrator`)

- Cross-strategy position management
- Kelly criterion-based position sizing
- Global risk budget allocation

### Replay Mode

Offline testing without network:

```bash
cargo run -p lab -- --replay events.jsonl --output-json
cargo run -p lab -- --generate crash --steps 120 --token-mint SOL > crash.jsonl
```

### Custom Factor SDK

Users can write custom factors in Rust, compile to WASM, and load them into the pipeline at runtime via `factor-wasm`.

---

## Key Technical Differentiators

1. **Rust performance** — Sub-millisecond signal processing. No Python, no GC pauses. Institutional-grade latency.
2. **Pluggable factor architecture** — 17 built-in factors, unlimited custom factors via WASM. Add a new signal source without touching existing code.
3. **Role-based composition** — Not just weighted averages. Primary/confirmation/filter/observer roles model how professional traders actually combine signals.
4. **Research-to-production pipeline** — Same code runs in paper trading and live execution. Export a strategy artifact from Lab, deploy it to Engine with one click.
5. **Advanced signal processing** — H-infinity filters, particle filters, Hilbert/wavelet transforms, Hawkes processes. Techniques from control theory and statistical physics applied to DeFi.
6. **Full-stack, single developer** — 170K lines, 64 crates, 80 pages, 6 services, 132 API endpoints. Built and deployed by one person.
