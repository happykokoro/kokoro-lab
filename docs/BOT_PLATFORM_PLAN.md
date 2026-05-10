# Bot Platform Plan: Commercializing Kokoro Alpha Lab

**Date**: 2026-03-09
**Status**: Draft
**Author**: Solo founder

---

## 1. Product Vision

Kokoro Alpha Lab becomes a self-service bot platform where users design, backtest, and deploy
autonomous trading bots on Solana — without writing code.

**User journey:**

1. **Research** — Browse factors, run backtests, tune weights in the Lab UI
2. **Configure** — Pick factors, set risk limits, choose execution venues
3. **Backtest** — Validate strategy against historical data (walk-forward, Monte Carlo)
4. **Deploy** — Click "Deploy Bot" → isolated container spins up with frozen strategy artifact
5. **Monitor** — Live dashboard: P&L curve, positions, signals, logs, kill switch
6. **Iterate** — Hot-swap strategy config (rolling update, no downtime)

**Core principle:** The existing Engine binary is the bot. Each user bot is a parameterized
Engine instance running inside an isolated container with its own Redis consumer group,
execution keys, and risk limits. No per-user code generation — only configuration.

---

## 2. Architecture — 3 Phases

### 2.1 Phase 1: Docker API (MVP, 5-20 bots)

Single VPS (current DigitalOcean droplet). Lab backend manages Docker containers directly
via the Docker Engine API over the Unix socket.

```
┌─────────────────────────────────────────────────────────┐
│                    VPS (<your-vps>)                   │
│                                                         │
│  ┌──────────┐   ┌──────────┐   ┌──────────────────────┐│
│  │ Platform  │   │   Lab    │   │   Bot Orchestrator   ││
│  │  :4000    │   │  :4100   │   │   (Docker API)       ││
│  └─────┬─────┘   └────┬─────┘   └──────────┬──────────┘│
│        │              │                     │            │
│        │         ┌────▼─────┐    ┌──────────▼──────────┐│
│        │         │  Redis   │    │  Docker Daemon      ││
│        │         │  :6379   │    │  ┌────┐ ┌────┐     ││
│        │         └──────────┘    │  │Bot1│ │Bot2│ ... ││
│        │                        │  └────┘ └────┘     ││
│        │         ┌──────────┐   └─────────────────────┘│
│        └────────▶│ Postgres │                           │
│                  │  :5432   │                           │
│                  └──────────┘                           │
└─────────────────────────────────────────────────────────┘
```

**How it works:**

- Lab API receives `POST /api/bots` with a `StrategyArtifact`
- Orchestrator calls Docker Engine API to create a container from the pre-built Engine image
- Strategy config passed as env vars + mounted config volume
- Encrypted private key injected as Docker secret
- Each bot gets its own Redis consumer group (`bot:{bot_id}`)
- Prometheus scrapes each bot's `/metrics` endpoint via Docker network

**Constraints at this scale:**

- CPU/memory bounded by single VPS (8 vCPU / 16 GB typical)
- ~200 MB per bot (Engine binary + runtime), so ~60-80 bots theoretical max
- No automated failover — manual restart on crash
- Acceptable for early adopters and validation

### 2.2 Phase 2: K3s (Growth, 20-100 bots)

Lightweight Kubernetes on 1-3 nodes. Provides real isolation, auto-restart, and resource
governance without full K8s operational overhead.

```
┌─────────────────────────────────────────────────────────┐
│                   K3s Cluster (1-3 nodes)               │
│                                                         │
│  namespace: kokoro-system                               │
│  ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌───────────┐ │
│  │ Platform  │ │   Lab    │ │  Redis   │ │ Postgres  │ │
│  └──────────┘ └──────────┘ └──────────┘ └───────────┘ │
│                                                         │
│  namespace: bots-user-abc123                            │
│  ┌──────────────────────────────────────────┐           │
│  │ Pod: bot-solana-momentum-1               │           │
│  │   container: engine (Strategy Artifact)  │           │
│  │   resources: 0.5 CPU / 256Mi RAM         │           │
│  │   secrets: sealed-secret-abc123          │           │
│  │   networkpolicy: egress-rpc-only         │           │
│  └──────────────────────────────────────────┘           │
│                                                         │
│  namespace: bots-user-def456                            │
│  ┌──────────────────────────────────────────┐           │
│  │ Pod: bot-arb-scanner-1                   │           │
│  │   container: engine (Strategy Artifact)  │           │
│  │   resources: 1.0 CPU / 512Mi RAM         │           │
│  └──────────────────────────────────────────┘           │
└─────────────────────────────────────────────────────────┘
```

**Key additions over Phase 1:**

- K8s Namespace per user → hard resource and network isolation
- `NetworkPolicy` restricts egress to RPC endpoints only (no cross-user traffic)
- `LimitRange` and `ResourceQuota` enforce tier-based CPU/memory caps
- Sealed Secrets (Bitnami) for at-rest key encryption in etcd
- Liveness probes auto-restart crashed bots
- Rolling updates for strategy config changes (zero-downtime)

### 2.3 Phase 3: Full K8s (Scale, 100+ bots)

Multi-node cluster with auto-scaling, potentially multi-region for latency optimization.

- DigitalOcean DOKS or bare-metal K8s (cost optimization at scale)
- Horizontal Pod Autoscaler for high-frequency strategies
- HashiCorp Vault replaces Sealed Secrets (dynamic secrets, lease rotation)
- Multi-region: US-East (Solana RPC proximity), EU (TradFi)
- Dedicated node pools per tier (Institutional gets dedicated hardware)
- Istio service mesh for mTLS between services
- PostgreSQL HA (Patroni or DOKS managed)

---

## 3. Key Management (Critical)

Private key security is the single most important aspect of the platform. A compromise
means direct loss of user funds.

### 3.1 Encryption Flow

```
Browser                    Platform API                  Vault/Secrets Store
  │                            │                              │
  │  1. Request KEK           │                              │
  │ ──────────────────────►   │                              │
  │                            │  2. Generate per-user KEK   │
  │                            │ ────────────────────────►   │
  │  3. Return public KEK     │                              │
  │ ◄──────────────────────   │                              │
  │                            │                              │
  │  4. Encrypt privkey       │                              │
  │     with KEK (browser)    │                              │
  │                            │                              │
  │  5. Upload ciphertext     │                              │
  │ ──────────────────────►   │                              │
  │                            │  6. Store encrypted blob    │
  │                            │ ────────────────────────►   │
  │                            │                              │
  │       [on bot deploy]      │                              │
  │                            │  7. Retrieve + decrypt      │
  │                            │ ────────────────────────►   │
  │                            │  8. Inject into container   │
  │                            │     (tmpfs mount, no disk)  │
```

### 3.2 Implementation Details

**Phase 1 (Docker MVP):**

