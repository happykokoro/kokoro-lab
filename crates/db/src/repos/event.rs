use anyhow::Result;
use async_trait::async_trait;
use sqlx::PgPool;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, sqlx::FromRow)]
pub struct EventRow {
    pub id: i64,
    pub timestamp: i64,
    pub event_type: String,
    pub payload: serde_json::Value,
}

/// Repository trait for event persistence.
#[async_trait]
pub trait EventRepo: Send + Sync {
    async fn append(
        &self,
        timestamp: i64,
        event_type: &str,
        payload: serde_json::Value,
    ) -> Result<i64>;
    async fn list_recent(&self, limit: i64) -> Result<Vec<EventRow>>;
    async fn list_by_type(&self, event_type: &str, limit: i64) -> Result<Vec<EventRow>>;
}

/// PostgreSQL implementation.
pub struct PgEventRepo {
    pool: PgPool,
}

impl PgEventRepo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl EventRepo for PgEventRepo {
    async fn append(
        &self,
        timestamp: i64,
        event_type: &str,
        payload: serde_json::Value,
    ) -> Result<i64> {
        let row: (i64,) = sqlx::query_as(
            r#"INSERT INTO events (timestamp, event_type, payload)
               VALUES ($1, $2, $3) RETURNING id"#,
        )
        .bind(timestamp)
        .bind(event_type)
        .bind(payload)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.0)
    }

    async fn list_recent(&self, limit: i64) -> Result<Vec<EventRow>> {
        let rows = sqlx::query_as::<_, EventRow>(
            r#"SELECT id, timestamp, event_type, payload
               FROM events ORDER BY id DESC LIMIT $1"#,
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    async fn list_by_type(&self, event_type: &str, limit: i64) -> Result<Vec<EventRow>> {
        let rows = sqlx::query_as::<_, EventRow>(
            r#"SELECT id, timestamp, event_type, payload
               FROM events WHERE event_type = $1 ORDER BY id DESC LIMIT $2"#,
        )
        .bind(event_type)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }
}
