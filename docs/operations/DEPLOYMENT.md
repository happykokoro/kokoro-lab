# Deployment Guide

## Prerequisites

- Docker & Docker Compose (v2+)
- Solana RPC endpoint (Helius recommended)
- 4GB+ RAM

---

## RPC Provisioning

### Helius (recommended)

Helius provides Solana RPC with enhanced transaction parsing, WebSocket subscriptions, and webhook alerts.

- **Free tier**: 100k credits/day — suitable for devnet/staging
- **Growth tier**: ~$99/mo, ~5M credits/day — adequate for paper trading
- **Business tier**: custom rate limits — required for production live execution

Set in env:

```bash
SOLANA_RPC_URL=https://mainnet.helius-rpc.com/?api-key=YOUR_KEY
HELIUS_API_KEY=YOUR_KEY
```

Rate limit defaults: 10 req/s (free) → 50 req/s (growth) → custom (business).
Use a dedicated key per service (lab, engine, wallet-monitor) to avoid cross-service throttling.

### Triton (alternative)

Triton One provides bare-metal Solana RPC with lower latency for execution-critical paths.

- Latency: typically 20–50ms lower than shared-infra providers
- Pricing: usage-based, contact for quotes
- Best for: Engine live-execution path where slot latency matters

```bash
# Engine-specific high-performance RPC
ENGINE_RPC_URL=https://your-triton-endpoint.trton.one
```

Consider using Helius for data ingestion (wallet-monitor, pricing-service) and Triton for execution (engine).

---

## Jito Setup

Jito enables MEV-protected transaction bundles on Solana, reducing sandwich attack exposure.

### Block Engine Endpoint

```bash
JITO_BLOCK_ENGINE_URL=https://mainnet.block-engine.jito.wtf
```

Regional endpoints (lower latency):

- NY: `https://ny.mainnet.block-engine.jito.wtf`
- Amsterdam: `https://amsterdam.mainnet.block-engine.jito.wtf`
- Tokyo: `https://tokyo.mainnet.block-engine.jito.wtf`
- Frankfurt: `https://frankfurt.mainnet.block-engine.jito.wtf`

### Tip Accounts

Jito bundles require a tip to a Jito tip account. The engine reads tip amounts from `engine.env`:

```bash
JITO_TIP_LAMPORTS=10000        # 0.00001 SOL — minimum, adjust based on congestion
JITO_TIP_ACCOUNT=96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5  # example; rotate from Jito's list
```

**Tip accounts** (rotate to spread tips): Jito publishes the canonical list at `https://jito-labs.gitbook.io/mev/searcher-resources/tip-payment`. The engine selects one at random per bundle by default.

### Authentication

Jito block engine requires a keypair for authentication on the searcher API:

```bash
JITO_AUTH_KEYPAIR_PATH=/etc/${INSTALL_NAME}/jito-auth-keypair.json
```

Never commit the keypair file. Rotate it periodically.

---

## Redis Production Configuration

Use the provided config at `deploy/redis/redis-prod.conf`.

### Key settings

| Setting                        | Value         | Reason                                         |
| ------------------------------ | ------------- | ---------------------------------------------- |
| `appendonly yes`               | enabled       | Durability — stream state survives restart     |
| `maxmemory 2gb`                | 2GB           | Prevent OOM on the host                        |
| `maxmemory-policy allkeys-lru` | LRU eviction  | Drop old data under pressure, keep hot streams |
| `save 900 1`                   | RDB snapshots | Point-in-time recovery                         |
| `rename-command FLUSHALL ""`   | disabled      | Prevent accidental data loss                   |

### Deployment

```bash
# Copy config
sudo cp deploy/redis/redis-prod.conf /etc/redis/redis-prod.conf

# Create secrets file (never version-controlled)
echo "requirepass $(openssl rand -hex 32)" | sudo tee /etc/redis/redis-prod-secrets.conf
sudo chmod 600 /etc/redis/redis-prod-secrets.conf

# Start Redis with production config
redis-server /etc/redis/redis-prod.conf

# Or update the systemd unit to point to this config
sudo systemctl edit redis --force
# Add: ExecStart=/usr/bin/redis-server /etc/redis/redis-prod.conf
```

Update `REDIS_URL` in all env files to include the password:

```bash
REDIS_URL=redis://:YOUR_PASSWORD@127.0.0.1:6379
```