```sql
-- PostgreSQL schema for encrypted keys
CREATE TABLE user_keys (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     UUID NOT NULL REFERENCES users(id),
    label       TEXT NOT NULL,           -- e.g. "Solana Main Wallet"
    chain       TEXT NOT NULL,           -- "solana", "evm"
    ciphertext  BYTEA NOT NULL,          -- AES-256-GCM encrypted private key
    nonce       BYTEA NOT NULL,          -- 12-byte GCM nonce
    kek_version INTEGER NOT NULL,        -- KEK rotation tracking
    created_at  TIMESTAMPTZ DEFAULT NOW(),
    revoked_at  TIMESTAMPTZ,            -- NULL = active
    UNIQUE(user_id, label)
);

CREATE INDEX idx_user_keys_user ON user_keys(user_id) WHERE revoked_at IS NULL;

-- Audit trail
CREATE TABLE key_audit_log (
    id          BIGSERIAL PRIMARY KEY,
    user_id     UUID NOT NULL,
    key_id      UUID NOT NULL,
    action      TEXT NOT NULL,           -- "created", "deployed", "revoked", "rotated"
    bot_id      TEXT,                    -- which bot used this key
    ip_address  INET,
    user_agent  TEXT,
    created_at  TIMESTAMPTZ DEFAULT NOW()
);
```

**Phase 2+ (Vault):**

```
vault kv put secret/users/{user_id}/keys/{key_id} \
    ciphertext=<base64> \
    chain=solana \
    kek_version=2

vault policy write user-abc123 - <<EOF
path "secret/data/users/abc123/keys/*" {
  capabilities = ["read"]
}
EOF
```

### 3.3 Revocation Protocol

1. User clicks "Revoke Key" in dashboard
2. Platform sets `revoked_at = NOW()` in DB
3. Platform sends `StopBot` gRPC to all bots using that key (force=true)
4. Orchestrator kills containers, wipes tmpfs
5. Audit log records revocation with requesting IP
6. All happens within 5 seconds — no graceful shutdown, just kill

### 3.4 Security Invariants

- Private keys NEVER touch disk — tmpfs mounts only, env vars in memory
- Private keys NEVER appear in logs — redaction middleware strips any base58/hex > 32 chars
- KEK rotation does not require user re-upload — re-encrypt ciphertext server-side
- Two-person rule for production Vault unseal (Phase 3)
- Annual third-party key management audit (SOC 2 readiness)

---

## 4. Bot Configuration

Each bot is an Engine instance parameterized by a `StrategyArtifact` (already defined in
`proto/kokoro/artifact/v1/artifact.proto`). The platform extends this with user-facing
configuration that maps to the artifact.

### 4.1 User-Facing Config Structure

```rust
/// User-facing bot configuration submitted via the API.
/// Validated and converted to a StrategyArtifact before deployment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotConfig {
    pub name: String,
    pub strategy: StrategyConfig,
    pub risk: UserRiskConfig,
    pub execution: UserExecutionConfig,
    pub data: DataConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyConfig {
    /// Factors to include in the pipeline.
    /// e.g. ["swap-momentum", "order-flow", "price-trend"]
    pub factors: Vec<String>,

    /// Per-factor weight overrides (factor_name -> weight).
    /// Omitted factors use default weight 1.0.
    pub weights: HashMap<String, f64>,

    /// Signal threshold for trade execution (0.0-1.0).
    pub signal_threshold: f64,

    /// Pipeline tick interval in milliseconds.
    pub tick_interval_ms: u32,

    /// Composition mode: "role_based" | "equal_weight" | "custom"
    pub composition_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRiskConfig {
    /// Maximum position size in SOL.
    pub max_position_sol: f64,

    /// Maximum number of concurrent positions.
    pub max_positions: u32,

    /// Stop-loss percentage (e.g. 5.0 = 5%).
    pub stop_loss_pct: f64,

    /// Maximum portfolio drawdown before kill switch (e.g. 15.0 = 15%).
    pub max_drawdown_pct: f64,

    /// Daily loss limit in SOL. Bot pauses if exceeded.
    pub daily_loss_limit_sol: f64,

    /// Enable circuit breaker on rapid consecutive losses.
    pub circuit_breaker: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserExecutionConfig {
    /// Execution venue: "jupiter", "raydium", "orca", "auto"
    pub venue: String,

    /// Maximum slippage tolerance in basis points.
    pub max_slippage_bps: f64,

    /// Jito tip strategy: "dynamic", "fixed", "none"
    pub jito_tip_strategy: String,

    /// Fixed tip amount in lamports (if jito_tip_strategy = "fixed").
    pub fixed_tip_lamports: Option<u64>,

    /// MEV protection: always enabled, not user-configurable.
    // (Jito bundles are the default execution path)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataConfig {
    /// Token mints to monitor. Empty = use universe auto-discovery.
    pub token_mints: Vec<String>,

    /// Minimum liquidity threshold for universe inclusion (SOL).
    pub min_liquidity_sol: f64,

    /// Price update interval override (milliseconds).
    pub price_interval_ms: Option<u32>,
}
```

### 4.2 Config Validation

Before deployment, the platform validates:

- Factor names exist in the `FactorRegistry`
- Weights are positive and finite
- Risk limits are within tier-allowed ranges (e.g., Free tier: max 0.1 SOL positions)
- Execution venue is supported for the user's chain
- Token mints are valid base58 pubkeys
- Signal threshold is in (0.0, 1.0]

Validation produces the existing `ValidationResult` proto message, returned to the user
before any container is created.

### 4.3 Config to Artifact Conversion

```rust
/// Convert user-facing config to a deployable StrategyArtifact.
///
/// This is where we freeze the strategy — the artifact is immutable once deployed.
/// Config changes require a new artifact version and rolling update.
pub fn config_to_artifact(config: &BotConfig, user_id: &str) -> Result<StrategyArtifact> {
    let factors: Vec<FactorConfig> = config.strategy.factors.iter().map(|name| {
        FactorConfig {
            name: name.clone(),
            weight: config.strategy.weights.get(name).copied().unwrap_or(1.0),
            enabled: true,
            ..Default::default()
        }
    }).collect();

    let version = format!("{}-{}", user_id, chrono::Utc::now().format("%Y%m%d%H%M%S"));
    let artifact = StrategyArtifact {
        version,
        name: config.name.clone(),
        pipeline: Some(PipelineConfig {
            factors,
            pipeline_tick_ms: config.strategy.tick_interval_ms,
            ..Default::default()
        }),
        risk: Some(RiskConfig {
            max_position_sol: config.risk.max_position_sol,
            max_positions: config.risk.max_positions,
            stop_loss_pct: config.risk.stop_loss_pct,
            max_drawdown_pct: config.risk.max_drawdown_pct,
            ..Default::default()
        }),
        execution: Some(ExecutionConfig {
            executor_type: config.execution.venue.clone(),
            slippage_bps: config.execution.max_slippage_bps,
            ..Default::default()
        }),
        ..Default::default()
    };

    // Compute checksum for integrity verification
    let bytes = artifact.encode_to_vec();
    let checksum = sha2::Sha256::digest(&bytes).to_vec();
    Ok(StrategyArtifact { checksum, ..artifact })
}
```

