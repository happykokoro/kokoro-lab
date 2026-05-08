# Kokoro Lab

A Rust quantitative trading framework with multi-chain (Solana, EVM) and
traditional-market support, factor pipelines, a backtest engine, and an
interactive research workbench.

This is the self-hosted, open-source edition. The proprietary SaaS shell
(multi-tenancy, billing, hosted platform UI) is not part of this repository.

---

## Status

Under active development. APIs and crate boundaries are still evolving.
This release does not constitute investment advice. The framework runs
against historical or local data out of the box; live on-chain pipelines
require external services that are not bundled (see "Self-hosted" below).

## Architecture

The repository is organized as a single Cargo workspace with three layers:

### Core engine (`crates/`)

The compute and pricing layer, broken into focused crates:

- **Factor library** — `factor-core`, `factor-registry`, plus per-domain
  crates: `factor-order-flow`, `factor-cluster-activity`,
  `factor-depth-quality`, `factor-price-trend`, `factor-swap-momentum`,
  `factor-hawkes`, `factor-amm-state`, `factor-whale-flow`,
  `factor-smart-money`, `factor-enhanced`, `factor-regime`, `factor-ai`,
  `factor-equity`, `factor-options`, `factor-forex`, `factor-social`,
  `factor-consensus`.
- **Signal pipeline** — `pipeline`, `pipeline-runner`, `composer`,
  `correlation`, `attribution`, `decision-trace`, `signal-core`,
  `signal-generator`, `signal-store`, `dsp-filters`, `market-detectors`.
- **Risk and portfolio** — `risk`, `portfolio`, `positions`, `universe`,
  `rebalance`, `portfolio-orchestrator`.
- **Execution** — `execution`, `exec-paper`, `exec-alpaca`, `exec-ib`,
  `exec-options`.
- **Multi-chain primitives** — `chain-adapter`, `evm-adapter`, `amm-math`,
  `mev-strategies`, `arbitrage`, `onchain-intel`.
- **Quant tooling** — `quant-core` (Monte Carlo, copulas, Black-Scholes,
  Greeks, VaR, GARCH, k-means), `prediction`, `backtest-engine`.
- **Data adapters** — `data-source`, `equity-data`, `options-data`,
  `forex-data`, `social-sentiment`.
- **Infrastructure** — `proto`, `blackboard`, `event-store`, `db`,
  `artifact`, `factor-sdk`, `factor-wasm`, `copilot`.

### Applications (`apps/`)

- **`apps/lab`** — research workbench (HTTP/WS API consumed by the
  optional frontend). Loads historical replays, runs factor pipelines,
  drives the backtest engine, and stores artifacts.
- **`apps/engine`** — live execution loop. Subscribes to data streams,
  evaluates the signal pipeline, and dispatches orders through the
  execution adapters.

### Services (`services/`)

I/O and integration helpers shared by the apps:

- **`services/shared`** — Redis Streams client, structured config loader,
  shared telemetry, common HTTP middleware.
- **`services/shared-types`** — wire types shared across services and
  with the optional TypeScript frontend (via `typeshare`).

### Python research workbench (`lab-py/`)

A FastAPI server mirroring the Lab API surface for users who want to
prototype factors and signals in Python before porting to Rust.

## Build and run

Requirements:

- Rust 1.78 or newer (stable).
- Docker and Docker Compose v2 for the optional infrastructure stack
  (Redis, Postgres, Prometheus, Grafana).

Compile and test the workspace:

```sh
cargo build --workspace
cargo test --workspace
```

Bring up the local infrastructure (Redis + Postgres + monitoring):

```sh
docker compose -f docker/docker-compose.yml up -d
```

Run the Lab and Engine apps in dev mode:

```sh
docker compose -f docker/docker-compose.lab.yml up
docker compose -f docker/docker-compose.engine.yml up
```

The Python workbench:

```sh
cd lab-py
pip install -e .
uvicorn lab_py.main:app --reload
```

## Self-hosted

This OSS edition runs against historical or operator-supplied data. Two
on-chain ingestion components live in separate repositories and are not
bundled here:

- **wallet-monitor** — Solana wallet event ingestion.
- **pricing-service** — multi-source price aggregation.

Stub them, point the configuration at your own services, or run without
live on-chain inputs (the backtest engine and the lab are independent of
those services).

The Copilot crate uses a Bring-Your-Own-Key model: an operator-supplied
LLM API key (Anthropic, OpenAI, or any compatible endpoint) is loaded from
the environment. There are no embedded credentials.

## Configuration

Configuration is layered: defaults in code, overrides in `config/`, and
environment-variable overrides at runtime. Hardcoded operator paths in the
deployment docs use placeholders such as `${INSTALL_NAME}`, `${HOME}`, and
`${PUBLIC_DOMAIN}` that you substitute for your environment.

## Repository layout

```
apps/             lab and engine binaries
crates/           workspace crates (factors, signals, execution, ...)
services/         shared I/O and types
lab-py/           Python research workbench (FastAPI)
docker/           Compose manifests and Dockerfiles
config/           configuration templates
docs/             architecture, development, operations notes
proto/            protobuf schemas
strategies/       example strategy bundles
tests/            integration and end-to-end tests
benches/          Criterion benchmarks
analysis/         offline analysis notebooks and helper scripts
monitoring/       Prometheus and Grafana assets
scripts/          dev, deploy, and data-prep helpers
```

## License

Source code in this repository is licensed under the
**PolyForm Noncommercial License 1.0.0**. Read the full text in
[`LICENSE`](LICENSE). In short: noncommercial use is permitted; commercial
use requires a separate license. See
<https://polyformproject.org/licenses/noncommercial/1.0.0> for the full
terms and the project's noncommercial-use definition.

## Contributing

Pull requests are welcome under the same license. By submitting a
contribution you agree that it may be distributed under the
PolyForm Noncommercial 1.0.0 terms.

For vulnerability reporting, see [`SECURITY.md`](SECURITY.md).