### Redis Sentinel (HA)

For high-availability, run Redis Sentinel with 3 nodes. Sentinel provides automatic failover if the primary goes down.

```bash
# sentinel.conf (minimal)
sentinel monitor kokoro-redis 127.0.0.1 6379 2
sentinel auth-pass kokoro-redis YOUR_PASSWORD
sentinel down-after-milliseconds kokoro-redis 5000
sentinel failover-timeout kokoro-redis 60000
sentinel parallel-syncs kokoro-redis 1
```

Lab and Engine use `REDIS_URL`; update to sentinel URL format when using Sentinel:

```bash
REDIS_URL=redis-sentinel://:PASSWORD@sentinel1:26379,sentinel2:26379,sentinel3:26379/kokoro-redis
```

---

## systemd Deployment

Use the provided unit files in `deploy/systemd/` for production bare-metal deployments (alternative to Docker).

### Setup

```bash
# Create system user
sudo useradd --system --no-create-home --shell /usr/sbin/nologin kokoro

# Create directories
sudo mkdir -p /opt/${INSTALL_NAME}/{bin,lab,engine}
sudo mkdir -p /var/lib/${INSTALL_NAME}/{lab,engine}
sudo mkdir -p /var/log/${INSTALL_NAME}
sudo chown -R kokoro:kokoro /opt/${INSTALL_NAME} /var/lib/${INSTALL_NAME} /var/log/${INSTALL_NAME}

# Copy binaries (built with --release)
sudo cp target/release/lab /opt/${INSTALL_NAME}/bin/lab
sudo cp target/release/engine /opt/${INSTALL_NAME}/bin/engine

# Create env files (never version-controlled)
sudo mkdir -p /etc/${INSTALL_NAME}
sudo tee /etc/${INSTALL_NAME}/lab.env > /dev/null <<EOF
REDIS_URL=redis://:PASSWORD@127.0.0.1:6379
SOLANA_RPC_URL=https://mainnet.helius-rpc.com/?api-key=YOUR_KEY
STRATEGY_PATH=/opt/${INSTALL_NAME}/lab/strategies/lab/production.toml
PORT=4100
GRPC_PORT=50051
RUST_LOG=lab=info,tower_http=warn
EOF
sudo chmod 600 /etc/${INSTALL_NAME}/lab.env

sudo tee /etc/${INSTALL_NAME}/engine.env > /dev/null <<EOF
REDIS_URL=redis://:PASSWORD@127.0.0.1:6379
SOLANA_RPC_URL=https://mainnet.helius-rpc.com/?api-key=YOUR_KEY
JITO_BLOCK_ENGINE_URL=https://mainnet.block-engine.jito.wtf
JITO_TIP_LAMPORTS=10000
PORT=4200
GRPC_PORT=50052
RUST_LOG=engine=info,tower_http=warn
EOF
sudo chmod 600 /etc/${INSTALL_NAME}/engine.env

# Install systemd units
sudo cp deploy/systemd/kokoro-lab.service /etc/systemd/system/
sudo cp deploy/systemd/kokoro-engine.service /etc/systemd/system/
sudo systemctl daemon-reload

# Enable and start
sudo systemctl enable kokoro-lab kokoro-engine
sudo systemctl start kokoro-lab
sudo systemctl start kokoro-engine

# Verify
sudo systemctl status kokoro-lab
sudo systemctl status kokoro-engine
journalctl -u kokoro-lab -f
```

### Updates (zero-downtime)

```bash
cargo build --workspace --release

sudo systemctl stop kokoro-engine
sudo cp target/release/engine /opt/${INSTALL_NAME}/bin/engine
sudo systemctl start kokoro-engine

sudo systemctl stop kokoro-lab
sudo cp target/release/lab /opt/${INSTALL_NAME}/bin/lab
sudo systemctl start kokoro-lab
```

Stop engine before lab so in-flight signals drain cleanly.

## Environment Setup

Create a `.env` file in the project root:

```bash
# Required
SOLANA_RPC_URL=https://your-rpc-url.com
HELIUS_API_KEY=your_helius_api_key
POSTGRES_PASSWORD=your_postgres_password
JWT_SECRET=your_jwt_secret

# Optional
GRAFANA_PASSWORD=your_grafana_password
API_KEY=your_api_key
```

**Never commit `.env` to version control.**

## Deploy with Docker