---

## 5. Bot Orchestrator

The orchestrator manages the full lifecycle of user bots. It is a new module in the
Platform service, sitting between the REST API and the container runtime.

### 5.1 Orchestrator Trait

```rust
use async_trait::async_trait;

/// Container runtime abstraction.
///
/// Phase 1: DockerOrchestrator (Docker Engine API)
/// Phase 2: K8sOrchestrator (K3s/K8s API)
/// Tests:  MockOrchestrator (in-memory)
#[async_trait]
pub trait BotOrchestrator: Send + Sync {
    /// Create and start a bot container/pod.
    async fn deploy(&self, req: DeployRequest) -> Result<DeployResult>;

    /// Stop a running bot. If force=true, kill immediately.
    async fn stop(&self, bot_id: &str, force: bool) -> Result<()>;

    /// Restart a bot (stop + start with same config).
    async fn restart(&self, bot_id: &str) -> Result<()>;

    /// Get current status of a bot.
    async fn status(&self, bot_id: &str) -> Result<BotRuntimeStatus>;

    /// Stream logs from a bot container.
    async fn logs(&self, bot_id: &str, tail: u32) -> Result<Vec<String>>;

    /// Update bot config (rolling update — new container, drain old).
    async fn update_config(&self, bot_id: &str, artifact: StrategyArtifact) -> Result<()>;

    /// Destroy bot and purge all associated resources.
    async fn destroy(&self, bot_id: &str) -> Result<()>;

    /// List all bots for a user.
    async fn list_user_bots(&self, user_id: &str) -> Result<Vec<BotRuntimeStatus>>;

    /// Resource usage across all bots.
    async fn cluster_usage(&self) -> Result<ClusterUsage>;
}

pub struct DeployRequest {
    pub bot_id: String,
    pub user_id: String,
    pub artifact: StrategyArtifact,
    pub encrypted_key: Vec<u8>,
    pub resource_limits: TierResources,
}

pub struct TierResources {
    pub cpu_millicores: u32,    // e.g. 500 = 0.5 CPU
    pub memory_mb: u32,        // e.g. 256
    pub max_rpc_rate: u32,     // requests/sec to Solana RPC
}

pub struct DeployResult {
    pub bot_id: String,
    pub container_id: String,
    pub started_at: i64,
}

pub struct BotRuntimeStatus {
    pub bot_id: String,
    pub user_id: String,
    pub state: BotState,
    pub cpu_usage_pct: f64,
    pub memory_mb: u64,
    pub uptime_secs: u64,
    pub restart_count: u32,
    pub last_heartbeat_ms: i64,
}

pub struct ClusterUsage {
    pub total_bots: u32,
    pub running_bots: u32,
    pub total_cpu_used_pct: f64,
    pub total_memory_used_mb: u64,
    pub total_memory_available_mb: u64,
}
```

### 5.2 Docker Orchestrator (Phase 1)

```rust
use bollard::Docker;
use bollard::container::{Config, CreateContainerOptions, StartContainerOptions};

pub struct DockerOrchestrator {
    docker: Docker,
    engine_image: String,   // "kokoro-engine:latest"
    network: String,        // "kokoro-net"
    redis_url: String,
}

#[async_trait]
impl BotOrchestrator for DockerOrchestrator {
    async fn deploy(&self, req: DeployRequest) -> Result<DeployResult> {
        let container_name = format!("bot-{}", req.bot_id);
        let artifact_json = serde_json::to_string(&req.artifact)?;

        let config = Config {
            image: Some(self.engine_image.clone()),
            env: Some(vec![
                format!("BOT_ID={}", req.bot_id),
                format!("USER_ID={}", req.user_id),
                format!("ARTIFACT={}", artifact_json),
                format!("REDIS_URL={}", self.redis_url),
                format!("CONSUMER_GROUP=bot:{}", req.bot_id),
                // Private key injected via tmpfs, not env var
            ]),
            host_config: Some(bollard::models::HostConfig {
                memory: Some((req.resource_limits.memory_mb as i64) * 1024 * 1024),
                nano_cpus: Some((req.resource_limits.cpu_millicores as i64) * 1_000_000),
                network_mode: Some(self.network.clone()),
                // tmpfs mount for secrets — never touches disk
                tmpfs: Some(HashMap::from([
                    ("/secrets".to_string(), "size=1m,noexec,nosuid".to_string())
                ])),
                restart_policy: Some(bollard::models::RestartPolicy {
                    name: Some(bollard::models::RestartPolicyNameEnum::ON_FAILURE),
                    maximum_retry_count: Some(3),
                }),
                ..Default::default()
            }),
            labels: Some(HashMap::from([
                ("kokoro.user_id".to_string(), req.user_id.clone()),
                ("kokoro.bot_id".to_string(), req.bot_id.clone()),
            ])),
            ..Default::default()
        };

        let create_opts = CreateContainerOptions { name: &container_name, .. };
        let container = self.docker.create_container(Some(create_opts), config).await?;

        // Write decrypted key to tmpfs inside the container
        // (decryption happens in Platform, key is in memory only)
        self.inject_secret(&container.id, &req.encrypted_key).await?;

        self.docker
            .start_container(&container.id, None::<StartContainerOptions<String>>)
            .await?;

        Ok(DeployResult {
            bot_id: req.bot_id,
            container_id: container.id,
            started_at: chrono::Utc::now().timestamp_millis(),
        })
    }

    // ... other trait methods
}
```

### 5.3 K8s Orchestrator (Phase 2)

