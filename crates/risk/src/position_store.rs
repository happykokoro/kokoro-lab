use tracing::info;

use shared_types::types::{Position, PositionStatus, TradingSignal};

// ──────────────────────────────────────────────────────────────────
//  Minimal position query trait
//  The risk manager needs to query positions but shouldn't own them.
// ──────────────────────────────────────────────────────────────────

/// Lightweight position store for the risk manager's queries.
/// Mirrors the signal-engine's PositionTracker but lives in this crate.
pub struct PositionStore {
    positions: tokio::sync::RwLock<Vec<Position>>,
    max_history: usize,
    default_stop_loss: f64,
    default_take_profit: f64,
}

impl PositionStore {
    pub fn new(default_stop_loss: f64, default_take_profit: f64) -> Self {
        Self {
            positions: tokio::sync::RwLock::new(Vec::new()),
            max_history: 500,
            default_stop_loss,
            default_take_profit,
        }
    }

    pub async fn open_count(&self) -> usize {
        let positions = self.positions.read().await;
        positions
            .iter()
            .filter(|p| p.status == PositionStatus::Open)
            .count()
    }

    pub async fn exposure_for(&self, token_mint: &str) -> f64 {
        let positions = self.positions.read().await;
        positions
            .iter()
            .filter(|p| p.status == PositionStatus::Open && p.token_mint == token_mint)
            .map(|p| p.amount_sol)
            .sum()
    }

    pub async fn total_deployed(&self) -> f64 {
        let positions = self.positions.read().await;
        positions
            .iter()
            .filter(|p| p.status == PositionStatus::Open)
            .map(|p| p.amount_sol)
            .sum()
    }

    pub async fn get_all_positions(&self, limit: usize) -> Vec<Position> {
        let positions = self.positions.read().await;
        positions.iter().take(limit).cloned().collect()
    }

    pub async fn get_position_by_id(&self, id: &str) -> Option<Position> {
        let positions = self.positions.read().await;
        positions.iter().find(|p| p.id == id).cloned()
    }

    pub async fn update_prices(&self, price_updates: &[(String, f64)]) -> Vec<String> {
        let mut to_close = Vec::new();
        let mut positions = self.positions.write().await;

        for pos in positions
            .iter_mut()
            .filter(|p| p.status == PositionStatus::Open)
        {
            if let Some((_, new_price)) = price_updates
                .iter()
                .find(|(mint, _)| *mint == pos.token_mint)
            {
                // Reject invalid prices (NaN, Infinity, zero, negative)
                if !new_price.is_finite() || *new_price <= 0.0 {
                    continue;
                }
                pos.current_price = *new_price;
                if pos.entry_price > 0.0 {
                    pos.pnl_pct = (pos.current_price - pos.entry_price) / pos.entry_price;
                    pos.pnl_sol = pos.amount_sol * pos.pnl_pct;
                }

                if pos.pnl_pct <= pos.stop_loss_pct {
                    pos.status = PositionStatus::StoppedOut;
                    pos.close_reason = Some(format!(
                        "Stop-loss: {:.1}% <= {:.1}%",
                        pos.pnl_pct * 100.0,
                        pos.stop_loss_pct * 100.0,
                    ));
                    pos.closed_at = Some(chrono::Utc::now().timestamp());
                    to_close.push(pos.id.clone());
                    info!(
                        "STOP-LOSS: {} {} pnl={:.1}%",
                        &pos.id[..8],
                        &pos.token_mint[..pos.token_mint.len().min(8)],
                        pos.pnl_pct * 100.0,
                    );
                } else if pos.pnl_pct >= pos.take_profit_pct {
                    pos.status = PositionStatus::TookProfit;
                    pos.close_reason = Some(format!(
                        "Take-profit: {:.1}% >= {:.1}%",
                        pos.pnl_pct * 100.0,
                        pos.take_profit_pct * 100.0,
                    ));
                    pos.closed_at = Some(chrono::Utc::now().timestamp());
                    to_close.push(pos.id.clone());
                    info!(
                        "TAKE-PROFIT: {} {} pnl=+{:.1}%",
                        &pos.id[..8],
                        &pos.token_mint[..pos.token_mint.len().min(8)],
                        pos.pnl_pct * 100.0,
                    );
                }
            }
        }

        to_close
    }

    pub async fn open_position(&self, signal: &TradingSignal) -> Position {
        self.open_position_with_id(signal, &uuid::Uuid::new_v4().to_string())
            .await
    }

    pub async fn open_position_with_id(&self, signal: &TradingSignal, id: &str) -> Position {
        let position = Position {
            id: id.to_string(),
            token_mint: signal.token_mint.clone(),
            token_symbol: signal.token_symbol.clone(),
            entry_price: signal.price_at_signal,
            current_price: signal.price_at_signal,
            amount_sol: signal.amount_sol,
            token_amount: if signal.price_at_signal > 0.0 {
                signal.amount_sol / signal.price_at_signal
            } else {
                0.0
            },
            entry_timestamp: signal.timestamp,
            source_signal_id: signal.signal_id.clone(),
            source_wallet: signal.source_wallet.clone(),
            status: PositionStatus::Open,
            pnl_sol: 0.0,
            pnl_pct: 0.0,
            stop_loss_pct: self.default_stop_loss,
            take_profit_pct: self.default_take_profit,
            close_reason: None,
            closed_at: None,
            user_id: None,
            stop_loss_breach_start: None,
            take_profit_breach_start: None,
            contributing_factors: None,
            intended_price: None,
            fill_price: None,
            execution_slippage_bps: None,
            execution_cost_bps: None,
            execution_latency_ms: None,
            tx_signature: None,
            execution_backend: None,
            direction: None,
        };

        let mut positions = self.positions.write().await;
        positions.insert(0, position.clone());
        if positions.len() > self.max_history {
            positions.truncate(self.max_history);
        }
        position
    }
}