```bash
# Build and start core services (Lab, Engine, Platform, Redis)
./scripts/deploy.sh

# Or manually:
docker compose -f docker/docker-compose.yml build
docker compose -f docker/docker-compose.yml up -d
```

For the full commercial deployment (Lab + Engine + Platform + Frontend + monitoring), use `docker/docker-compose.commercial.yml`.

### Extracted Services

Wallet Monitor, Pricing Service, and Frontend are deployed from their own repositories as pre-built container images. They are no longer built from this repo's source.

```bash
# Wallet Monitor (from kokoro-wallet-monitor repo)
docker run -d --name wallet-monitor \
  -e SOLANA_RPC_URL=... -e REDIS_URL=redis://redis:6379 \
  -p 4001:4001 kokoro-wallet-monitor:latest

# Pricing Service (from kokoro-pricing-service repo)
docker run -d --name pricing-service \
  -e REDIS_URL=redis://redis:6379 \
  -p 4002:4002 kokoro-pricing-service:latest

# Frontend (closed-source companion; bring your own dashboard or use Lab/Platform REST API directly)
docker run -d --name frontend \
  -e NEXT_PUBLIC_API_URL=http://localhost:4000 \
  -p 3001:3001 <your-frontend-image>:latest
```

Update your `docker-compose.yml` or `docker-compose.commercial.yml` to use `image:` instead of `build:` for these three services.

## Commercial Stack Environment Variables

The commercial stack (`docker-compose.commercial.yml`) requires these additional variables in `.env`:

| Variable                | Description                                   |
| ----------------------- | --------------------------------------------- |
| `JWT_SECRET`            | Platform JWT signing key                      |
| `STRIPE_SECRET_KEY`     | Stripe billing secret key (Platform)          |
| `STRIPE_WEBHOOK_SECRET` | Stripe webhook signing secret (Platform)      |
| `POSTGRES_PASSWORD`     | PostgreSQL password (Engine + Platform)       |
| `SOLANA_RPC_URL`        | Solana RPC endpoint (Engine + wallet-monitor) |

## Deploy Lab Standalone

```bash
cargo build --workspace --release
./target/release/lab
```

> **Note:** `cargo build --workspace` builds Lab, Engine, Platform, and all CIL crates. It does not build wallet-monitor or pricing-service -- those are built and deployed from their standalone repos.

## Deploy Frontend Standalone

The frontend is a closed-source companion not bundled with this repository. Bring your own dashboard, or interact directly with the Lab/Platform REST APIs:

```bash
# In your own dashboard repo:
npm ci
npm run build
npm start
```

## Service Endpoints

| Service         | Port | Description                                |
| --------------- | ---- | ------------------------------------------ |
| Frontend        | 3001 | Next.js dashboard (mapped to 3007 on prod) |
| Platform        | 4000 | Gateway REST API (internal)                |
| Wallet Monitor  | 4001 | Solana swap detection                      |
| Pricing Service | 4002 | Multi-DEX pricing (internal)               |
| Lab             | 4100 | Lab REST API + gRPC :50051                 |
| Engine          | 4200 | Execution engine + gRPC :50052             |
| MCP Server      | 3100 | MCP-compatible client MCP interface                  |
| Grafana         | 3010 | Monitoring dashboards                      |
| Prometheus      | 9099 | Metrics backend                            |
| PostgreSQL      | 5432 | Database (mapped to 5433 on prod)          |
| Redis           | 6379 | Message broker                             |

> **Note**: Grafana and Prometheus use non-standard ports (3010, 9099) to avoid
> conflicts with other services on the host. Override via `GRAFANA_PORT` and
> `PROMETHEUS_PORT` env vars.

## Health Checks

```bash
# Lab health
curl http://localhost:4100/health

# Lab metrics
curl http://localhost:4100/api/metrics
```

## Backup

```bash
./scripts/backup.sh
```

Backups are stored in `./backups/` as compressed tarballs.

## Update

```bash
git pull
./scripts/deploy.sh
```

## Run Tests

```bash
# All workspace tests
cargo test --workspace

# Individual crate
cargo test -p lab
cargo test -p arbitrage
```

## Docker Rebuild Strategy

Choosing the right rebuild command matters. Rust services take 15-20 minutes to
compile from scratch on a typical VPS. The Docker layer cache eliminates most of
that time — **do not use `--no-cache` unless absolutely necessary**.

