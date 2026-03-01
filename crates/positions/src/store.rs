use std::sync::Arc;
use tracing::{debug, info};

use shared_types::types::{PortfolioSummary, Position, PositionStatus, TradingSignal};

// ══════════════════════════════════════════════════════════════════
//  Position Store (migrated from position-tracker/src/tracker.rs)
//
//  Bug fix #9: user_id is always set to None (single-user mode).
//  Bug fix #33: persist is called INSIDE the lock guard to prevent
//               double-close race conditions.
// ══════════════════════════════════════════════════════════════════

pub(crate) type PersistFn = Arc<dyn Fn(&Position) + Send + Sync>;

pub struct PositionStore {
    positions: tokio::sync::RwLock<Vec<Position>>,
    max_history: usize,
    default_stop_loss: f64,
    default_take_profit: f64,
    persist_fn: Option<PersistFn>,
    stop_loss_confirmation_secs: i64,
    take_profit_confirmation_secs: i64,
}

impl PositionStore {
    pub fn new(default_stop_loss: f64, default_take_profit: f64) -> Self {
        Self {
            positions: tokio::sync::RwLock::new(Vec::new()),
            max_history: 500,
            default_stop_loss,
            default_take_profit,
            persist_fn: None,
            stop_loss_confirmation_secs: 10,
            take_profit_confirmation_secs: 5,
        }
    }

    pub fn with_confirmation_windows(mut self, stop_loss_secs: i64, take_profit_secs: i64) -> Self {
        self.stop_loss_confirmation_secs = stop_loss_secs;
        self.take_profit_confirmation_secs = take_profit_secs;
        self
    }

    pub fn with_persist_fn(mut self, f: PersistFn) -> Self {
        self.persist_fn = Some(f);
        self
    }

    fn persist(&self, pos: &Position) {
        if let Some(ref f) = self.persist_fn {
            f(pos);
        }
    }

    // ── Queries ──────────────────────────────────────────────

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

    pub async fn total_deployed_sol(&self) -> f64 {
        let positions = self.positions.read().await;
        positions
            .iter()
            .filter(|p| p.status == PositionStatus::Open)
            .map(|p| p.amount_sol)
            .sum()
    }

    pub async fn get_open_positions(&self) -> Vec<Position> {
        let positions = self.positions.read().await;
        positions
            .iter()
            .filter(|p| p.status == PositionStatus::Open)
            .cloned()
            .collect()
    }

    pub async fn get_all_positions(&self, limit: usize) -> Vec<Position> {
        let positions = self.positions.read().await;
        positions.iter().take(limit).cloned().collect()
    }

    pub async fn get_summary(&self) -> PortfolioSummary {
        let positions = self.positions.read().await;

        let open: Vec<&Position> = positions
            .iter()
            .filter(|p| p.status == PositionStatus::Open)
            .collect();
        let closed: Vec<&Position> = positions
            .iter()
            .filter(|p| p.status != PositionStatus::Open)
            .collect();

        let total_deployed: f64 = open.iter().map(|p| p.amount_sol).sum();
        let total_unrealized: f64 = open.iter().map(|p| p.pnl_sol).sum();
        let total_realized: f64 = closed.iter().map(|p| p.pnl_sol).sum();

        let wins = closed.iter().filter(|p| p.pnl_sol > 0.0).count();
        let win_rate = if closed.is_empty() {
            0.0
        } else {
            wins as f64 / closed.len() as f64
        };

        let best = positions
            .iter()
            .map(|p| p.pnl_pct)
            .fold(f64::NEG_INFINITY, f64::max);
        let worst = positions
            .iter()
            .map(|p| p.pnl_pct)
            .fold(f64::INFINITY, f64::min);

        PortfolioSummary {
            open_positions: open.len(),
            closed_positions: closed.len(),
            total_deployed_sol: total_deployed,
            total_realized_pnl: total_realized,
            total_unrealized_pnl: total_unrealized,
            best_trade_pnl_pct: if best.is_finite() { best } else { 0.0 },
            worst_trade_pnl_pct: if worst.is_finite() { worst } else { 0.0 },
            win_rate,
        }
    }

    // ── Mutations ────────────────────────────────────────────

    pub async fn open_position(&self, signal: &TradingSignal) -> Position {
        self.open_position_with_id(signal, &uuid::Uuid::new_v4().to_string())
            .await
    }