```yaml
# Bot Pod manifest (generated by K8sOrchestrator)
apiVersion: v1
kind: Pod
metadata:
  name: bot-abc123-solana-momentum
  namespace: bots-user-abc123
  labels:
    app: kokoro-bot
    kokoro.io/user-id: abc123
    kokoro.io/bot-id: bot-abc123-solana-momentum
    kokoro.io/tier: pro
spec:
  serviceAccountName: bot-runner
  containers:
    - name: engine
      image: ghcr.io/happykokoro/kokoro-engine:v1.2.3
      env:
        - name: BOT_ID
          value: "bot-abc123-solana-momentum"
        - name: REDIS_URL
          valueFrom:
            configMapKeyRef:
              name: kokoro-config
              key: redis-url
        - name: PRIVATE_KEY
          valueFrom:
            secretKeyRef:
              name: bot-abc123-key
              key: private-key
      resources:
        requests:
          cpu: 250m
          memory: 128Mi
        limits:
          cpu: 500m
          memory: 256Mi
      livenessProbe:
        httpGet:
          path: /health
          port: 4200
        initialDelaySeconds: 10
        periodSeconds: 30
      readinessProbe:
        httpGet:
          path: /ready
          port: 4200
        initialDelaySeconds: 5
        periodSeconds: 10
      volumeMounts:
        - name: strategy-config
          mountPath: /config
          readOnly: true
  volumes:
    - name: strategy-config
      configMap:
        name: bot-abc123-strategy
  restartPolicy: Always
---
# NetworkPolicy: bots can only reach Redis and Solana RPC
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: bot-egress-policy
  namespace: bots-user-abc123
spec:
  podSelector:
    matchLabels:
      app: kokoro-bot
  policyTypes:
    - Egress
    - Ingress
  ingress:
    - from:
        - namespaceSelector:
            matchLabels:
              name: kokoro-system
      ports:
        - port: 4200 # Only Platform can reach bot metrics
  egress:
    - to:
        - namespaceSelector:
            matchLabels:
              name: kokoro-system
      ports:
        - port: 6379 # Redis
        - port: 50051 # Lab gRPC
    - to:
        - ipBlock:
            cidr: 0.0.0.0/0 # Solana RPC (external)
      ports:
        - port: 443
        - port: 8899
---
# ResourceQuota per user namespace (tier-based)
apiVersion: v1
kind: ResourceQuota
metadata:
  name: tier-pro-quota
  namespace: bots-user-abc123
spec:
  hard:
    pods: "3"
    requests.cpu: "1500m"
    requests.memory: 768Mi
    limits.cpu: "3"
    limits.memory: 1536Mi
```

---

## 6. API Design

All bot endpoints are authenticated via JWT (existing Platform auth). Tenant context
middleware resolves tier limits before handlers execute.

### 6.1 REST Endpoints

```
POST   /api/bots                    Create bot from strategy config
GET    /api/bots                    List user's bots
GET    /api/bots/:id                Get bot details + status
POST   /api/bots/:id/deploy        Deploy bot (starts container)
POST   /api/bots/:id/stop          Stop bot (graceful or force)
POST   /api/bots/:id/restart       Restart bot
GET    /api/bots/:id/status        Runtime health, P&L, positions
GET    /api/bots/:id/logs          Streaming logs (SSE)
PUT    /api/bots/:id/config        Update strategy (rolling update)
DELETE /api/bots/:id               Destroy bot + purge secrets
POST   /api/bots/:id/key           Upload encrypted private key
DELETE /api/bots/:id/key           Revoke key (kills bot immediately)
GET    /api/bots/:id/trades        Trade history
GET    /api/bots/:id/positions     Current positions
GET    /api/bots/:id/equity-curve  Historical equity curve
POST   /api/bots/:id/backtest      Run backtest with bot's config
```

### 6.2 Request/Response Examples

**Create Bot:**

```json
// POST /api/bots
{
  "name": "SOL Momentum Alpha",
  "strategy": {
    "factors": ["swap-momentum", "order-flow", "price-trend"],
    "weights": { "swap-momentum": 1.5, "order-flow": 1.0, "price-trend": 0.8 },
    "signal_threshold": 0.65,
    "tick_interval_ms": 5000,
    "composition_mode": "role_based"
  },
  "risk": {
    "max_position_sol": 2.0,
    "max_positions": 5,
    "stop_loss_pct": 3.0,
    "max_drawdown_pct": 10.0,
    "daily_loss_limit_sol": 1.0,
    "circuit_breaker": true
  },
  "execution": {
    "venue": "jupiter",
    "max_slippage_bps": 50,
    "jito_tip_strategy": "dynamic"
  },
  "data": {
    "token_mints": [],
    "min_liquidity_sol": 100.0
  }
}

// Response: 201 Created
{
  "bot_id": "bot_abc123_20260309",
  "name": "SOL Momentum Alpha",
  "state": "created",
  "artifact_version": "user-abc123-20260309143022",
  "validation": {
    "valid": true,
    "errors": [],
    "warnings": ["swap-momentum weight 1.5 is above default range [0.5, 1.2]"]
  },
  "created_at": "2026-03-09T14:30:22Z"
}
```

**Deploy Bot:**

```json
// POST /api/bots/bot_abc123_20260309/deploy
{}

// Response: 200 OK
{
  "bot_id": "bot_abc123_20260309",
  "state": "starting",
  "container_id": "sha256:a1b2c3...",
  "message": "Bot deployment initiated. Expected ready in ~10 seconds."
}
```

**Bot Status (live):**

```json
// GET /api/bots/bot_abc123_20260309/status
{
  "bot_id": "bot_abc123_20260309",
  "state": "running",
  "uptime_secs": 3847,
  "health": {
    "cpu_pct": 12.3,
    "memory_mb": 187,
    "last_heartbeat": "2026-03-09T15:34:22Z",
    "healthy": true
  },
  "performance": {
    "total_pnl_sol": 0.847,
    "total_pnl_pct": 4.23,
    "open_positions": 3,
    "trades_executed": 47,
    "win_rate": 0.617,
    "sharpe_ratio": 1.82,
    "max_drawdown_pct": 2.1
  },
  "last_signal": {
    "direction": "long",
    "confidence": 0.78,
    "token": "So11111111111111111111111111111111111111112",
    "timestamp": "2026-03-09T15:33:58Z"
  }
}
```

### 6.3 WebSocket Streams

For real-time dashboard updates, extend the existing SSE infrastructure:

```
WS /ws/bots/:id/live     Real-time P&L, positions, signals (per-bot)
WS /ws/bots/overview      Aggregate view of all user's bots
```

These reuse the existing `StreamPositions` and `StreamTrades` gRPC streams from the
Engine service, proxied through the Platform gateway with user-scoped filtering.

---

## 7. Revenue Model

### 7.1 Subscription Tiers

| Feature                 | Free           | Starter ($49/mo) | Pro ($149/mo)  | Institutional ($499+/mo) |
| ----------------------- | -------------- | ---------------- | -------------- | ------------------------ |
| Paper trading bots      | 1              | 2                | 5              | Unlimited                |
| Live trading bots       | 0              | 1                | 3              | Unlimited                |
| Factors available       | 5 basic        | All 17           | All 17 + AI    | All + custom             |
| Max position size       | N/A            | 10 SOL           | 100 SOL        | No limit                 |
| Backtest scenarios      | 3/day          | 20/day           | Unlimited      | Unlimited                |
| Strategy configs stored | 1              | 5                | 20             | Unlimited                |
| API access              | Dashboard only | Dashboard only   | REST API       | Full API + gRPC          |
| Execution priority      | N/A            | Standard         | Priority Jito  | Dedicated node           |
| Support                 | Community      | Email            | Priority email | Dedicated Slack          |
| Data retention          | 7 days         | 30 days          | 90 days        | 1 year                   |