### Decision matrix

| Change type               | Command                                                                       | Rebuild time |
| ------------------------- | ----------------------------------------------------------------------------- | ------------ |
| **Env var / port change** | `docker compose up -d <service>`                                              | ~5 seconds   |
| **Rust code change**      | `docker compose build <service> && docker compose up -d <service>`            | 1-3 minutes  |
| **Frontend code change**  | `docker compose build frontend && docker compose up -d frontend`              | 1-2 minutes  |
| **Dockerfile change**     | `docker compose build <service> --no-cache && docker compose up -d <service>` | 15-20 min    |
| **Base image update**     | `docker compose build --no-cache && docker compose up -d`                     | 30+ min      |

### Rules

1. **Config-only changes** (docker-compose.yml env vars, port mappings, volume
   mounts): No rebuild needed. `docker compose up -d <service>` recreates the
   container with the new config using the existing image.

2. **Application code changes** (Rust source, frontend TypeScript): Use
   `docker compose build <service>` (without `--no-cache`). Docker's layer cache
   reuses everything up to the `COPY` layer that changed, then only recompiles
   the delta. For Rust, `cargo` within the container also has its own incremental
   compilation cache stored in a cargo registry layer.

3. **Dockerfile structure changes** (new `RUN` steps, changed `FROM` image,
   reordered layers): Use `--no-cache` to force a full rebuild. This is the only
   case where `--no-cache` is warranted.

4. **Never use `--no-cache` for routine deploys.** It discards the entire layer
   cache and forces a full Rust recompile (~15-20 min on a 4 GB VPS). This is
   the most common deployment mistake.

### Examples

```bash
# Typical workflow: code change → deploy
cd ${HOME}/kokoro-lab
git pull
cd docker

# Rebuild only the service that changed
docker compose build lab
docker compose up -d lab

# Config-only change (e.g., changed RUST_LOG=debug)
docker compose up -d lab

# Rebuild frontend after TypeScript changes
docker compose build frontend
docker compose up -d frontend

# Full rebuild (rare — only after Dockerfile changes)
docker compose build lab --no-cache
docker compose up -d lab
```

### Multi-service deploys

When multiple services changed in the same commit:

```bash
# Build changed services in parallel
docker compose build lab platform

# Restart them
docker compose up -d lab platform
```

### Cache cleanup

If the Docker build cache grows too large:

```bash
# Check disk usage
docker system df

# Prune unused build cache (keeps recently used layers)
docker builder prune --keep-storage 5GB

# Nuclear option — clear everything (next build will be slow)
docker builder prune --all
```

### Multi-repo deploy order

When deploying changes across multiple repositories:

1. **Monorepo** (`kokoro-lab`) — always first (backend services)
2. **Wallet Monitor** / **Pricing Service** — independent, deploy as needed
3. **Frontend** (closed-source companion; deploy last, depends on backend APIs)
4. **MCP Server** (`lab-mcp`) — independent

```bash
# Full deploy across all repos
cd ${HOME}/kokoro-lab && git pull
cd ${FRONTEND_PATH} && git pull
cd ${WALLET_MONITOR_PATH} && git pull
cd ${PRICING_SERVICE_PATH} && git pull
cd ${LAB_MCP_PATH} && git pull

# Rebuild and restart
cd ${HOME}/kokoro-lab/docker
docker compose build lab platform
docker compose up -d lab platform
docker compose build frontend
docker compose up -d frontend
```

### Verifying deploys

After any deploy, check that all services are healthy:

```bash
cd ${HOME}/kokoro-lab/docker
docker compose ps --format 'table {{.Name}}\t{{.Status}}'

# All should show "Up ... (healthy)"
# If a service is unhealthy, check its logs:
docker compose logs <service> --tail 50
```

## Monitoring

Access Grafana at http://localhost:3010 (default password: `admin` or your `GRAFANA_PASSWORD`).

The pre-configured dashboard shows:

- Signal generation rate
- Trade success rate
- Active positions
- Pipeline latency (p99)
- Cumulative PnL
- Tracked wallets count

## Troubleshooting

**Lab won't start:**

```bash
docker compose -f docker/docker-compose.yml logs lab
```

**Check container status:**

```bash
docker compose -f docker/docker-compose.yml ps
```

**Restart a single service:**

```bash
docker compose -f docker/docker-compose.yml restart lab
```
