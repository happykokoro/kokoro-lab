-- ══════════════════════════════════════════════════════════════════
--  Issue #19: Cluster Coordinator tables
-- ══════════════════════════════════════════════════════════════════

-- Bot instances managed by the cluster coordinator
CREATE TABLE IF NOT EXISTS cluster_bots (
    id          TEXT PRIMARY KEY,
    user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    bot_type    TEXT NOT NULL CHECK (bot_type IN ('signal', 'arbitrage', 'liquidation')),
    status      TEXT NOT NULL DEFAULT 'idle' CHECK (status IN ('idle', 'executing', 'cooldown', 'error', 'stopped')),
    keypair_index INTEGER NOT NULL,
    capital_sol DOUBLE PRECISION NOT NULL DEFAULT 0.0,
    total_executions BIGINT NOT NULL DEFAULT 0,
    total_profit_sol DOUBLE PRECISION NOT NULL DEFAULT 0.0,
    last_heartbeat TIMESTAMPTZ,
    started_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_cluster_bots_user_id ON cluster_bots(user_id);
CREATE INDEX idx_cluster_bots_status  ON cluster_bots(status);

CREATE TRIGGER set_cluster_bots_updated_at
    BEFORE UPDATE ON cluster_bots
    FOR EACH ROW EXECUTE FUNCTION update_updated_at_column();

-- Trading opportunities detected and assigned by the coordinator
CREATE TABLE IF NOT EXISTS cluster_opportunities (
    id                  TEXT PRIMARY KEY,
    user_id             UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    opportunity_type    TEXT NOT NULL CHECK (opportunity_type IN ('signal', 'arbitrage', 'liquidation')),
    token_mint          TEXT NOT NULL,
    action              TEXT NOT NULL CHECK (action IN ('Buy', 'Sell', 'Hold')),
    estimated_profit_sol DOUBLE PRECISION NOT NULL DEFAULT 0.0,
    estimated_impact_bps INTEGER NOT NULL DEFAULT 0,
    confidence          DOUBLE PRECISION NOT NULL DEFAULT 0.0,
    urgency             DOUBLE PRECISION NOT NULL DEFAULT 0.0,
    source_data         JSONB NOT NULL DEFAULT '{}',
    status              TEXT NOT NULL DEFAULT 'detected' CHECK (status IN ('detected', 'assigned', 'executing', 'completed', 'failed', 'expired', 'cancelled')),
    assigned_bot_id     TEXT REFERENCES cluster_bots(id) ON DELETE SET NULL,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at          TIMESTAMPTZ NOT NULL,
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_cluster_opportunities_user_id    ON cluster_opportunities(user_id);
CREATE INDEX idx_cluster_opportunities_status     ON cluster_opportunities(status);
CREATE INDEX idx_cluster_opportunities_expires_at ON cluster_opportunities(expires_at);

CREATE TRIGGER set_cluster_opportunities_updated_at
    BEFORE UPDATE ON cluster_opportunities
    FOR EACH ROW EXECUTE FUNCTION update_updated_at_column();

-- Execution results for completed opportunities
CREATE TABLE IF NOT EXISTS cluster_executions (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    opportunity_id  TEXT NOT NULL REFERENCES cluster_opportunities(id) ON DELETE CASCADE,
    bot_id          TEXT NOT NULL REFERENCES cluster_bots(id) ON DELETE CASCADE,
    user_id         UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    success         BOOLEAN NOT NULL,
    tx_signature    TEXT,
    actual_profit_sol DOUBLE PRECISION NOT NULL DEFAULT 0.0,
    slippage_bps    INTEGER NOT NULL DEFAULT 0,
    execution_time_ms BIGINT NOT NULL DEFAULT 0,
    error           TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_cluster_executions_user_id ON cluster_executions(user_id);
CREATE INDEX idx_cluster_executions_bot_id  ON cluster_executions(bot_id);