### 7.2 Performance Fee (Optional Add-on)

Available for Pro and Institutional tiers:

- 10% of profits above a high-water mark
- Calculated daily at UTC midnight
- Benchmark: SOL price appreciation (users only pay on alpha, not beta)
- Minimum 30-day measurement period
- No clawback on subsequent losses (reset at high-water mark)

### 7.3 Mapping to `ResourceLimits`

The existing `tenant` crate already defines tier-based limits. Updated mapping:

```rust
impl ResourceLimits {
    pub fn starter() -> Self {
        Self {
            max_bots: 1,
            max_positions: 10,
            max_strategies: 5,
        }
    }

    pub fn pro() -> Self {
        Self {
            max_bots: 3,
            max_positions: 30,
            max_strategies: 20,
        }
    }

    pub fn institutional() -> Self {
        Self {
            max_bots: Self::UNLIMITED,
            max_positions: Self::UNLIMITED,
            max_strategies: Self::UNLIMITED,
        }
    }
}
```

---

## 8. Implementation Roadmap

### Phase 1: Docker MVP (5-20 bots)

**Orchestrator Core**

- [ ] Implement `DockerOrchestrator` using `bollard` crate
- [ ] Bot lifecycle: create, deploy, stop, restart, destroy
- [ ] Container health monitoring (polling Docker stats API)
- [ ] Log streaming via Docker attach API

**Key Management + API**

- [ ] PostgreSQL schema for `user_keys` and `key_audit_log`
- [ ] AES-256-GCM encryption/decryption module
- [ ] `POST /api/bots/:id/key` endpoint with browser-side encryption
- [ ] Key revocation flow (kill bot + purge)
- [ ] Bot CRUD endpoints (`/api/bots/*`)

**Config Pipeline + Engine Changes**

- [ ] `BotConfig` → `StrategyArtifact` conversion
- [ ] Config validation against `FactorRegistry`
- [ ] Engine startup from env-injected artifact (bypass artifact loader file path)
- [ ] Per-bot Redis consumer groups (`XREADGROUP` with `bot:{id}`)
- [ ] Rolling config update (stop old → start new container)

**Dashboard + Testing**

- [ ] Frontend: Bot management page (create, deploy, monitor, stop)
- [ ] Frontend: Live P&L chart per bot (SSE from `/api/bots/:id/status`)
- [ ] Frontend: Log viewer (streaming)
- [ ] End-to-end test: create → deploy → paper trade → stop → destroy
- [ ] Load test: 10 concurrent paper trading bots on VPS

### Phase 2: K3s Migration (20-100 bots)

**K3s Setup**

- [ ] Install K3s on VPS, migrate existing services to K3s
- [ ] Namespace-per-user provisioning
- [ ] Sealed Secrets operator for key storage
- [ ] `K8sOrchestrator` implementation using `kube-rs`

**Isolation + Governance**

- [ ] `NetworkPolicy` templates (egress whitelist)
- [ ] `ResourceQuota` per tier
- [ ] `LimitRange` for pod defaults
- [ ] Pod Security Standards (restricted profile)

**Observability**

- [ ] Per-bot Prometheus metrics (scraped via PodMonitor)
- [ ] Grafana dashboards: per-user, per-bot, cluster-wide
- [ ] Alert rules: bot crash, high memory, no heartbeat, P&L drawdown
- [ ] Structured logging with bot_id/user_id labels (JSON → Loki)

**Reliability**

- [ ] Liveness/readiness probes on all bots
- [ ] PodDisruptionBudget for system services
- [ ] Automated backup of PostgreSQL (WAL archiving)
- [ ] Chaos testing: kill random bot, verify auto-restart
- [ ] Load test: 50 concurrent bots across 2 nodes

### Phase 3: Full K8s + Enterprise (100+ bots)

- [ ] HashiCorp Vault integration (dynamic secrets)
- [ ] Multi-node auto-scaling (Cluster Autoscaler or DOKS)
- [ ] Multi-region deployment (US-East for Solana RPC, EU for TradFi)
- [ ] Horizontal Pod Autoscaler for high-frequency bots
- [ ] Dedicated node pools for Institutional tier
- [ ] SOC 2 Type II preparation
- [ ] Custom factor upload (user-provided WASM modules, sandboxed)
- [ ] Marketplace: share/sell strategy configs between users
- [ ] White-label option for funds

---

## 9. Security Considerations

### 9.1 Container Isolation

- Each bot runs in its own container/pod with no shared filesystem
- No privileged containers — drop all capabilities except NET_BIND_SERVICE
- Read-only root filesystem (strategy config mounted as ConfigMap)
- Secrets on tmpfs only (no disk persistence)
- Seccomp profile: RuntimeDefault (blocks dangerous syscalls)

### 9.2 Network Security

- `NetworkPolicy` restricts bot egress to:
  - Redis (port 6379, internal)
  - Solana RPC endpoints (port 443/8899, external)
  - Jito block engine (port 443, external)
  - Nothing else — no inter-bot communication, no internet access
- Platform → Bot communication: gRPC over mTLS (Phase 2+)
- All external traffic over TLS 1.3

### 9.3 Rate Limiting

- Per-user API rate limits (existing Platform middleware)
- Per-bot RPC rate limits (enforced via sidecar proxy or env config)
- Solana RPC: dedicated endpoints per tier to prevent noisy-neighbor

### 9.4 Vulnerability Management

- Engine image rebuilt weekly with latest base image
- `cargo audit` in CI pipeline
- Container image scanning (Trivy) before deployment
- Dependabot for dependency updates (already active)
- No shell in production containers (distroless base)

### 9.5 Incident Response

- Key compromise: instant revocation kills all affected bots within 5 seconds
- Platform compromise: all bots can be killed via admin API (`POST /admin/kill-all`)
- RPC compromise: bot-level circuit breaker detects abnormal responses, self-pauses
- Data breach: encrypted keys at rest are useless without KEK (stored separately)

---

## 10. Technical Decisions

### 10.1 Single Binary, Many Instances

The existing Engine binary (`apps/engine`) is the bot runtime. Each user bot is a separate
process (container) running the same binary with different configuration. This means:

- No per-user code compilation
- Single Docker image for all bots
- Strategy differences are purely configuration (artifact)
- Engine already supports: artifact loading, risk management, execution pipeline, gRPC

### 10.2 Redis Streams for Multi-Tenancy

Each bot joins its own Redis consumer group on the shared streams:

```
XREADGROUP GROUP bot:abc123 consumer-1 COUNT 100 BLOCK 5000 STREAMS
  stream:price-updates
  stream:swaps
  stream:ofi-updates
  > > >
```

This means:

- All bots receive all market data (same streams)
- Each bot processes independently (own consumer group offset)
- No data duplication — Redis handles fan-out
- Back-pressure: slow bots fall behind without affecting others

