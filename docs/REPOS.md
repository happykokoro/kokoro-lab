# Repository Topology

## Repositories

| Repo                      | Purpose                                         | Owns                                                                           | Depends On                                  | Communication                                                                   |
| ------------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------ | ------------------------------------------- | ------------------------------------------------------------------------------- |
| kokoro-lab          | Core: Lab, Engine, Platform, 64 CIL crates      | Factor pipeline, composition, risk, execution, proto definitions, shared types | Redis (external)                            | gRPC (:50051/:50052), REST (:4100/:4200/:4000)                                  |
| kokoro-lab-frontend | Dashboard UI                                    | All frontend pages, components, API client                                     | kokoro-lab (HTTP)                     | REST to Platform (:4000) or Lab (:4100)                                         |
| kokoro-liquidation-bot    | DeFi liquidation bot (6 EVM chains)             | Indexer, evaluator, executor, risk, 8 crates, 11 adapters                      | Aave V3, Seamless, Compound V3, DEX quoters | REST (:4300 internal / :4400 external), proxied via frontend /liquidation       |
| kokoro-wallet-monitor     | Solana swap detection                           | WebSocket subscription, tx parsing, graph clustering                           | kokoro-lab (shared types via git dep) | Publishes to Redis: stream:swaps, stream:cluster-events                         |
| kokoro-pricing-service    | Multi-DEX price aggregation                     | Jupiter/Raydium/Orca pricing, OFI, depth                                       | kokoro-lab (shared types via git dep) | Publishes to Redis: stream:price-updates, stream:ofi-updates, stream:pool-state |
| lab-mcp                   | MCP server for MCP-compatible client                      | 98 MCP tool definitions, tier-gated access                                     | kokoro-lab (HTTP to Lab/Platform)     | HTTP to Lab (:4100), Platform (:4000), Pricing (:4002)                          |

## Shared Types Contract

Source of truth: `kokoro-lab/services/shared-types/`
Versioned via git tags: `shared-v0.1.0`, `shared-v0.2.0`, etc.
Protocol: Never remove or rename fields. Add new fields as Option<T>.

## Data Flow

    wallet-monitor → Redis(stream:swaps, stream:cluster-events) → Lab
    pricing-service → Redis(stream:price-updates, stream:ofi-updates, stream:pool-state) → Lab
    Lab → REST API → Frontend
    Lab → REST API → lab-mcp → MCP-compatible client
    liquidation-bot → REST API → Frontend /liquidation (proxy)

## Ports

| Service         | Internal | External | Owner Repo                |
| --------------- | -------- | -------- | ------------------------- |
| Lab             | 4100     | —        | kokoro-lab          |
| Engine          | 4200     | —        | kokoro-lab          |
| Platform        | 4000     | —        | kokoro-lab          |
| Liquidation Bot | 4300     | 4400     | kokoro-liquidation-bot    |
| Wallet Monitor  | 4001     | —        | kokoro-wallet-monitor     |
| Pricing Service | 4002     | —        | kokoro-pricing-service    |
| Frontend        | 3001     | 3007     | kokoro-lab-frontend |
| MCP Server      | 3100     | —        | lab-mcp                   |
| Grafana         | 3010     | —        | Infrastructure            |
| Prometheus      | 9099     | —        | Infrastructure            |
| Redis           | 6379     | —        | Infrastructure            |
| PostgreSQL      | 5432     | —        | Infrastructure            |

## Bot Architecture

The trading bot is a standalone Rust project, independent of the core monorepo. It communicates with the frontend via REST API proxy routes.

### Liquidation Bot

- **Repo**: https://github.com/your-org/kokoro-liquidation-bot
- **Crates**: indexer, evaluator, executor, mempool, risk, api, bot, solana
- **Protocols**: Aave V3 (6 chains), Seamless (Base), Compound V3 (4 chains), Moonwell (Base)
- **Mode**: Paper (default), live requires private key + DEX router
- **Frontend**: `/liquidation/*` pages, `/api/liquidation/*` proxy routes

## Shared Types Versioning Protocol

1. Make change in core repo (`services/shared-types/` or `services/shared/`)
2. Ensure backward compatibility (add fields as `Option<T>`, never remove/rename)
3. `cargo test --workspace` passes
4. Commit, push
5. `git tag shared-vX.Y.Z && git push origin shared-vX.Y.Z`
6. Update extracted services' `Cargo.toml` tag reference
7. Run CI in each extracted service

Semantic versioning: Patch = add optional field. Minor = add new type/stream. Major = breaking change (avoid).

## Rollback Procedures

The multi-repo extraction is complete. The `services/wallet-monitor/` and `services/pricing-service/` directories in the core repo are archived reference copies and are no longer buildable from this workspace. Rollback to the monorepo layout is not supported -- fix forward in the standalone repos.

| Failure                          | Recovery                                                                                         |
| -------------------------------- | ------------------------------------------------------------------------------------------------ |
| Standalone wallet-monitor fails  | Debug and fix in `kokoro-wallet-monitor`; redeploy container                                     |
| Standalone pricing-service fails | Debug and fix in `kokoro-pricing-service`; redeploy container                                    |
| Standalone frontend fails        | Debug and fix in `kokoro-lab-frontend`; redeploy container                                 |
| Liquidation bot fails            | Debug and fix in `kokoro-liquidation-bot`; `docker compose up -d --build`                        |
| Nuclear rollback                 | `git checkout pre-split-baseline && docker compose up -d --build` (last resort, not recommended) |
