# Documentation Index

## Strategy

Trading thesis, factor system design, and strategy configuration.

- [THESIS.md](strategy/THESIS.md) — Causal capital flow thesis, factor-to-physical mapping, edge theory
- [FACTOR_SYSTEM.md](strategy/FACTOR_SYSTEM.md) — AlphaFactor trait, roles, composition flow, warmup, adding new factors
- [STRATEGY_GUIDE.md](strategy/STRATEGY_GUIDE.md) — TOML config reference, hot-reload, environment variables

## Architecture

System design and component layout.

- [ARCHITECTURE.md](architecture/ARCHITECTURE.md) — CIL architecture, crate inventory, Redis streams, service layout

## Development

Guides for contributing and navigating the codebase.

- [DEVELOPER_GUIDE.md](development/DEVELOPER_GUIDE.md) — How to add a factor, crate dependency rules, testing conventions
- [API_MAP.md](development/API_MAP.md) — REST endpoint table, CIL crate public API summary, application entry points

## Operations

Running, deploying, and operating the system.

- [API.md](operations/API.md) — REST API reference with request/response examples
- [BACKTESTING.md](operations/BACKTESTING.md) — Full backtesting manual (replay, scenarios, MCP tools)
- [DEPLOYMENT.md](operations/DEPLOYMENT.md) — Deployment guide
- [OPERATIONS.md](operations/OPERATIONS.md) — Operations manual: build, run, replay, troubleshooting
- [openapi.yaml](operations/openapi.yaml) — OpenAPI specification

## Roadmap

- [ROADMAP.md](ROADMAP.md) — Current development roadmap

## Algorithms

Per-algorithm reference documentation (12 files). See [algorithms/README.md](algorithms/README.md).

## Project Philosophy

- [constitution.md](../constitution.md) — Project principles and design philosophy

## Quick Reference

- [SYSTEM_REFERENCE.md](SYSTEM_REFERENCE.md) — Single-page overview of all crates, factors, and signal flow
