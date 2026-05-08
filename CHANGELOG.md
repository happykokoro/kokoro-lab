# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.0] - 2026-05-08

This is the open-source release of an internal Rust quantitative trading
framework. The tagged versions v0.1.0 - v1.0.0 represent the major
development epochs as squashed snapshots; the full pre-release commit
history is retained privately.

### Added
- Public release under the PolyForm Noncommercial License 1.0.0.
- `LICENSE`, `README.md`, `CHANGELOG.md`, `SECURITY.md`, `CONTRIBUTING.md`,
  and `CODE_OF_CONDUCT.md` (Contributor Covenant 2.1) for the public
  repository.
- GitHub issue forms (`.github/ISSUE_TEMPLATE/{bug_report,feature_request,config}.yml`)
  and pull request template.
- Tier-2 PR CI workflow (fmt + clippy + cargo check) and Tier-3 release
  workflow (full test + audit + release build) on GitHub Actions, mirrored
  in `.gitlab-ci.yml` for GitLab forks.
- Pinned Rust toolchain via `rust-toolchain.toml` (channel = "1.95") so
  local development and CI build against identical lints.
- `.editorconfig`, `.gitattributes`, and `rustfmt.toml` for consistent
  cross-editor and cross-platform formatting.

### Changed
- Release-time `cargo audit` is informational rather than blocking: deep
  transitive Solana ecosystem advisories (curve25519-dalek, ed25519-dalek,
  rsa, rustls-webpki, wasmtime) are surfaced in the build log but do not
  gate the release, since they cannot be resolved without upstream Solana
  SDK updates.

### Removed
- Proprietary SaaS components: multi-tenancy crate, hosted-platform
  shell, payment service.
- Polymarket integration, which was deferred internally and never
  reached the OSS feature set.
- Operator-specific deployment artifacts and internal domain references.
  Deployment docs use placeholders (`${INSTALL_NAME}`, `${HOME}`,
  `${PUBLIC_DOMAIN}`, `${WALLET_MONITOR_PATH}`, `${PRICING_SERVICE_PATH}`)
  that operators substitute for their own environment.

## [0.6.0] - 2026-03-27

### Added
- Python research workbench (`lab-py/`): FastAPI server mirroring the
  Lab API surface — core factors, composer, signal processing.
- `crates/copilot`: trace analyzer, factor advisor, strategy generator,
  risk explainer. Bring-Your-Own-Key model — the operator supplies their
  own LLM API key.
- `crates/factor-sdk` and `crates/factor-wasm` for out-of-tree factor
  development and WebAssembly factor execution.
- `crates/social-sentiment` data adapter and corresponding
  `factor-social` factor crate.

## [0.5.0] - 2026-03-26

### Changed
- `signal-core` split into focused sub-crates.
- `LabState` decomposed into domain subsystem structs.
- Registry patterns introduced for factors and adapters.
- Hardcoded values externalized through `LabConfig`.
- Stream-name constants replace raw stream strings throughout the
  codebase.

## [0.4.0] - 2026-03-09

### Added
- `crates/quant-core`: Monte Carlo, copulas, Black-Scholes, Greeks, VaR,
  GARCH, k-means.
- `crates/amm-math`: AMM math primitives (constant-product, concentrated
  liquidity, LVR).
- Traditional-market data adapters: `equity-data`, `options-data`,
  `forex-data` (Alpaca and Interactive Brokers).
- Traditional-market factor crates: `factor-equity`, `factor-options`,
  `factor-forex`.
- Execution adapters: `exec-alpaca`, `exec-ib`, `exec-options`
  (multi-leg options).
- `crates/arbitrage`, `crates/mev-strategies`, `crates/onchain-intel`.
- `crates/factor-consensus` for aggregating factor outputs.

## [0.3.0] - 2026-03-01

### Added
- Twelve factor crates spanning order flow, cluster activity, depth
  quality, price trend, swap momentum, Hawkes processes, AMM state,
  whale flow, smart money, enhanced filters, regime detection, and AI
  ensembles.
- Signal pipeline: DSP filters, market detectors, signal generator,
  composer, correlation, attribution, decision trace.
- Risk, portfolio, position, and universe management crates.
- Backtest engine and portfolio orchestrator.
- `apps/lab` (research workbench) and `apps/engine` (live execution).
- Multi-chain execution and EVM support.

## [0.2.0] - 2026-02-12

### Added
- Cargo workspace with shared utility services
  (Redis Streams client, configuration loader).
- Protobuf schemas and shared types.
- Multi-chain adapter trait covering Solana and EVM.
- Docker base manifests and Dockerfiles.

## [0.1.0] - 2026-02-08

### Added
- Initial repository scaffolding.
- GitHub Actions CI: `cargo fmt`, `cargo clippy`, `cargo test`.
- `cargo deny` configuration.
- Repository tooling and ignore files.
