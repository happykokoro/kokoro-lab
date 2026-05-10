# Repository Topology

This document describes the public open-source companion repositories. Some components of the original Kokoro Tech stack are not part of this open-source release — see "Private companion components" at the end.

## Open-source repositories

| Repo | Purpose | Owns | Depends on | Communication |
| --- | --- | --- | --- | --- |
| `kokoro-lab` | Core: Lab, Engine, Platform, factor pipelines, backtest engine | Factor pipeline, composition, risk, execution, proto definitions, shared types | Redis (external) | gRPC (`:50051`/`:50052`), REST (`:4100`/`:4200`/`:4000`) |
| [`kokoro-wallet-monitor`](https://github.com/happykokoro/kokoro-wallet-monitor) | Solana swap detection | WebSocket subscription, transaction parsing, graph clustering | Redis (publishes streams) | Publishes to Redis: `stream:swaps`, `stream:cluster-events` |
| [`kokoro-pricing-service`](https://github.com/happykokoro/kokoro-pricing-service) | Multi-DEX price aggregation | Jupiter / Raydium / Orca pricing, OFI, depth | Redis (publishes streams) | Publishes to Redis: `stream:price-updates`, `stream:ofi-updates`, `stream:pool-state` |
| [`lab-mcp`](https://github.com/happykokoro/lab-mcp) | MCP server for MCP-compatible clients | 116 MCP tool definitions, tier-gated access | kokoro-lab (HTTP to Lab/Platform) | HTTP to Lab (`:4100`), Platform (`:4000`), Pricing (`:4002`) |

Each companion repo is self-contained: vendored type modules, no git dependency back into `kokoro-lab`. They speak via Redis Streams + protobuf or REST/gRPC contracts that are stable across versions.

## Shared-types contract

Each companion repo carries a vendored snapshot of the shared types it actually needs (see each repo's `crates/shared/` or equivalent). The canonical source lives in this repo at `services/shared-types/`.

Versioned via git tags: `shared-v0.1.0`, `shared-v0.2.0`, etc. Backward-compatibility rule: never remove or rename fields; add new fields as `Option<T>`.

## Data flow (open-source set)

    wallet-monitor    → Redis (stream:swaps, stream:cluster-events) → Lab
    pricing-service   → Redis (stream:price-updates, stream:ofi-updates, stream:pool-state) → Lab
    Lab               → REST API → MCP-compatible client (via lab-mcp)

## Ports

| Service | Internal | External | Owner repo |
| --- | --- | --- | --- |
| Lab | 4100 | — | `kokoro-lab` |
| Engine | 4200 | — | `kokoro-lab` |
| Platform | 4000 | — | `kokoro-lab` |
| Wallet Monitor | 4001 | — | `kokoro-wallet-monitor` |
| Pricing Service | 4002 | — | `kokoro-pricing-service` |
| MCP Server | 3100 | — | `lab-mcp` |
| Grafana | 3010 | — | Infrastructure |
| Prometheus | 9099 | — | Infrastructure |
| Redis | 6379 | — | Infrastructure |
| PostgreSQL | 5432 | — | Infrastructure |

## Shared-types versioning protocol

1. Make the change in `services/shared-types/` (or `services/shared/`).
2. Ensure backward compatibility — add fields as `Option<T>`, never remove or rename.
3. `cargo test --workspace` passes.
4. Commit + push.
5. `git tag shared-vX.Y.Z && git push origin shared-vX.Y.Z`.
6. Update each downstream repo's vendored snapshot (or its `Cargo.toml` tag reference if the repo is using a tag-pinned git dep).
7. Re-run CI in each downstream repo.

Semantic versioning: patch = add optional field; minor = add new type/stream; major = breaking change (avoid).

## Private companion components

The following are **not** part of this open-source release and are not linked from this repository:

- A React Flow dashboard frontend (closed source while it stabilizes — contact the maintainer for access).
- A DeFi liquidation bot and yield strategies, which moved into a separate commercial project at [capricorn.happykokoro.com](https://capricorn.happykokoro.com).

If your deployment integrates with either of those, you supply your own equivalent. The `kokoro-lab` REST API surface is documented in `docs/architecture/ARCHITECTURE.md`.
