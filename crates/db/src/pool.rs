use anyhow::Result;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tracing::info;

pub type DbPool = PgPool;

/// Create a PostgreSQL connection pool from DATABASE_URL environment variable.
/// Returns None if DATABASE_URL is not set (graceful degradation).
pub async fn create_pool() -> Result<Option<DbPool>> {
    let url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            info!("DATABASE_URL not set — running without PostgreSQL persistence");
            return Ok(None);
        }
    };

    let pool = PgPoolOptions::new()
        .max_connections(10)
        .min_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect(&url)
        .await?;

    info!("PostgreSQL connection pool created (max=10)");
    Ok(Some(pool))
}

/// Run embedded migrations from the migrations directory.
pub async fn run_migrations(pool: &DbPool) -> Result<()> {
    let migration_sql = include_str!("../migrations/001_initial_schema.sql");

    sqlx::raw_sql(migration_sql).execute(pool).await?;

    info!("Database migrations applied");
    Ok(())
}
