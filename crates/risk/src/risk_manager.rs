use std::sync::Arc;
use tracing::{debug, info, warn};

use shared_types::types::{SignalAction, TokenProfile, TradingSignal};

use crate::config::RiskManagerConfig;
use crate::position_store::PositionStore;
use crate::rate_limiter::RateLimiter;
use crate::types::{MarketContext, RiskCheckedSignal, RiskVerdict, SignalStatus};

// ──────────────────────────────────────────────────────────────────
//  Risk Manager
// ──────────────────────────────────────────────────────────────────

pub struct RiskManager {
    pub(crate) config: RiskManagerConfig,
    positions: Arc<PositionStore>,
    rate_limiter: RateLimiter,
    pub(crate) circuit_breaker_tripped: std::sync::atomic::AtomicBool,
}

impl RiskManager {
    pub fn new(config: RiskManagerConfig, positions: Arc<PositionStore>) -> Self {
        Self {
            config,
            positions,
            rate_limiter: RateLimiter::new(),
            circuit_breaker_tripped: std::sync::atomic::AtomicBool::new(false),
        }
    }

    pub async fn evaluate(&self, signal: TradingSignal, ctx: &MarketContext) -> RiskVerdict {
        self.evaluate_with_profile(signal, ctx, None).await
    }

    pub async fn evaluate_with_profile(
        &self,
        signal: TradingSignal,
        ctx: &MarketContext,
        token_profile: Option<&TokenProfile>,
    ) -> RiskVerdict {
        let now = chrono::Utc::now().timestamp();

        // 0. Drawdown circuit breaker
        if self.config.adaptive.enabled {
            if let Some(reason) = self.check_drawdown_breaker(ctx, &signal.action) {
                return RiskVerdict::Rejected(reason);
            }
        }

        // 1. Confidence gate
        if signal.confidence < self.config.min_confidence_override {
            return RiskVerdict::Rejected(format!(
                "confidence {:.2} < risk floor {:.2}",
                signal.confidence, self.config.min_confidence_override
            ));
        }

        // 1.5. Per-asset-class position size limits
        if signal.action == SignalAction::Buy {
            for (chain, limits) in &self.config.asset_class_limits {
                if Self::signal_matches_asset_class(&signal, chain) {
                    if signal.amount_sol > limits.max_position_size {
                        return RiskVerdict::Rejected(format!(
                            "position size {:.2} exceeds {} limit {:.2}",
                            signal.amount_sol, chain, limits.max_position_size
                        ));
                    }

                    let positions = self.positions.get_all_positions(500).await;
                    let chain_open = positions
                        .iter()
                        .filter(|p| {
                            p.status == shared_types::types::PositionStatus::Open
                                && Self::position_matches_asset_class(p, chain)
                        })
                        .count();
                    if chain_open >= limits.max_open_positions {
                        return RiskVerdict::Rejected(format!(
                            "max {} open positions reached ({}/{})",
                            chain, chain_open, limits.max_open_positions
                        ));
                    }

                    let chain_deployed: f64 = positions
                        .iter()
                        .filter(|p| {
                            p.status == shared_types::types::PositionStatus::Open
                                && Self::position_matches_asset_class(p, chain)
                        })
                        .map(|p| p.amount_sol)
                        .sum();
                    let total_deployed = self.positions.total_deployed().await;
                    if total_deployed > 0.0 {
                        let exposure_pct =
                            (chain_deployed + signal.amount_sol) / total_deployed * 100.0;
                        if exposure_pct > limits.max_exposure_pct {
                            return RiskVerdict::Rejected(format!(
                                "{} exposure {:.1}% exceeds limit {:.1}%",
                                chain, exposure_pct, limits.max_exposure_pct
                            ));
                        }
                    }

                    break;
                }
            }
        }

        // 2. Buy-specific checks
        if signal.action == SignalAction::Buy {
            let open_count = self.positions.open_count().await;
            if open_count >= self.config.max_open_positions {
                return RiskVerdict::Rejected(format!(
                    "max open positions reached ({}/{})",
                    open_count, self.config.max_open_positions
                ));
            }

            let token_exposure = self.positions.exposure_for(&signal.token_mint).await;
            let max_token = self.config.max_position_size * self.config.max_exposure_per_token_pct;
            if token_exposure + signal.amount_sol > max_token {
                return RiskVerdict::Rejected(format!(
                    "token exposure {:.2}+{:.2} > max {:.2} {}",
                    token_exposure, signal.amount_sol, max_token, self.config.denomination
                ));
            }

            let total_deployed = self.positions.total_deployed().await;
            let capital_limit =
                self.config.max_position_size * (self.config.max_open_positions as f64);
            if total_deployed + signal.amount_sol > capital_limit {
                return RiskVerdict::Rejected(format!(
                    "total deployed {:.2}+{:.2} > capital limit {:.2} {}",
                    total_deployed, signal.amount_sol, capital_limit, self.config.denomination
                ));
            }

            if signal.amount_sol > self.config.max_position_size {
                warn!(
                    "Signal size {:.2} capped to max {:.2} {}",
                    signal.amount_sol, self.config.max_position_size, self.config.denomination
                );
            }
        }

        // 3. Global rate limit (regime-adaptive)
        {
            let adjusted_limit = if self.config.adaptive.enabled {
                self.adjusted_max_trades_per_hour(ctx)
            } else {
                self.config.max_trades_per_hour
            };

            let regime_debug = format!("{:?}", ctx.regime);
            if let Err(reason) = self
                .rate_limiter
                .check_global(adjusted_limit, &regime_debug)
                .await
            {
                return RiskVerdict::Rejected(reason);
            }
        }

        // 4. Per-token cooldown
        if let Err(reason) = self.rate_limiter.check_per_token(&signal.token_mint) {
            return RiskVerdict::Rejected(reason);
        }

        // 5. Compute adaptive parameters
        let base_sl = token_profile
            .map(|p| p.stop_loss_pct)
            .unwrap_or(self.config.stop_loss_pct);
        let base_tp = token_profile
            .map(|p| p.take_profit_pct)
            .unwrap_or(self.config.take_profit_pct);
        let max_pos = token_profile
            .map(|p| p.max_position)
            .unwrap_or(self.config.max_position_size);

        let (adj_sl, adj_tp, adj_size) = if self.config.adaptive.enabled {
            let sl = self.adjusted_stop_loss(base_sl, ctx);
            let tp = self.adjusted_take_profit(base_tp, ctx);
            let sz = self.adjusted_position_size_with_cap(&signal, ctx, max_pos);
            info!(
                "ADAPTIVE: regime={:?} SL={:.1}%->{:.1}% TP={:.0}%->{:.0}% size={:.2}->{:.2} {}",
                ctx.regime,
                self.config.stop_loss_pct * 100.0,
                sl * 100.0,
                self.config.take_profit_pct * 100.0,
                tp * 100.0,
                signal.amount_sol,
                sz,
                self.config.denomination
            );
            (sl, tp, sz)
        } else {
            (base_sl, base_tp, signal.amount_sol.min(max_pos))
        };

        // 6. All checks passed
        info!(
            "RISK OK: {:?} {} conf={:.2} size={:.2} {} (adj={:.2})",
            signal.action,
            &signal.token_mint[..signal.token_mint.len().min(8)],
            signal.confidence,
            signal.amount_sol,
            self.config.denomination,
            adj_size,
        );

        let mut signal = signal;
        signal.amount_sol = adj_size;

        if self.config.auto_execute {
            RiskVerdict::AutoExecute(signal)
        } else {
            let checked = RiskCheckedSignal {
                signal,
                status: SignalStatus::PendingApproval,
                reject_reason: None,
                checked_at: now,
                expires_at: now + self.config.approval_ttl_secs,
                adjusted_stop_loss: adj_sl,
                adjusted_take_profit: adj_tp,
                adjusted_amount: adj_size,
                regime_at_signal: ctx.regime,
                drawdown_at_signal: ctx.portfolio_drawdown,
            };
            RiskVerdict::QueueForApproval(checked)
        }
    }

