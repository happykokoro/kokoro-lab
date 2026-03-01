use super::error::AppError;
use super::responses::{PositionsResponse, PositionsSummaryResponse};
use crate::tenant::TenantId;
use crate::AppState;
use axum::{
    extract::{Query, State},
    response::IntoResponse,
    Json,
};
use std::sync::Arc;

pub(crate) async fn get_positions(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let positions: Vec<_> = state.positions.iter().map(|e| e.value().clone()).collect();
    let count = positions.len();
    Json(PositionsResponse { positions, count })
}

#[derive(serde::Deserialize)]
pub(crate) struct HistoryQuery {
    status: Option<String>,
    limit: Option<i64>,
}

/// GET /api/positions/history — Query historical positions from PostgreSQL.
pub(crate) async fn get_position_history(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HistoryQuery>,
) -> Result<impl IntoResponse, AppError> {
    let pool = state.db_pool().as_ref().ok_or_else(|| {
        AppError::bad_request("PostgreSQL not configured — set DATABASE_URL to enable history")
    })?;

    let repo = kokoro_db::PgPositionRepo::new(pool.clone());
    let limit = q.limit.unwrap_or(100).min(500);

    let rows = if let Some(status) = &q.status {
        kokoro_db::PositionRepo::list_by_status(&repo, status, limit).await
    } else {
        kokoro_db::PositionRepo::list_recent(&repo, limit).await
    };

    match rows {
        Ok(rows) => Ok(Json(
            serde_json::json!({ "positions": rows, "count": rows.len() }),
        )),
        Err(e) => Err(AppError::internal(format!("DB query failed: {e}"))),
    }
}

/// GET /api/positions/tenant — Get positions for a specific tenant.
/// Tenant ID is extracted from X-Tenant-Id header (default: "default").
pub(crate) async fn get_tenant_positions(
    State(state): State<Arc<AppState>>,
    tenant: TenantId,
) -> impl IntoResponse {
    let ctx = state.tenants().get_or_create(&tenant.0);
    let positions: Vec<_> = ctx.positions.iter().map(|e| e.value().clone()).collect();
    let count = positions.len();
    Json(serde_json::json!({
        "tenant_id": tenant.0,
        "positions": positions,
        "count": count,
    }))
}

pub(crate) async fn get_positions_summary(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let positions: Vec<_> = state.positions.iter().map(|e| e.value().clone()).collect();
    let open_positions = positions
        .iter()
        .filter(|p| p.status == shared::types::PositionStatus::Open)
        .count();
    let closed_positions = positions
        .iter()
        .filter(|p| p.status != shared::types::PositionStatus::Open)
        .count();
    let total_positions = positions.len();
    let total_pnl_sol: f64 = positions.iter().map(|p| p.pnl_sol).sum();
    let total_deployed_sol: f64 = positions
        .iter()
        .filter(|p| p.status == shared::types::PositionStatus::Open)
        .map(|p| p.amount_sol)
        .sum();
    let total_realized_pnl: f64 = positions
        .iter()
        .filter(|p| p.status != shared::types::PositionStatus::Open)
        .map(|p| p.pnl_sol)
        .sum();
    let total_unrealized_pnl: f64 = positions
        .iter()
        .filter(|p| p.status == shared::types::PositionStatus::Open)
        .map(|p| p.pnl_sol)
        .sum();
    let winning = positions
        .iter()
        .filter(|p| p.status != shared::types::PositionStatus::Open && p.pnl_sol > 0.0)
        .count();
    let win_rate = if closed_positions > 0 {
        winning as f64 / closed_positions as f64
    } else {
        0.0
    };

    Json(PositionsSummaryResponse {
        open_positions,
        closed_positions,
        total_positions,
        total_pnl_sol,
        total_deployed_sol,
        total_realized_pnl,
        total_unrealized_pnl,
        win_rate,
    })
}
