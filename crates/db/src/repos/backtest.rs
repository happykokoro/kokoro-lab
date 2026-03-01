use anyhow::Result;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::PgPool;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, sqlx::FromRow)]
pub struct BacktestRow {
    pub id: String,
    pub scenario: Option<String>,
    pub token_mint: String,
    pub steps: i64,
    pub status: String,
    pub result: Option<serde_json::Value>,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
}

/// Repository trait for backtest result persistence.
#[async_trait]
pub trait BacktestRepo: Send + Sync {
    async fn insert(&self, row: &BacktestRow) -> Result<()>;
    async fn update_status(
        &self,
        id: &str,
        status: &str,
        result: Option<serde_json::Value>,
        error: Option<&str>,
    ) -> Result<()>;
    async fn get_by_id(&self, id: &str) -> Result<Option<BacktestRow>>;
    async fn list_recent(&self, limit: i64) -> Result<Vec<BacktestRow>>;
}

/// PostgreSQL implementation.
pub struct PgBacktestRepo {
    pool: PgPool,
}

impl PgBacktestRepo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl BacktestRepo for PgBacktestRepo {
    async fn insert(&self, row: &BacktestRow) -> Result<()> {
        sqlx::query(
            r#"INSERT INTO backtest_results (id, scenario, token_mint, steps, status, created_at, started_at)
               VALUES ($1, $2, $3, $4, $5, $6, $7)"#,
        )
        .bind(&row.id)
        .bind(&row.scenario)
        .bind(&row.token_mint)
        .bind(row.steps)
        .bind(&row.status)
        .bind(row.created_at)
        .bind(row.started_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn update_status(
        &self,
        id: &str,
        status: &str,
        result: Option<serde_json::Value>,
        error: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            r#"UPDATE backtest_results
               SET status = $2, result = $3, error = $4, completed_at = NOW()
               WHERE id = $1"#,
        )
        .bind(id)
        .bind(status)
        .bind(result)
        .bind(error)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn get_by_id(&self, id: &str) -> Result<Option<BacktestRow>> {
        let row = sqlx::query_as::<_, BacktestRow>(
            r#"SELECT id, scenario, token_mint, steps, status,
                      result, error, created_at, started_at, completed_at
               FROM backtest_results WHERE id = $1"#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    async fn list_recent(&self, limit: i64) -> Result<Vec<BacktestRow>> {
        let rows = sqlx::query_as::<_, BacktestRow>(
            r#"SELECT id, scenario, token_mint, steps, status,
                      result, error, created_at, started_at, completed_at
               FROM backtest_results ORDER BY created_at DESC LIMIT $1"#,
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }
}