    /// Check if a trading signal belongs to a given asset class/chain.
    fn signal_matches_asset_class(signal: &TradingSignal, chain: &str) -> bool {
        if let Some(ref c) = signal.chain {
            return c.eq_ignore_ascii_case(chain);
        }

        match chain {
            "polygon" => signal.token_mint.starts_with("0x"),
            "solana" => !signal.token_mint.starts_with("0x"),
            _ => false,
        }
    }

    fn position_matches_asset_class(position: &shared_types::types::Position, chain: &str) -> bool {
        match chain {
            "polygon" => position.token_mint.starts_with("0x"),
            "solana" => !position.token_mint.starts_with("0x"),
            _ => false,
        }
    }

    pub async fn expire_old_signals(queue: &tokio::sync::RwLock<Vec<RiskCheckedSignal>>) {
        let mut q = queue.write().await;
        let now = chrono::Utc::now().timestamp();
        for item in q.iter_mut() {
            if item.status == SignalStatus::PendingApproval && now > item.expires_at {
                item.status = SignalStatus::Expired;
                debug!(
                    "Signal {} expired",
                    &item.signal.signal_id[..item.signal.signal_id.len().min(8)]
                );
            }
        }
    }

    pub fn config(&self) -> &RiskManagerConfig {
        &self.config
    }
}