    pub async fn open_position_with_id(&self, signal: &TradingSignal, id: &str) -> Position {
        // Bug fix #9: user_id is always None (single-user mode)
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

        info!(
            "POSITION OPENED: {} {} | {:.4} SOL @ {:.6}",
            &position.id[..8],
            &signal.token_mint[..signal.token_mint.len().min(8)],
            position.amount_sol,
            position.entry_price,
        );

        let mut positions = self.positions.write().await;
        positions.insert(0, position.clone());
        if positions.len() > self.max_history {
            positions.truncate(self.max_history);
        }
        // Bug fix #33: persist INSIDE the lock guard
        self.persist(&position);
        drop(positions);

        position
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
                    tracing::warn!(
                        position = %pos.id,
                        price = %new_price,
                        "Rejected invalid price update"
                    );
                    continue;
                }
                pos.current_price = *new_price;
                if pos.entry_price > 0.0 {
                    pos.pnl_pct = (pos.current_price - pos.entry_price) / pos.entry_price;
                    pos.pnl_sol = pos.amount_sol * pos.pnl_pct;
                }

                // Time-smoothed stop-loss: require sustained breach
                let now = chrono::Utc::now().timestamp();
                if pos.pnl_pct <= pos.stop_loss_pct {
                    let breach_start = *pos.stop_loss_breach_start.get_or_insert(now);
                    let breach_secs = now - breach_start;
                    if breach_secs >= self.stop_loss_confirmation_secs {
                        pos.status = PositionStatus::StoppedOut;
                        pos.close_reason = Some(format!(
                            "Stop-loss: {:.1}% <= {:.1}% (confirmed {}s)",
                            pos.pnl_pct * 100.0,
                            pos.stop_loss_pct * 100.0,
                            breach_secs,
                        ));
                        pos.closed_at = Some(now);
                        to_close.push(pos.id.clone());
                        self.persist(pos);
                        info!(
                            "STOP-LOSS: {} {} pnl={:.1}% (confirmed {}s)",
                            &pos.id[..8],
                            &pos.token_mint[..pos.token_mint.len().min(8)],
                            pos.pnl_pct * 100.0,
                            breach_secs,
                        );
                    } else {
                        debug!(
                            "Stop-loss breach pending: {} {:.1}% for {}s/{}s",
                            &pos.id[..8],
                            pos.pnl_pct * 100.0,
                            breach_secs,
                            self.stop_loss_confirmation_secs,
                        );
                    }
                } else {
                    pos.stop_loss_breach_start = None;
                }

