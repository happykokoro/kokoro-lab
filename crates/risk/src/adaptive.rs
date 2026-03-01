use tracing::info;

use crate::types::{MarketContext, MarketRegime};
use shared_types::types::{SignalAction, TradingSignal};

use super::risk_manager::RiskManager;

impl RiskManager {
    pub(crate) fn adjusted_stop_loss(&self, base_sl: f64, ctx: &MarketContext) -> f64 {
        let volatility_multiplier = match ctx.regime {
            MarketRegime::Volatile => 2.0,
            MarketRegime::Trending => 1.2,
            MarketRegime::Ranging => 0.8,
            MarketRegime::Unknown => 1.0,
        };

        let baseline = self.config.adaptive.baseline_volatility;
        let vol_ratio = if baseline > 0.0 {
            (ctx.volatility / baseline).clamp(0.5, 3.0)
        } else {
            1.0
        };

        let adjusted = base_sl * volatility_multiplier * vol_ratio;
        adjusted.clamp(
            self.config.adaptive.min_stop_loss_pct,
            self.config.adaptive.max_stop_loss_pct,
        )
    }

    pub(crate) fn adjusted_take_profit(&self, base_tp: f64, ctx: &MarketContext) -> f64 {
        let regime_multiplier = match ctx.regime {
            MarketRegime::Trending => {
                if ctx.trend_score.abs() > 0.6 {
                    2.0
                } else {
                    1.5
                }
            }
            MarketRegime::Ranging => 0.5,
            MarketRegime::Volatile => 0.7,
            MarketRegime::Unknown => 1.0,
        };

        let adjusted = base_tp * regime_multiplier;
        adjusted.clamp(
            self.config.adaptive.min_take_profit_pct,
            self.config.adaptive.max_take_profit_pct,
        )
    }

    pub(crate) fn adjusted_position_size_with_cap(
        &self,
        signal: &TradingSignal,
        ctx: &MarketContext,
        max_position: f64,
    ) -> f64 {
        let base_size = signal.amount_sol.min(max_position);
        let confidence_factor = signal.confidence;
        let heat_factor = (1.0 - ctx.portfolio_heat).clamp(0.1, 1.0);

        let regime_factor = match ctx.regime {
            MarketRegime::Volatile => 0.5,
            MarketRegime::Trending => 1.0,
            MarketRegime::Ranging => 0.7,
            MarketRegime::Unknown => 0.8,
        };

        let drawdown_factor = if ctx.portfolio_drawdown <= self.config.adaptive.drawdown_warning_pct
        {
            0.5
        } else {
            1.0
        };

        let adjusted =
            base_size * confidence_factor * heat_factor * regime_factor * drawdown_factor;
        adjusted.max(0.01)
    }

    pub(crate) fn adjusted_max_trades_per_hour(&self, ctx: &MarketContext) -> u32 {
        let base = self.config.max_trades_per_hour;
        match ctx.regime {
            MarketRegime::Volatile => base / 2,
            MarketRegime::Trending => base * 3 / 2,
            MarketRegime::Ranging => base * 3 / 4,
            MarketRegime::Unknown => base,
        }
    }

    pub(crate) fn check_drawdown_breaker(
        &self,
        ctx: &MarketContext,
        action: &SignalAction,
    ) -> Option<String> {
        let was_tripped = self
            .circuit_breaker_tripped
            .load(std::sync::atomic::Ordering::Relaxed);

        if ctx.portfolio_drawdown <= self.config.adaptive.drawdown_halt_pct {
            self.circuit_breaker_tripped
                .store(true, std::sync::atomic::Ordering::Relaxed);
            return Some(format!(
                "CIRCUIT BREAKER: portfolio drawdown {:.1}% exceeds halt threshold {:.1}%",
                ctx.portfolio_drawdown * 100.0,
                self.config.adaptive.drawdown_halt_pct * 100.0
            ));
        }

        if was_tripped {
            if ctx.portfolio_drawdown > self.config.adaptive.drawdown_restart_pct {
                self.circuit_breaker_tripped
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                info!(
                    "CIRCUIT BREAKER RESET: drawdown recovered to {:.1}% (restart threshold {:.1}%)",
                    ctx.portfolio_drawdown * 100.0,
                    self.config.adaptive.drawdown_restart_pct * 100.0
                );
            } else {
                return Some(format!(
                    "CIRCUIT BREAKER: halted, waiting for recovery to {:.1}% (current {:.1}%)",
                    self.config.adaptive.drawdown_restart_pct * 100.0,
                    ctx.portfolio_drawdown * 100.0
                ));
            }
        }

        if ctx.portfolio_drawdown <= self.config.adaptive.drawdown_critical_pct
            && *action == SignalAction::Buy
        {
            return Some(format!(
                "CIRCUIT BREAKER: no new buys during critical drawdown {:.1}%",
                ctx.portfolio_drawdown * 100.0
            ));
        }

        None
    }
}