### 10.3 gRPC Between Platform and Engine

The Platform service already proxies Engine gRPC calls. For the bot platform:

- `Platform → DockerOrchestrator` for container lifecycle (Phase 1)
- `Platform → K8s API` for pod lifecycle (Phase 2)
- `Platform → Engine (per-bot)` for runtime status, position queries
- Future: Engine instances register with Platform via gRPC streaming heartbeat

### 10.4 Why Not Serverless / Lambda?

- Trading bots need persistent state (positions, filter state, prediction engine warmup)
- Cold start latency is unacceptable for MEV-protected execution
- WebSocket connections to Redis Streams require long-lived processes
- Cost model: serverless pricing for always-on workloads is 5-10x container pricing

### 10.5 Database Schema Summary

```sql
-- Core tables for bot platform (extends existing Platform schema)

CREATE TABLE bots (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id         UUID NOT NULL REFERENCES users(id),
    name            TEXT NOT NULL,
    state           TEXT NOT NULL DEFAULT 'created',  -- created/deploying/running/stopped/error
    artifact        JSONB NOT NULL,                   -- frozen StrategyArtifact
    artifact_version TEXT NOT NULL,
    container_id    TEXT,                              -- Docker container ID or K8s pod name
    key_id          UUID REFERENCES user_keys(id),    -- which key is assigned
    created_at      TIMESTAMPTZ DEFAULT NOW(),
    deployed_at     TIMESTAMPTZ,
    stopped_at      TIMESTAMPTZ,
    error_message   TEXT
);

CREATE TABLE bot_metrics (
    id              BIGSERIAL PRIMARY KEY,
    bot_id          UUID NOT NULL REFERENCES bots(id),
    timestamp       TIMESTAMPTZ NOT NULL,
    total_pnl_sol   DOUBLE PRECISION,
    open_positions  INTEGER,
    trades_executed INTEGER,
    cpu_pct         DOUBLE PRECISION,
    memory_mb       INTEGER
);

-- Partition by time for efficient cleanup
CREATE INDEX idx_bot_metrics_bot_time ON bot_metrics(bot_id, timestamp DESC);

CREATE TABLE bot_trades (
    id              BIGSERIAL PRIMARY KEY,
    bot_id          UUID NOT NULL REFERENCES bots(id),
    trade_id        TEXT NOT NULL UNIQUE,
    token_mint      TEXT NOT NULL,
    direction       TEXT NOT NULL,                    -- "long" | "short"
    price           DOUBLE PRECISION NOT NULL,
    size_sol        DOUBLE PRECISION NOT NULL,
    fee_sol         DOUBLE PRECISION,
    pnl_sol         DOUBLE PRECISION,
    tx_signature    TEXT,
    status          TEXT NOT NULL,                    -- "confirmed" | "failed" | "pending"
    executed_at     TIMESTAMPTZ NOT NULL
);

CREATE INDEX idx_bot_trades_bot ON bot_trades(bot_id, executed_at DESC);
```

---

## 11. Monitoring and Observability

### 11.1 Per-Bot Metrics (Prometheus)

Each Engine instance exposes `/metrics` with:

```
# Bot identity
kokoro_bot_info{bot_id="abc123", user_id="user1", tier="pro"} 1

# Performance
kokoro_bot_pnl_sol{bot_id="abc123"} 0.847
kokoro_bot_positions_open{bot_id="abc123"} 3
kokoro_bot_trades_total{bot_id="abc123"} 47
kokoro_bot_win_rate{bot_id="abc123"} 0.617

# Resource usage
kokoro_bot_pipeline_tick_duration_ms{bot_id="abc123", quantile="0.99"} 42
kokoro_bot_signal_latency_ms{bot_id="abc123"} 12

# Risk
kokoro_bot_drawdown_pct{bot_id="abc123"} 2.1
kokoro_bot_circuit_breaker_active{bot_id="abc123"} 0
```

### 11.2 Alert Rules

```yaml
groups:
  - name: bot-alerts
    rules:
      - alert: BotDown
        expr: up{job="kokoro-bots"} == 0
        for: 1m
        labels:
          severity: critical
        annotations:
          summary: "Bot {{ $labels.bot_id }} is down"

      - alert: BotHighDrawdown
        expr: kokoro_bot_drawdown_pct > 10
        for: 5m
        labels:
          severity: warning
        annotations:
          summary: "Bot {{ $labels.bot_id }} drawdown exceeds 10%"

      - alert: BotNoHeartbeat
        expr: time() - kokoro_bot_last_heartbeat_ts > 120
        labels:
          severity: critical
        annotations:
          summary: "Bot {{ $labels.bot_id }} no heartbeat for 2 minutes"
```

---

## 12. Open Questions

1. **Multi-chain execution keys**: Users trading on Solana + EVM + Alpaca need
   separate keys per venue. How to manage the UX of multiple key uploads without
   overwhelming non-technical users?

2. **Strategy IP protection**: If users design strategies in the Lab UI, the platform
   can see their factor weights and thresholds. Should we offer client-side strategy
   encryption (the platform executes blind)? Technically complex but strong trust signal.

3. **Liability**: If a bot loses money due to a platform bug (e.g., risk manager fails
   to enforce stop-loss), what is the liability model? Terms of service need legal review.

4. **On-chain vs off-chain settlement for performance fees**: Collecting 10% of profits
   requires trustworthy P&L calculation. On-chain verification via Solana program, or
   off-chain with audit trail?

5. **Free tier abuse**: Paper trading is free but consumes compute. How to prevent
   bot farms? IP-based rate limiting? Proof of humanity?

---

## 13. Success Metrics

| Metric                    | Phase 1 Target | Phase 2 Target | Phase 3 Target |
| ------------------------- | -------------- | -------------- | -------------- |
| Active paying users       | 10             | 50             | 200+           |
| Monthly recurring revenue | $1,000         | $10,000        | $50,000+       |
| Bots deployed             | 15             | 80             | 500+           |
| Platform uptime           | 99%            | 99.5%          | 99.9%          |
| Median bot deploy time    | < 30s          | < 15s          | < 10s          |
| Key compromise incidents  | 0              | 0              | 0              |
| Average bot uptime        | 95%            | 99%            | 99.5%          |
| User churn (monthly)      | < 15%          | < 10%          | < 7%           |

---

## 14. Liquidation Bot

A standalone liquidation bot that monitors undercollateralized positions on DeFi lending
protocols and executes liquidations for profit. EVM-first (flash loans, zero capital),
with Solana support as a follow-up phase.

### 14.1 Why This Fits