pub(crate) fn current_hour_ts() -> i64 {
    let now = chrono::Utc::now().timestamp();
    now - (now % 3600)
}

// ══════════════════════════════════════════════════════════════════
//  Tests
// ══════════════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circuit_breaker::FactorCircuitBreaker;
    use crate::config::AdaptiveRiskConfig;
    use crate::types::MarketRegime;

    fn default_risk_config() -> RiskManagerConfig {
        RiskManagerConfig {
            max_open_positions: 3,
            max_position_size: 5.0,
            denomination: "SOL".to_string(),
            max_exposure_per_token_pct: 0.25,
            max_trades_per_hour: 20,
            min_confidence_override: 0.5,
            auto_execute: false,
            approval_ttl_secs: 300,
            stop_loss_pct: -0.15,
            take_profit_pct: 0.50,
            slippage_tolerance_pct: 1.0,
            adaptive: AdaptiveRiskConfig::default(),
            asset_class_limits: std::collections::HashMap::new(),
        }
    }

    fn make_signal(
        action: SignalAction,
        confidence: f64,
        amount_sol: f64,
        token_mint: &str,
    ) -> TradingSignal {
        TradingSignal {
            signal_id: uuid::Uuid::new_v4().to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            action,
            token_mint: token_mint.to_string(),
            token_symbol: Some("TEST".to_string()),
            amount_sol,
            confidence,
            urgency: 0.5,
            source_wallet: "Wallet111111111111111111111111111111111111111".to_string(),
            price_at_signal: 0.001,
            metadata: shared_types::types::SignalMetadata {
                dex_used: "Jupiter".to_string(),
                liquidity_usd: 50_000.0,
                holder_count: Some(500),
                safety_score: 0.85,
                trend_direction: shared_types::types::TrendDirection::WeakUp,
                volatility: 0.001,
            },
            chain: None,
        }
    }

    fn make_manager(config: RiskManagerConfig) -> RiskManager {
        let positions = Arc::new(PositionStore::new(
            config.stop_loss_pct,
            config.take_profit_pct,
        ));
        RiskManager::new(config, positions)
    }

    #[tokio::test]
    async fn test_confidence_gate() {
        let mgr = make_manager(default_risk_config());

        // Low confidence rejected
        let low = make_signal(
            SignalAction::Buy,
            0.3,
            1.0,
            "Token1111111111111111111111111111",
        );
        match mgr.evaluate(low, &MarketContext::default()).await {
            RiskVerdict::Rejected(reason) => assert!(reason.contains("confidence")),
            other => panic!("expected Rejected, got {:?}", other),
        }

        // Good confidence approved
        let good = make_signal(
            SignalAction::Buy,
            0.8,
            1.0,
            "Token2222222222222222222222222222",
        );
        match mgr.evaluate(good, &MarketContext::default()).await {
            RiskVerdict::QueueForApproval(checked) => {
                assert_eq!(checked.status, SignalStatus::PendingApproval);
                assert!(checked.reject_reason.is_none());
            }
            other => panic!("expected QueueForApproval, got {:?}", other),
        }
    }

    #[tokio::test]
    async fn test_auto_execute_when_enabled() {
        let mut config = default_risk_config();
        config.auto_execute = true;
        let mgr = make_manager(config);
        let signal = make_signal(
            SignalAction::Buy,
            0.8,
            1.0,
            "Token3333333333333333333333333333",
        );
        match mgr.evaluate(signal, &MarketContext::default()).await {
            RiskVerdict::AutoExecute(sig) => assert_eq!(sig.confidence, 0.8),
            other => panic!("expected AutoExecute, got {:?}", other),
        }
    }

    #[tokio::test]
    async fn test_reject_max_positions() {
        let config = default_risk_config();
        let positions = Arc::new(PositionStore::new(
            config.stop_loss_pct,
            config.take_profit_pct,
        ));

        for i in 0..3 {
            let sig = make_signal(
                SignalAction::Buy,
                0.8,
                1.0,
                &format!("TokenPos{}000000000000000000000000000", i),
            );
            positions.open_position(&sig).await;
        }

        let mgr = RiskManager::new(config, positions);
        let signal = make_signal(
            SignalAction::Buy,
            0.8,
            1.0,
            "Token4444444444444444444444444444",
        );
        match mgr.evaluate(signal, &MarketContext::default()).await {
            RiskVerdict::Rejected(reason) => assert!(reason.contains("max open positions")),
            other => panic!("expected Rejected, got {:?}", other),
        }
    }

    #[tokio::test]
    async fn test_sell_skips_position_checks() {
        let config = default_risk_config();
        let positions = Arc::new(PositionStore::new(
            config.stop_loss_pct,
            config.take_profit_pct,
        ));
        for i in 0..3 {
            let sig = make_signal(
                SignalAction::Buy,
                0.8,
                1.0,
                &format!("TokenSell{}00000000000000000000000000", i),
            );
            positions.open_position(&sig).await;
        }
        let mgr = RiskManager::new(config, positions);

        let signal = make_signal(
            SignalAction::Sell,
            0.8,
            1.0,
            "TokenSell00000000000000000000000000",
        );
        match mgr.evaluate(signal, &MarketContext::default()).await {
            RiskVerdict::QueueForApproval(_) => {}
            other => panic!("expected QueueForApproval for sell, got {:?}", other),
        }
    }

    #[tokio::test]
    async fn test_global_rate_limit() {
        let mut config = default_risk_config();
        config.max_trades_per_hour = 2;
        let mgr = make_manager(config);

        for i in 0..2 {
            let signal = make_signal(
                SignalAction::Buy,
                0.8,
                0.5,
                &format!("TokenRate{}0000000000000000000000000", i),
            );
            match mgr.evaluate(signal, &MarketContext::default()).await {
                RiskVerdict::QueueForApproval(_) => {}
                other => panic!("signal {} should pass, got {:?}", i, other),
            }
        }

        let signal = make_signal(
            SignalAction::Buy,
            0.8,
            0.5,
            "TokenRate30000000000000000000000000",
        );
        match mgr.evaluate(signal, &MarketContext::default()).await {
            RiskVerdict::Rejected(reason) => assert!(reason.contains("rate limit")),
            other => panic!("expected rate limit reject, got {:?}", other),
        }
    }

    #[tokio::test]
    async fn test_expire_old_signals() {
        let queue = tokio::sync::RwLock::new(vec![
            RiskCheckedSignal {
                signal: make_signal(
                    SignalAction::Buy,
                    0.8,
                    1.0,
                    "Tok1111111111111111111111111111111",
                ),
                status: SignalStatus::PendingApproval,
                reject_reason: None,
                checked_at: chrono::Utc::now().timestamp() - 600,
                expires_at: chrono::Utc::now().timestamp() - 1,
                adjusted_stop_loss: -0.15,
                adjusted_take_profit: 0.50,
                adjusted_amount: 1.0,
                regime_at_signal: MarketRegime::Unknown,
                drawdown_at_signal: 0.0,
            },
            RiskCheckedSignal {
                signal: make_signal(
                    SignalAction::Buy,
                    0.8,
                    1.0,
                    "Tok2222222222222222222222222222222",
                ),
                status: SignalStatus::PendingApproval,
                reject_reason: None,
                checked_at: chrono::Utc::now().timestamp(),
                expires_at: chrono::Utc::now().timestamp() + 300,
                adjusted_stop_loss: -0.15,
                adjusted_take_profit: 0.50,
                adjusted_amount: 1.0,
                regime_at_signal: MarketRegime::Unknown,
                drawdown_at_signal: 0.0,
            },
        ]);

        RiskManager::expire_old_signals(&queue).await;

        let q = queue.read().await;
        assert_eq!(q[0].status, SignalStatus::Expired);
        assert_eq!(q[1].status, SignalStatus::PendingApproval);
    }

    // ── Adaptive risk tests ────────────────────────────

    #[tokio::test]
    async fn test_adaptive_stop_loss_volatile() {
        let mut cfg = default_risk_config();
        cfg.adaptive.enabled = true;
        let mgr = make_manager(cfg);

        let ctx = MarketContext {
            regime: MarketRegime::Volatile,
            volatility: 0.06,
            ..Default::default()
        };
        let sl = mgr.adjusted_stop_loss(-0.15, &ctx);
        assert!(
            (sl - (-0.50)).abs() < 1e-6,
            "SL should clamp to -50%, got {}",
            sl
        );
    }

    #[tokio::test]
    async fn test_adaptive_take_profit_trending() {
        let mut cfg = default_risk_config();
        cfg.adaptive.enabled = true;
        let mgr = make_manager(cfg);

        let ctx = MarketContext {
            regime: MarketRegime::Trending,
            trend_score: 0.8,
            ..Default::default()
        };
        let tp = mgr.adjusted_take_profit(0.50, &ctx);
        assert!((tp - 1.0).abs() < 1e-6, "TP should be 100%, got {}", tp);
    }

    #[tokio::test]
    async fn test_drawdown_critical_blocks_buys_allows_sells() {
        let mut cfg = default_risk_config();
        cfg.adaptive.enabled = true;
        let mgr = make_manager(cfg);

        let ctx = MarketContext {
            portfolio_drawdown: -0.30,
            ..Default::default()
        };

        let buy = make_signal(
            SignalAction::Buy,
            0.9,
            1.0,
            "TokenDD222222222222222222222222",
        );
        match mgr.evaluate(buy, &ctx).await {
            RiskVerdict::Rejected(reason) => assert!(reason.contains("no new buys")),
            other => panic!(
                "expected critical drawdown rejection for buy, got {:?}",
                other
            ),
        }

        let sell = make_signal(
            SignalAction::Sell,
            0.9,
            1.0,
            "TokenDD333333333333333333333333",
        );
        match mgr.evaluate(sell, &ctx).await {
            RiskVerdict::QueueForApproval(_) => {}
            other => panic!(
                "expected sell to pass during critical drawdown, got {:?}",
                other
            ),
        }
    }

    #[tokio::test]
    async fn test_adaptive_position_sizing() {
        let mut cfg = default_risk_config();
        cfg.adaptive.enabled = true;
        let mgr = make_manager(cfg);

        let ctx = MarketContext {
            regime: MarketRegime::Volatile,
            portfolio_heat: 0.5,
            portfolio_drawdown: 0.0,
            ..Default::default()
        };

        let signal = make_signal(
            SignalAction::Buy,
            0.8,
            2.0,
            "TokenSz111111111111111111111111",
        );
        let size = mgr.adjusted_position_size_with_cap(&signal, &ctx, 5.0);
        assert!((size - 0.40).abs() < 1e-6, "expected 0.40, got {}", size);
    }

    #[tokio::test]
    async fn test_adaptive_rate_limit_volatile() {
        let mut cfg = default_risk_config();
        cfg.adaptive.enabled = true;
        cfg.max_trades_per_hour = 4;
        let mgr = make_manager(cfg);

        let ctx = MarketContext {
            regime: MarketRegime::Volatile,
            ..Default::default()
        };

        for i in 0..2 {
            let signal = make_signal(
                SignalAction::Buy,
                0.8,
                0.5,
                &format!("TokenVR{}000000000000000000000000000", i),
            );
            match mgr.evaluate(signal, &ctx).await {
                RiskVerdict::QueueForApproval(_) => {}
                other => panic!("signal {} should pass, got {:?}", i, other),
            }
        }

        let signal = make_signal(
            SignalAction::Buy,
            0.8,
            0.5,
            "TokenVR20000000000000000000000000",
        );
        match mgr.evaluate(signal, &ctx).await {
            RiskVerdict::Rejected(reason) => assert!(reason.contains("rate limit")),
            other => panic!("expected volatile rate limit reject, got {:?}", other),
        }
    }

    #[tokio::test]
    async fn test_circuit_breaker_hysteresis() {
        let mut cfg = default_risk_config();
        cfg.adaptive.enabled = true;
        cfg.adaptive.drawdown_halt_pct = -0.35;
        cfg.adaptive.drawdown_restart_pct = -0.25;
        let mgr = make_manager(cfg);

        // 1. Trip the breaker at -40%
        let ctx_halt = MarketContext {
            portfolio_drawdown: -0.40,
            ..Default::default()
        };
        let signal = make_signal(
            SignalAction::Buy,
            0.9,
            1.0,
            "TokenHyst1111111111111111111111",
        );
        match mgr.evaluate(signal, &ctx_halt).await {
            RiskVerdict::Rejected(reason) => assert!(reason.contains("CIRCUIT BREAKER")),
            other => panic!("expected halt, got {:?}", other),
        }

        // 2. Drawdown improves to -30% but still below restart (-25%)
        let ctx_partial = MarketContext {
            portfolio_drawdown: -0.30,
            ..Default::default()
        };
        let signal = make_signal(
            SignalAction::Buy,
            0.9,
            1.0,
            "TokenHyst2222222222222222222222",
        );
        match mgr.evaluate(signal, &ctx_partial).await {
            RiskVerdict::Rejected(reason) => assert!(reason.contains("waiting for recovery")),
            other => panic!("expected hysteresis block, got {:?}", other),
        }

        // 3. Drawdown recovers above restart threshold (-20% > -25%)
        let ctx_recovered = MarketContext {
            portfolio_drawdown: -0.20,
            ..Default::default()
        };
        let signal = make_signal(
            SignalAction::Buy,
            0.9,
            1.0,
            "TokenHyst3333333333333333333333",
        );
        match mgr.evaluate(signal, &ctx_recovered).await {
            RiskVerdict::QueueForApproval(_) => {}
            other => panic!("expected approval after recovery, got {:?}", other),
        }
    }

    // ── Asset class limit tests ─────────────────────────

    #[tokio::test]
    async fn test_asset_class_limit_rejects_oversized() {
        let mut config = default_risk_config();
        config.asset_class_limits.insert(
            "polygon".to_string(),
            crate::config::AssetClassLimit {
                max_position_size: 50.0,
                max_open_positions: 3,
                max_exposure_pct: 20.0,
            },
        );
        let mgr = make_manager(config);

        let mut signal = make_signal(
            SignalAction::Buy,
            0.8,
            100.0,
            "0xTokenABCDEF1234567890ABCDEF1234",
        );
        signal.metadata.dex_used = "Quickswap".to_string();

        match mgr.evaluate(signal, &MarketContext::default()).await {
            RiskVerdict::Rejected(reason) => {
                assert!(reason.contains("polygon limit"), "got: {}", reason)
            }
            other => panic!("expected asset class rejection, got {:?}", other),
        }
    }

    #[tokio::test]
    async fn test_asset_class_limit_allows_within_limit() {
        let mut config = default_risk_config();
        config.max_position_size = 100.0;
        config.asset_class_limits.insert(
            "polygon".to_string(),
            crate::config::AssetClassLimit {
                max_position_size: 50.0,
                max_open_positions: 3,
                max_exposure_pct: 20.0,
            },
        );
        let mgr = make_manager(config);

        let mut signal = make_signal(
            SignalAction::Buy,
            0.8,
            25.0,
            "0xTokenABCDEF1234567890ABCDEF1234",
        );
        signal.metadata.dex_used = "Quickswap".to_string();

        match mgr.evaluate(signal, &MarketContext::default()).await {
            RiskVerdict::QueueForApproval(_) => {}
            other => panic!("expected approval, got {:?}", other),
        }
    }

    #[tokio::test]
    async fn test_asset_class_limit_ignores_non_matching() {
        let mut config = default_risk_config();
        config.max_position_size = 100.0;
        config.asset_class_limits.insert(
            "polygon".to_string(),
            crate::config::AssetClassLimit {
                max_position_size: 10.0,
                max_open_positions: 1,
                max_exposure_pct: 5.0,
            },
        );
        let mgr = make_manager(config);

        // Regular Solana signal — should not be affected by polygon limits
        let signal = make_signal(
            SignalAction::Buy,
            0.8,
            4.0,
            "Token5555555555555555555555555555",
        );

        match mgr.evaluate(signal, &MarketContext::default()).await {
            RiskVerdict::QueueForApproval(_) => {}
            other => panic!("expected approval for non-polygon signal, got {:?}", other),
        }
    }

    // ── Factor circuit breaker tests ─────────────────────

    #[test]
    fn test_factor_circuit_breaker_lifecycle() {
        let cb = FactorCircuitBreaker::new(3);

        // Not tripped initially
        assert!(!cb.is_tripped("momentum"));

        // Consecutive losses trip the breaker
        cb.record_outcome("momentum", false);
        cb.record_outcome("momentum", false);
        assert!(!cb.is_tripped("momentum"));
        let tripped = cb.record_outcome("momentum", false);
        assert!(tripped);
        assert!(cb.is_tripped("momentum"));

        // A win resets the counter
        let cb2 = FactorCircuitBreaker::new(3);
        cb2.record_outcome("mean-revert", false);
        cb2.record_outcome("mean-revert", false);
        cb2.record_outcome("mean-revert", true);
        assert!(!cb2.is_tripped("mean-revert"));
        assert_eq!(cb2.consecutive_losses("mean-revert"), 0);

        // Factors are independent
        let cb3 = FactorCircuitBreaker::new(2);
        cb3.record_outcome("alpha", false);
        cb3.record_outcome("alpha", false);
        assert!(cb3.is_tripped("alpha"));
        assert!(!cb3.is_tripped("beta"));
    }
}