                // Time-smoothed take-profit: require sustained breach
                if pos.status == PositionStatus::Open && pos.pnl_pct >= pos.take_profit_pct {
                    let breach_start = *pos.take_profit_breach_start.get_or_insert(now);
                    let breach_secs = now - breach_start;
                    if breach_secs >= self.take_profit_confirmation_secs {
                        pos.status = PositionStatus::TookProfit;
                        pos.close_reason = Some(format!(
                            "Take-profit: {:.1}% >= {:.1}% (confirmed {}s)",
                            pos.pnl_pct * 100.0,
                            pos.take_profit_pct * 100.0,
                            breach_secs,
                        ));
                        pos.closed_at = Some(now);
                        to_close.push(pos.id.clone());
                        self.persist(pos);
                        info!(
                            "TAKE-PROFIT: {} {} pnl=+{:.1}% (confirmed {}s)",
                            &pos.id[..8],
                            &pos.token_mint[..pos.token_mint.len().min(8)],
                            pos.pnl_pct * 100.0,
                            breach_secs,
                        );
                    } else {
                        debug!(
                            "Take-profit breach pending: {} +{:.1}% for {}s/{}s",
                            &pos.id[..8],
                            pos.pnl_pct * 100.0,
                            breach_secs,
                            self.take_profit_confirmation_secs,
                        );
                    }
                } else if pos.status == PositionStatus::Open {
                    pos.take_profit_breach_start = None;
                }
            }
        }

        to_close
    }

    /// Bug fix #33: persist is done INSIDE the lock guard.
    pub async fn close_position(&self, position_id: &str, reason: &str) -> bool {
        let mut positions = self.positions.write().await;
        if let Some(pos) = positions.iter_mut().find(|p| p.id == position_id) {
            if pos.status != PositionStatus::Open {
                return false;
            }
            pos.status = PositionStatus::Closed;
            pos.close_reason = Some(reason.to_string());
            pos.closed_at = Some(chrono::Utc::now().timestamp());
            // Bug fix #33: persist INSIDE the lock guard to prevent double-close
            self.persist(pos);
            info!(
                "POSITION CLOSED: {} {} reason=\"{}\" pnl={:.1}%",
                &pos.id[..8],
                &pos.token_mint[..pos.token_mint.len().min(8)],
                reason,
                pos.pnl_pct * 100.0,
            );
            true
        } else {
            false
        }
    }

    pub async fn close_by_token(&self, token_mint: &str, reason: &str) -> Vec<String> {
        let mut closed_ids = Vec::new();
        let mut positions = self.positions.write().await;
        for pos in positions.iter_mut() {
            if pos.status == PositionStatus::Open && pos.token_mint == token_mint {
                pos.status = PositionStatus::Closed;
                pos.close_reason = Some(reason.to_string());
                pos.closed_at = Some(chrono::Utc::now().timestamp());
                closed_ids.push(pos.id.clone());
                // Bug fix #33: persist INSIDE the lock guard
                self.persist(pos);
                debug!("Closed position {} (token sell signal)", &pos.id[..8]);
            }
        }
        closed_ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared_types::types::{SignalAction, SignalMetadata, TrendDirection};

    fn make_signal(token_mint: &str, amount_sol: f64) -> TradingSignal {
        TradingSignal {
            signal_id: uuid::Uuid::new_v4().to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            action: SignalAction::Buy,
            token_mint: token_mint.to_string(),
            token_symbol: Some("TEST".to_string()),
            amount_sol,
            confidence: 0.8,
            urgency: 0.5,
            source_wallet: "Wallet111111111111111111111111111111111111111".to_string(),
            price_at_signal: 0.001,
            metadata: SignalMetadata {
                dex_used: "Jupiter".to_string(),
                liquidity_usd: 50_000.0,
                holder_count: Some(500),
                safety_score: 0.85,
                trend_direction: TrendDirection::WeakUp,
                volatility: 0.001,
            },
            chain: None,
        }
    }

    #[tokio::test]
    async fn test_open_position() {
        let store = PositionStore::new(-0.15, 0.50);
        let signal = make_signal("TokenA11111111111111111111111111111", 2.0);
        let pos = store.open_position(&signal).await;

        assert_eq!(pos.status, PositionStatus::Open);
        assert_eq!(pos.amount_sol, 2.0);
        assert_eq!(pos.entry_price, 0.001);
        assert_eq!(pos.pnl_sol, 0.0);
        assert_eq!(pos.stop_loss_pct, -0.15);
        assert_eq!(pos.take_profit_pct, 0.50);
        // Bug fix #9: user_id should always be None
        assert!(pos.user_id.is_none());
    }

    #[tokio::test]
    async fn test_open_count() {
        let store = PositionStore::new(-0.15, 0.50);
        assert_eq!(store.open_count().await, 0);

        store
            .open_position(&make_signal("Tok111111111111111111111111111111111", 1.0))
            .await;
        store
            .open_position(&make_signal("Tok222222222222222222222222222222222", 1.0))
            .await;
        assert_eq!(store.open_count().await, 2);
    }

    #[tokio::test]
    async fn test_exposure_for_token() {
        let store = PositionStore::new(-0.15, 0.50);
        let mint = "TokenX11111111111111111111111111111";

        store.open_position(&make_signal(mint, 1.5)).await;
        store.open_position(&make_signal(mint, 2.5)).await;
        store
            .open_position(&make_signal("OtherTok1111111111111111111111111", 3.0))
            .await;

        let exposure = store.exposure_for(mint).await;
        assert!((exposure - 4.0).abs() < f64::EPSILON);
    }

    #[tokio::test]
    async fn test_total_deployed_sol() {
        let store = PositionStore::new(-0.15, 0.50);
        store
            .open_position(&make_signal("Tok111111111111111111111111111111111", 1.0))
            .await;
        store
            .open_position(&make_signal("Tok222222222222222222222222222222222", 2.0))
            .await;
        store
            .open_position(&make_signal("Tok333333333333333333333333333333333", 3.0))
            .await;

        let total = store.total_deployed_sol().await;
        assert!((total - 6.0).abs() < f64::EPSILON);
    }

    #[tokio::test]
    async fn test_close_position() {
        let store = PositionStore::new(-0.15, 0.50);
        let pos = store
            .open_position(&make_signal("Tok111111111111111111111111111111111", 1.0))
            .await;

        let closed = store.close_position(&pos.id, "Manual close").await;
        assert!(closed);
        assert_eq!(store.open_count().await, 0);

        let closed2 = store.close_position(&pos.id, "Again").await;
        assert!(!closed2);
    }

    #[tokio::test]
    async fn test_close_by_token() {
        let store = PositionStore::new(-0.15, 0.50);
        let mint = "TokenY11111111111111111111111111111";

        store.open_position(&make_signal(mint, 1.0)).await;
        store.open_position(&make_signal(mint, 2.0)).await;
        store
            .open_position(&make_signal("OtherTok2222222222222222222222222", 3.0))
            .await;

        let closed_ids = store.close_by_token(mint, "Whale sold").await;
        assert_eq!(closed_ids.len(), 2);
        assert_eq!(store.open_count().await, 1);
    }

    #[tokio::test]
    async fn test_update_prices_triggers_stop_loss() {
        // Instant confirmation for backward-compatible behavior
        let store = PositionStore::new(-0.10, 0.50).with_confirmation_windows(0, 0);
        let mint = "TokenSL1111111111111111111111111111";
        let pos = store.open_position(&make_signal(mint, 1.0)).await;

        let to_close = store.update_prices(&[(mint.to_string(), 0.0008)]).await;

        assert_eq!(to_close.len(), 1);
        assert_eq!(to_close[0], pos.id);

        let positions = store.get_all_positions(10).await;
        let stopped = positions.iter().find(|p| p.id == pos.id).unwrap();
        assert_eq!(stopped.status, PositionStatus::StoppedOut);
    }

    #[tokio::test]
    async fn test_update_prices_triggers_take_profit() {
        let store = PositionStore::new(-0.15, 0.40).with_confirmation_windows(0, 0);
        let mint = "TokenTP1111111111111111111111111111";
        let pos = store.open_position(&make_signal(mint, 1.0)).await;

        let to_close = store.update_prices(&[(mint.to_string(), 0.0015)]).await;

        assert_eq!(to_close.len(), 1);
        let positions = store.get_all_positions(10).await;
        let took = positions.iter().find(|p| p.id == pos.id).unwrap();
        assert_eq!(took.status, PositionStatus::TookProfit);
    }

    #[tokio::test]
    async fn test_stop_loss_requires_sustained_breach() {
        // 10s confirmation — a single breach should NOT trigger
        let store = PositionStore::new(-0.10, 0.50).with_confirmation_windows(10, 5);
        let mint = "TokenSLT111111111111111111111111111";
        store.open_position(&make_signal(mint, 1.0)).await;

        // First breach: should start tracking but NOT close
        let to_close = store.update_prices(&[(mint.to_string(), 0.0008)]).await;
        assert!(to_close.is_empty());

        // Position should still be open with breach_start set
        let positions = store.get_open_positions().await;
        assert_eq!(positions.len(), 1);
        assert!(positions[0].stop_loss_breach_start.is_some());
    }

    #[tokio::test]
    async fn test_stop_loss_breach_resets_on_recovery() {
        let store = PositionStore::new(-0.10, 0.50).with_confirmation_windows(10, 5);
        let mint = "TokenSLR111111111111111111111111111";
        store.open_position(&make_signal(mint, 1.0)).await;

        // Breach
        let to_close = store.update_prices(&[(mint.to_string(), 0.0008)]).await;
        assert!(to_close.is_empty());

        // Recovery — price back above stop-loss
        let to_close = store.update_prices(&[(mint.to_string(), 0.00095)]).await;
        assert!(to_close.is_empty());

        // breach_start should be cleared
        let positions = store.get_open_positions().await;
        assert_eq!(positions.len(), 1);
        assert!(positions[0].stop_loss_breach_start.is_none());
    }

    #[tokio::test]
    async fn test_get_summary_empty() {
        let store = PositionStore::new(-0.15, 0.50);
        let summary = store.get_summary().await;

        assert_eq!(summary.open_positions, 0);
        assert_eq!(summary.closed_positions, 0);
        assert_eq!(summary.total_deployed_sol, 0.0);
        assert_eq!(summary.win_rate, 0.0);
    }

    #[tokio::test]
    async fn test_get_summary_with_positions() {
        let store = PositionStore::new(-0.15, 0.50);
        store
            .open_position(&make_signal("Tok1S1111111111111111111111111111111", 2.0))
            .await;
        store
            .open_position(&make_signal("Tok2S2222222222222222222222222222222", 3.0))
            .await;

        let summary = store.get_summary().await;
        assert_eq!(summary.open_positions, 2);
        assert!((summary.total_deployed_sol - 5.0).abs() < f64::EPSILON);
    }

    #[tokio::test]
    async fn test_get_open_positions() {
        let store = PositionStore::new(-0.15, 0.50);
        let pos1 = store
            .open_position(&make_signal("Tok1OP111111111111111111111111111111", 1.0))
            .await;
        store
            .open_position(&make_signal("Tok2OP222222222222222222222222222222", 2.0))
            .await;
        store.close_position(&pos1.id, "test").await;

        let open = store.get_open_positions().await;
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].amount_sol, 2.0);
    }
}