- **Revenue without directional risk**: profit from protocol-defined liquidation discounts (5-15%), not market speculation
- **Zero capital on EVM**: flash loans make the bot self-funding — borrow → liquidate → swap → repay in one atomic tx
- **Low hardware requirements**: CPU/RAM minimal, latency and RPC quality matter most
- **Reuses existing CIL**: `mev-strategies/liquidation.rs` already has detection logic, profitability calc, urgency scoring (6 unit tests)
- **Chain-agnostic ECDSA signing** (k256 + EIP-191) is the standard pattern for EVM venues

### 14.2 Standalone Repo (Not Engine-Embedded)

Liquidation bots have a fundamentally different loop than trading bots (poll positions vs
consume signals). A standalone binary is more appropriate than embedding in the Engine.

```
<private-liquidation-bot>/
├── crates/
│   ├── indexer/              # Health factor monitoring (alloy WebSocket + polling)
│   ├── evaluator/            # Profitability calc (reuse mev-strategies CIL)
│   ├── executor/             # Flash loan tx builder (alloy) + Jito bundles (solana)
│   ├── mempool/              # Pending tx watcher for oracle backrunning
│   ├── risk/                 # Exposure limits, gas budget, circuit breakers
│   ├── api/                  # REST + WS dashboard (axum, same pattern as polybot-api)
│   └── bot/                  # Main binary, pipeline orchestration
├── contracts/
│   └── FlashLiquidator.sol   # Solidity flash loan liquidator (~100 lines)
├── config/
│   └── bot.toml              # Protocol config, risk limits, RPC endpoints
├── Dockerfile
└── docker-compose.yml
```

### 14.3 Tech Stack

| Component           | Technology                      | Why                                             |
| ------------------- | ------------------------------- | ----------------------------------------------- |
| EVM RPC + tx        | `alloy` (Foundry team)          | Modern Rust EVM toolkit, replaces ethers-rs     |
| Flash loan contract | Solidity + Foundry              | Battle-tested Aave flash loan patterns exist    |
| ABI encoding        | `alloy-sol-types`               | Type-safe contract calls from Rust              |
| Mempool monitoring  | `alloy` pending tx subscription | Backrun oracle updates for competitive edge     |
| Solana RPC          | `solana-client` + `anchor`      | Protocol-specific CPI calls                     |
| Solana MEV          | Jito bundles                    | Priority execution via existing MEV infra       |
| Bot framework       | `tokio` + `axum`                | Standard Rust async stack                       |
| Gas pricing         | EIP-1559 dynamic fees           | `alloy` handles base fee + priority fee bidding |

### 14.4 Supported Protocols

**Phase 1 — EVM (zero capital, flash loans):**

| Chain    | Protocols                    | Liquidation Bonus | Flash Loan Source |
| -------- | ---------------------------- | ----------------- | ----------------- |
| Ethereum | Aave v3, Compound v3, Morpho | 5-15%             | Aave v3 (0.05%)   |
| Base     | Aave v3, Moonwell, Seamless  | 5-10%             | Aave v3 (0.05%)   |
| Arbitrum | Aave v3, Radiant             | 5-10%             | Aave v3 (0.05%)   |

**Phase 2 — Solana (requires capital):**

| Chain  | Protocols                       | Liquidation Bonus |
| ------ | ------------------------------- | ----------------- |
| Solana | MarginFi, Kamino, Solend, Drift | 5-10%             |

Start with **Aave v3 on Ethereum mainnet** — deepest liquidity, most liquidation volume,
best-documented API.

### 14.5 Architecture

```
                    ┌─────────────────────────┐
                    │     Health Indexer       │
                    │  (alloy WebSocket/poll)  │
                    │  Aave v3 + Compound v3   │
                    │  index all positions     │
                    │  with HF < 1.1           │
                    └──────────┬──────────────┘
                               │ at-risk positions
                    ┌──────────▼──────────────┐
                    │    Mempool Watcher       │
                    │  (pending oracle txs)    │
                    │  predict new HFs after   │
                    │  oracle price update     │
                    │  → backrun opportunity   │
                    └──────────┬──────────────┘
                               │ liquidatable candidates
                    ┌──────────▼──────────────┐
                    │   Profitability Engine   │
                    │  (mev-strategies CIL)    │
                    │  bonus - gas - flash fee │
                    │  - DEX swap slippage     │
                    └──────────┬──────────────┘
                               │ profitable
                    ┌──────────▼──────────────┐
                    │     Risk Manager         │
                    │  gas budget per tx       │
                    │  max exposure per block  │
                    │  circuit breaker on      │
                    │  consecutive reverts     │
                    └──────────┬──────────────┘
                               │ approved
              ┌────────────────┴────────────────┐
              │                                  │
    ┌─────────▼──────────┐            ┌─────────▼──────────┐
    │   EVM Executor     │            │  Solana Executor   │
    │   FlashLiquidator  │            │  Jito bundle       │
    │   .sol contract    │            │  (solana-client)   │
    │   alloy tx submit  │            │  tip + liquidate   │
    └─────────┬──────────┘            └─────────┬──────────┘
              │                                  │
    ┌─────────▼──────────────────────────────────▼─────────┐
    │                  P&L Tracker                          │
    │  per-liquidation: profit, gas cost, flash fee,       │
    │  DEX slippage, win rate by protocol, daily summary   │
    └──────────────────────────────────────────────────────┘
```

### 14.6 Flash Loan Liquidation Flow (EVM)

Zero capital required. All steps in a single atomic transaction.

```
FlashLiquidator.sol:

1. Aave.flashLoan(USDC, amount)         — borrow USDC (0.05% fee)
2. LendingPool.liquidationCall(          — repay borrower's underwater debt
     collateral=WETH, debt=USDC,
     user=borrower, amount)
3. Receive discounted collateral          — e.g. WETH at 5-15% discount
4. UniswapRouter.exactInputSingle(        — swap WETH → USDC via best route
     WETH → USDC, amountIn=collateral)
5. Repay flash loan + fee                 — USDC back to Aave
6. Transfer profit to bot wallet          — keep the spread
```

If any step fails, the entire tx reverts. Zero loss, zero risk.

**Rust side** (the bot):

```
1. alloy: subscribe to Aave PoolDataProvider for position health factors
2. alloy: subscribe to pending txs (mempool) for oracle price updates
3. On trigger: encode FlashLiquidator.execute(borrower, debt, collateral) calldata
4. alloy: estimate gas, set EIP-1559 priority fee based on competition
5. alloy: eth_sendRawTransaction (signed with k256 LiveSigner)
6. Track: tx hash → receipt → actual profit vs estimated
```

### 14.7 Competitive Edge: Mempool Backrunning

Naive polling (check HF every N seconds) loses to bots that monitor the mempool.

**How professional liquidators work:**

1. Monitor pending txs for Chainlink oracle price updates
2. Simulate the oracle update to predict which positions become liquidatable
3. Submit liquidation tx in the same block, immediately after the oracle update
4. Use Flashbots `eth_sendBundle` to guarantee ordering (oracle tx → liquidation tx)

