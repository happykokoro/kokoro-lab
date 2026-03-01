use anyhow::Result;
use async_trait::async_trait;
use sqlx::PgPool;

/// Lightweight row struct for position persistence.
/// Decoupled from the shared Position type to avoid tight coupling.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, sqlx::FromRow)]
pub struct PositionRow {
    pub id: String,
    pub token_mint: String,
    pub token_symbol: Option<String>,
    pub entry_price: f64,
    pub current_price: f64,
    pub amount_sol: f64,
    pub token_amount: f64,
    pub entry_timestamp: i64,
    pub closed_at: Option<i64>,
    pub source_signal_id: String,
    pub source_wallet: String,
    pub status: String,
    pub pnl_sol: f64,
    pub pnl_pct: f64,
    pub stop_loss_pct: f64,
    pub take_profit_pct: f64,
    pub close_reason: Option<String>,
    pub contributing_factors: Option<Vec<String>>,
    pub intended_price: Option<f64>,
    pub fill_price: Option<f64>,
    pub execution_slippage_bps: Option<f64>,
    pub execution_cost_bps: Option<f64>,
    pub execution_latency_ms: Option<i64>,
    pub tx_signature: Option<String>,
    pub execution_backend: Option<String>,
    pub direction: Option<String>,
}

/// Repository trait for position persistence.
#[async_trait]
pub trait PositionRepo: Send + Sync {
    async fn upsert(&self, row: &PositionRow) -> Result<()>;
    async fn get_by_id(&self, id: &str) -> Result<Option<PositionRow>>;
    async fn list_by_status(&self, status: &str, limit: i64) -> Result<Vec<PositionRow>>;
    async fn list_recent(&self, limit: i64) -> Result<Vec<PositionRow>>;
}

/// PostgreSQL implementation.
pub struct PgPositionRepo {
    pool: PgPool,
}

impl PgPositionRepo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl PositionRepo for PgPositionRepo {
    async fn upsert(&self, row: &PositionRow) -> Result<()> {
        sqlx::query(
            r#"
            INSERT INTO positions (
                id, token_mint, token_symbol, entry_price, current_price,
                amount_sol, token_amount, entry_timestamp, closed_at,
                source_signal_id, source_wallet, status, pnl_sol, pnl_pct,
                stop_loss_pct, take_profit_pct, close_reason, contributing_factors,
                intended_price, fill_price, execution_slippage_bps,
                execution_cost_bps, execution_latency_ms, tx_signature,
                execution_backend, direction, updated_at
            ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                $11, $12, $13, $14, $15, $16, $17, $18, $19, $20,
                $21, $22, $23, $24, $25, $26, NOW()
            )
            ON CONFLICT (id) DO UPDATE SET
                current_price = EXCLUDED.current_price,
                closed_at = EXCLUDED.closed_at,
                status = EXCLUDED.status,
                pnl_sol = EXCLUDED.pnl_sol,
                pnl_pct = EXCLUDED.pnl_pct,
                close_reason = EXCLUDED.close_reason,
                fill_price = EXCLUDED.fill_price,
                execution_slippage_bps = EXCLUDED.execution_slippage_bps,
                execution_cost_bps = EXCLUDED.execution_cost_bps,
                execution_latency_ms = EXCLUDED.execution_latency_ms,
                tx_signature = EXCLUDED.tx_signature,
                updated_at = NOW()
            "#,
        )
        .bind(&row.id)
        .bind(&row.token_mint)
        .bind(&row.token_symbol)
        .bind(row.entry_price)
        .bind(row.current_price)
        .bind(row.amount_sol)
        .bind(row.token_amount)
        .bind(row.entry_timestamp)
        .bind(row.closed_at)
        .bind(&row.source_signal_id)
        .bind(&row.source_wallet)
        .bind(&row.status)
        .bind(row.pnl_sol)
        .bind(row.pnl_pct)
        .bind(row.stop_loss_pct)
        .bind(row.take_profit_pct)
        .bind(&row.close_reason)
        .bind(&row.contributing_factors)
        .bind(row.intended_price)
        .bind(row.fill_price)
        .bind(row.execution_slippage_bps)
        .bind(row.execution_cost_bps)
        .bind(row.execution_latency_ms)
        .bind(&row.tx_signature)
        .bind(&row.execution_backend)
        .bind(&row.direction)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn get_by_id(&self, id: &str) -> Result<Option<PositionRow>> {
        let row = sqlx::query_as::<_, PositionRow>(
            r#"SELECT id, token_mint, token_symbol, entry_price, current_price,
                   amount_sol, token_amount, entry_timestamp, closed_at,
                   source_signal_id, source_wallet, status, pnl_sol, pnl_pct,
                   stop_loss_pct, take_profit_pct, close_reason,
                   contributing_factors, intended_price, fill_price,
                   execution_slippage_bps, execution_cost_bps,
                   execution_latency_ms, tx_signature, execution_backend, direction
            FROM positions WHERE id = $1"#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    async fn list_by_status(&self, status: &str, limit: i64) -> Result<Vec<PositionRow>> {
        let rows = sqlx::query_as::<_, PositionRow>(
            r#"SELECT id, token_mint, token_symbol, entry_price, current_price,
                   amount_sol, token_amount, entry_timestamp, closed_at,
                   source_signal_id, source_wallet, status, pnl_sol, pnl_pct,
                   stop_loss_pct, take_profit_pct, close_reason,
                   contributing_factors, intended_price, fill_price,
                   execution_slippage_bps, execution_cost_bps,
                   execution_latency_ms, tx_signature, execution_backend, direction
            FROM positions WHERE status = $1
            ORDER BY entry_timestamp DESC LIMIT $2"#,
        )
        .bind(status)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    async fn list_recent(&self, limit: i64) -> Result<Vec<PositionRow>> {
        let rows = sqlx::query_as::<_, PositionRow>(
            r#"SELECT id, token_mint, token_symbol, entry_price, current_price,
                   amount_sol, token_amount, entry_timestamp, closed_at,
                   source_signal_id, source_wallet, status, pnl_sol, pnl_pct,
                   stop_loss_pct, take_profit_pct, close_reason,
                   contributing_factors, intended_price, fill_price,
                   execution_slippage_bps, execution_cost_bps,
                   execution_latency_ms, tx_signature, execution_backend, direction
            FROM positions ORDER BY entry_timestamp DESC LIMIT $1"#,
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }
}
