-- Kokoro Alpha Lab: Initial PostgreSQL Schema
-- Phase 1: Core tables for position, signal, event, and backtest persistence

-- ═══════════════════════════════════════════════════════════════
--  Positions
-- ═══════════════════════════════════════════════════════════════

CREATE TABLE IF NOT EXISTS positions (
    id              TEXT PRIMARY KEY,
    token_mint      TEXT NOT NULL,
    token_symbol    TEXT,
    entry_price     DOUBLE PRECISION NOT NULL,
    current_price   DOUBLE PRECISION NOT NULL DEFAULT 0,
    amount_sol      DOUBLE PRECISION NOT NULL,
    token_amount    DOUBLE PRECISION NOT NULL DEFAULT 0,
    entry_timestamp BIGINT NOT NULL,
    closed_at       BIGINT,
    source_signal_id TEXT NOT NULL DEFAULT '',
    source_wallet   TEXT NOT NULL DEFAULT '',
    status          TEXT NOT NULL DEFAULT 'open',  -- open, closed, stopped_out, took_profit
    pnl_sol         DOUBLE PRECISION NOT NULL DEFAULT 0,
    pnl_pct         DOUBLE PRECISION NOT NULL DEFAULT 0,
    stop_loss_pct   DOUBLE PRECISION NOT NULL DEFAULT -0.15,
    take_profit_pct DOUBLE PRECISION NOT NULL DEFAULT 0.30,
    close_reason    TEXT,
    contributing_factors TEXT[],  -- Array of factor names
    -- Execution tracking
    intended_price  DOUBLE PRECISION,
    fill_price      DOUBLE PRECISION,
    execution_slippage_bps DOUBLE PRECISION,
    execution_cost_bps     DOUBLE PRECISION,
    execution_latency_ms   BIGINT,
    tx_signature    TEXT,
    execution_backend TEXT,
    direction       TEXT,
    -- Metadata
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_positions_status ON positions(status);
CREATE INDEX idx_positions_token ON positions(token_mint);
CREATE INDEX idx_positions_entry_ts ON positions(entry_timestamp);

-- ═══════════════════════════════════════════════════════════════
--  Signals
-- ═══════════════════════════════════════════════════════════════

CREATE TABLE IF NOT EXISTS signals (
    signal_id       TEXT PRIMARY KEY,
    timestamp       BIGINT NOT NULL,
    action          TEXT NOT NULL,  -- buy, sell, hold
    token_mint      TEXT NOT NULL,
    token_symbol    TEXT,
    amount_sol      DOUBLE PRECISION NOT NULL DEFAULT 0,
    confidence      DOUBLE PRECISION NOT NULL,
    urgency         DOUBLE PRECISION NOT NULL DEFAULT 0,
    source_wallet   TEXT NOT NULL DEFAULT '',
    price_at_signal DOUBLE PRECISION NOT NULL,
    -- Risk check status
    risk_status     TEXT,  -- approved, rejected, pending, executed, expired
    reject_reason   TEXT,
    checked_at      BIGINT,
    expires_at      BIGINT,
    -- Metadata
    dex_used        TEXT,
    liquidity_usd   DOUBLE PRECISION,
    safety_score    DOUBLE PRECISION,
    trend_direction TEXT,
    volatility      DOUBLE PRECISION,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_signals_token ON signals(token_mint);
CREATE INDEX idx_signals_ts ON signals(timestamp);
CREATE INDEX idx_signals_confidence ON signals(confidence);

-- ═══════════════════════════════════════════════════════════════
--  Events (replacing JSONL append-only log)
-- ═══════════════════════════════════════════════════════════════

CREATE TABLE IF NOT EXISTS events (
    id              BIGSERIAL PRIMARY KEY,
    timestamp       BIGINT NOT NULL,
    event_type      TEXT NOT NULL,  -- signal, risk_decision, trade_execution, etc.
    payload         JSONB NOT NULL DEFAULT '{}',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_events_ts ON events(timestamp);
CREATE INDEX idx_events_type ON events(event_type);

-- ═══════════════════════════════════════════════════════════════
--  Factor Scorecards (periodic snapshots)
-- ═══════════════════════════════════════════════════════════════

CREATE TABLE IF NOT EXISTS factor_scorecards (
    id                  BIGSERIAL PRIMARY KEY,
    factor_name         TEXT NOT NULL,
    snapshot_at         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    total_signals       BIGINT NOT NULL DEFAULT 0,
    signals_acted_on    BIGINT NOT NULL DEFAULT 0,
    winning_trades      BIGINT NOT NULL DEFAULT 0,
    losing_trades       BIGINT NOT NULL DEFAULT 0,
    total_pnl_sol       DOUBLE PRECISION NOT NULL DEFAULT 0,
    max_consecutive_wins  INT NOT NULL DEFAULT 0,
    max_consecutive_losses INT NOT NULL DEFAULT 0,
    current_consecutive_losses INT NOT NULL DEFAULT 0,
    best_trade_pnl      DOUBLE PRECISION NOT NULL DEFAULT 0,
    worst_trade_pnl     DOUBLE PRECISION NOT NULL DEFAULT 0,
    avg_confidence       DOUBLE PRECISION NOT NULL DEFAULT 0,
    predictions_made     BIGINT NOT NULL DEFAULT 0,
    predictions_correct_direction BIGINT NOT NULL DEFAULT 0,
    cumulative_price_error DOUBLE PRECISION NOT NULL DEFAULT 0,
    -- Bucketed accuracy stored as JSONB for flexibility
    accuracy_buckets     JSONB NOT NULL DEFAULT '{}'
);

CREATE INDEX idx_factor_scorecards_name ON factor_scorecards(factor_name);
CREATE INDEX idx_factor_scorecards_time ON factor_scorecards(snapshot_at);

-- ═══════════════════════════════════════════════════════════════
--  Backtest Results (persisted from job queue)
-- ═══════════════════════════════════════════════════════════════

CREATE TABLE IF NOT EXISTS backtest_results (
    id              TEXT PRIMARY KEY,
    scenario        TEXT,
    token_mint      TEXT NOT NULL,
    steps           BIGINT NOT NULL,
    status          TEXT NOT NULL DEFAULT 'running',  -- running, completed, failed, cancelled
    result          JSONB,
    error           TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    started_at      TIMESTAMPTZ,
    completed_at    TIMESTAMPTZ
);

CREATE INDEX idx_backtest_results_status ON backtest_results(status);
CREATE INDEX idx_backtest_results_created ON backtest_results(created_at);