This is the single biggest differentiator. Without mempool awareness, the bot will always
arrive late to competitive liquidations.

**Implementation:**

- `alloy::providers::ext::TxPoolApi` for pending tx subscription
- Identify oracle contract addresses per protocol (Chainlink price feeds)
- Simulate price impact on indexed positions using `alloy::sol!` calls
- Bundle via Flashbots Protect RPC or MEV-Share for private submission

### 14.8 Solana Liquidation (Phase 2)

Solana lacks native flash loans at Aave scale, so liquidators need capital on hand.
However, positions are smaller ($100-$10K typical).

- Start with $1-5K in USDC/SOL
- Use Jito bundles for priority execution
- Each protocol (MarginFi, Kamino, Solend, Drift) has its own CPI interface
- Existing `mev-strategies` CIL handles the detection + profitability logic
- Jito tip = dynamic based on liquidation profit (e.g., 10% of expected profit)

### 14.9 Bot Config

```toml
[bot]
mode = "paper"                          # "paper" or "live"
scan_interval_ms = 1000                 # Position polling frequency
mempool_enabled = true                  # Monitor pending txs

[protocols]
enabled = ["aave_v3_eth", "compound_v3_eth"]
health_factor_threshold = 1.05          # Start monitoring below this
min_collateral_usd = 100.0              # Skip dust positions

[execution]
use_flash_loans = true                  # Always true on EVM
flash_loan_provider = "aave_v3"         # Aave v3 flash loan (0.05% fee)
dex_router = "uniswap_v3"              # Collateral swap venue
max_gas_gwei = 100                      # Skip if gas too expensive
priority_fee_strategy = "dynamic"       # "dynamic" | "fixed"
fixed_priority_fee_gwei = 2             # If strategy = "fixed"
use_flashbots = true                    # Private tx submission via Flashbots

[risk]
min_profit_usd = 5.0                    # Skip unprofitable liquidations
max_gas_budget_eth = 0.05               # Per-tx gas ceiling
max_concurrent_txs = 3                  # Limit in-flight txs
circuit_breaker_reverts = 5             # Pause after N consecutive reverts
daily_gas_budget_eth = 1.0              # Total daily gas spend limit

[solana]                                # Phase 2
enabled = false
max_capital_per_liquidation = 5000.0    # USDC
jito_tip_pct = 10.0                     # % of expected profit as Jito tip
protocols = ["marginfi", "kamino"]

[api]
host = "0.0.0.0"
port = 4300
```

### 14.10 API Endpoints

```
GET  /health                    Liveness check
GET  /status                    Bot state, uptime, mode
GET  /positions                 Indexed at-risk positions (HF < threshold)
GET  /liquidations              Executed liquidation history
GET  /liquidations/:tx_hash     Single liquidation detail
GET  /metrics                   P&L summary, win rate, gas costs, profit by protocol
GET  /config                    Current configuration
POST /config                    Hot-reload config
POST /start                     Start monitoring + execution
POST /stop                      Graceful shutdown
WS   /ws/live                   Real-time liquidation events stream
```

### 14.11 P&L Tracking

Each liquidation records:

| Field                 | Description                                     |
| --------------------- | ----------------------------------------------- |
| `tx_hash`             | On-chain transaction hash                       |
| `protocol`            | e.g. "aave_v3_eth"                              |
| `borrower`            | Liquidated position owner                       |
| `debt_asset`          | e.g. USDC                                       |
| `collateral_asset`    | e.g. WETH                                       |
| `debt_repaid`         | Amount of debt repaid                           |
| `collateral_received` | Discounted collateral received                  |
| `collateral_sold_for` | USDC received from DEX swap                     |
| `flash_loan_fee`      | 0.05% of borrowed amount                        |
| `gas_cost_eth`        | Actual gas spent                                |
| `gas_cost_usd`        | Gas in USD at tx time                           |
| `net_profit_usd`      | collateral_sold - debt_repaid - flash_fee - gas |
| `latency_ms`          | Time from detection to tx confirmation          |
| `block_number`        | Block where liquidation landed                  |

Daily aggregation: total profit, total gas, win rate, avg profit per liquidation,
profit by protocol, profit by collateral type.

### 14.12 Implementation Roadmap

**Phase 1: Scaffold + Indexer**

- [ ] Scaffold the closed-source liquidation bot repo (standalone Rust binary)
- [ ] Implement health-factor indexer using `alloy` WebSocket subscription
- [ ] Index Aave v3 positions on Ethereum mainnet
- [ ] Write + test `FlashLiquidator.sol` using Foundry
- [ ] Deploy contract to Sepolia testnet
- [ ] Paper mode: log would-be liquidations without submitting txs

**Phase 2: Executor + Pipeline**

- [ ] Implement `EvmExecutor` with `alloy` tx signing and submission
- [ ] Wire profitability engine (port `mev-strategies` CIL)
- [ ] Build scan → evaluate → risk-check → execute pipeline loop
- [ ] REST API + WS streaming (reuse polybot-api pattern)
- [ ] P&L tracking per liquidation
- [ ] End-to-end test on Sepolia: flash loan liquidation cycle

**Phase 3: Mainnet Deploy**

- [ ] Deploy `FlashLiquidator.sol` to Ethereum mainnet
- [ ] Deploy bot to server (Docker)
- [ ] Wire into Engine dashboard for admin monitoring
- [ ] Daily P&L summary reports
- [ ] Add Compound v3 as second protocol

**Phase 4: Competitive Edge**

- [ ] Mempool watcher: detect pending Chainlink oracle updates
- [ ] Simulate post-oracle health factors to predict liquidations
- [ ] EIP-1559 dynamic priority fee bidding
- [ ] Flashbots bundle submission for private ordering
- [ ] Add retry/fallback for DEX swap routes (Uniswap → Curve → 1inch)

**Phase 5: Multi-Chain Expansion**

- [ ] Add Base Aave v3 + Arbitrum Aave v3
- [ ] Per-chain FlashLiquidator contract deployments
- [ ] Unified P&L across chains

**Phase 6: Solana (after EVM is profitable)**

- [ ] Add `solana-client` + MarginFi/Kamino SDK integration
- [ ] Health factor polling for Solana lending positions
- [ ] Jito bundle builder for liquidation + swap
- [ ] Capital management: track deployed capital per protocol
- [ ] Wire into same dashboard and P&L tracker

### 14.13 Revenue Model

- **Admin-operated first**: run as an internal profit center under the admin account
- **Platform offering later**: expose as a bot type users can deploy
- Platform takes 10-20% of liquidation profits (or flat subscription)
- Flash loan bots are especially attractive: users need zero capital, platform takes a cut of pure profit
- Tiered access: Pro gets Aave-only, Institutional gets all protocols + mempool + Flashbots
