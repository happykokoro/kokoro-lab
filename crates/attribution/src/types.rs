use factor_core::Direction;
use prediction::SignalTier;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BucketedAccuracy {
    pub total: u64,
    pub correct_direction: u64,
    pub within_bounds: u64,
    pub cumulative_abs_error: f64,
    pub cumulative_sq_error: f64,
}

impl BucketedAccuracy {
    pub fn direction_accuracy(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.correct_direction as f64 / self.total as f64
        }
    }

    pub fn mae(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.cumulative_abs_error / self.total as f64
        }
    }

    pub fn rmse(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            (self.cumulative_sq_error / self.total as f64).sqrt()
        }
    }

    pub fn calibration(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.within_bounds as f64 / self.total as f64
        }
    }

    pub(crate) fn record(
        &mut self,
        direction_correct: bool,
        within_bounds: bool,
        price_error: f64,
    ) {
        self.total += 1;
        if direction_correct {
            self.correct_direction += 1;
        }
        if within_bounds {
            self.within_bounds += 1;
        }
        self.cumulative_abs_error += price_error.abs();
        self.cumulative_sq_error += price_error * price_error;
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProfitabilityBucket {
    pub total: u64,
    pub wins: u64,
    pub total_pnl_bps: f64,
    pub total_pnl_after_costs_bps: f64,
    pub total_abs_pnl_bps: f64,
    pub max_win_bps: f64,
    pub max_loss_bps: f64,
    pub sum_sq_pnl: f64,
}

impl ProfitabilityBucket {
    pub fn expected_value_bps(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.total_pnl_after_costs_bps / self.total as f64
        }
    }

    pub fn win_rate(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.wins as f64 / self.total as f64
        }
    }

    pub fn sharpe(&self) -> f64 {
        if self.total < 2 {
            return 0.0;
        }
        let mean = self.total_pnl_bps / self.total as f64;
        let variance = self.sum_sq_pnl / self.total as f64 - mean * mean;
        if variance <= 0.0 {
            return 0.0;
        }
        mean / variance.sqrt()
    }

    pub fn avg_win_bps(&self) -> f64 {
        if self.wins == 0 {
            return 0.0;
        }
        // Approximate: total positive pnl / wins
        // We track total and losses, so positive sum = total_pnl + sum_of_losses
        // Simpler: use max_win as proxy when exact tracking isn't available
        self.max_win_bps
    }

    pub fn avg_loss_bps(&self) -> f64 {
        self.max_loss_bps
    }

    pub fn profit_factor(&self) -> f64 {
        let losses = self.total - self.wins;
        if losses == 0 {
            return f64::INFINITY;
        }
        if self.wins == 0 {
            return 0.0;
        }
        // Approximate from total_pnl and abs_pnl:
        // total_positive = (total_pnl + total_abs_pnl) / 2
        // total_negative = (total_abs_pnl - total_pnl) / 2
        let total_positive = (self.total_pnl_bps + self.total_abs_pnl_bps) / 2.0;
        let total_negative = (self.total_abs_pnl_bps - self.total_pnl_bps) / 2.0;
        if total_negative <= 0.0 {
            return f64::INFINITY;
        }
        total_positive / total_negative
    }

    pub(crate) fn record_pnl(&mut self, signed_pnl_bps: f64, pnl_after_costs_bps: f64) {
        self.total += 1;
        if pnl_after_costs_bps > 0.0 {
            self.wins += 1;
        }
        self.total_pnl_bps += signed_pnl_bps;
        self.total_pnl_after_costs_bps += pnl_after_costs_bps;
        self.total_abs_pnl_bps += signed_pnl_bps.abs();
        if signed_pnl_bps > self.max_win_bps {
            self.max_win_bps = signed_pnl_bps;
        }
        if signed_pnl_bps < self.max_loss_bps {
            self.max_loss_bps = signed_pnl_bps;
        }
        self.sum_sq_pnl += signed_pnl_bps * signed_pnl_bps;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorScorecard {
    pub factor_name: String,
    pub total_signals: u64,
    pub signals_acted_on: u64,
    pub winning_trades: u64,
    pub losing_trades: u64,
    pub total_pnl_sol: f64,
    pub max_consecutive_wins: u32,
    pub max_consecutive_losses: u32,
    pub current_consecutive_losses: u32,
    pub best_trade_pnl: f64,
    pub worst_trade_pnl: f64,
    pub avg_confidence: f64,
    pub(crate) confidence_sum: f64,
    pub last_updated: i64,
    // Prediction accuracy metrics (D1)
    // price_error values are relative (|predicted - actual| / actual),
    // so mae() and rmse() produce relative error metrics in the 0.0-1.0 range.
    #[serde(default)]
    pub predictions_made: u64,
    #[serde(default)]
    pub predictions_correct_direction: u64,
    #[serde(default)]
    pub predictions_within_bounds: u64,
    #[serde(default)]
    pub cumulative_price_error: f64,
    #[serde(default)]
    pub cumulative_squared_error: f64,
    #[serde(default)]
    pub horizon_buckets: HashMap<String, BucketedAccuracy>,
    #[serde(default)]
    pub density_buckets: HashMap<String, BucketedAccuracy>,
    #[serde(default)]
    pub regime_buckets: HashMap<String, BucketedAccuracy>,
    #[serde(default)]
    pub horizon_regime_buckets: HashMap<String, BucketedAccuracy>,
    #[serde(default)]
    pub convergence_event_count: Option<u64>,
    // Signal quality profitability buckets
    #[serde(default)]
    pub signal_tier_buckets: HashMap<String, ProfitabilityBucket>,
    #[serde(default)]
    pub tier_horizon_buckets: HashMap<String, ProfitabilityBucket>,
}

impl FactorScorecard {
    pub fn new(factor_name: &str) -> Self {
        Self {
            factor_name: factor_name.to_string(),
            total_signals: 0,
            signals_acted_on: 0,
            winning_trades: 0,
            losing_trades: 0,
            total_pnl_sol: 0.0,
            max_consecutive_wins: 0,
            max_consecutive_losses: 0,
            current_consecutive_losses: 0,
            best_trade_pnl: 0.0,
            worst_trade_pnl: 0.0,
            avg_confidence: 0.0,
            confidence_sum: 0.0,
            last_updated: 0,
            predictions_made: 0,
            predictions_correct_direction: 0,
            predictions_within_bounds: 0,
            cumulative_price_error: 0.0,
            cumulative_squared_error: 0.0,
            horizon_buckets: HashMap::new(),
            density_buckets: HashMap::new(),
            regime_buckets: HashMap::new(),
            horizon_regime_buckets: HashMap::new(),
            convergence_event_count: None,
            signal_tier_buckets: HashMap::new(),
            tier_horizon_buckets: HashMap::new(),
        }
    }

    pub fn win_rate(&self) -> f64 {
        let total = self.winning_trades + self.losing_trades;
        if total == 0 {
            return 0.0;
        }
        self.winning_trades as f64 / total as f64
    }

    pub fn directional_accuracy(&self) -> f64 {
        if self.predictions_made == 0 {
            return 0.0;
        }
        self.predictions_correct_direction as f64 / self.predictions_made as f64
    }

    /// Mean absolute error (relative). Values in 0.0-1.0 range.
    pub fn mae(&self) -> f64 {
        if self.predictions_made == 0 {
            return 0.0;
        }
        self.cumulative_price_error / self.predictions_made as f64
    }

    /// Root mean squared error (relative). Values in 0.0-1.0 range.
    pub fn rmse(&self) -> f64 {
        if self.predictions_made == 0 {
            return 0.0;
        }
        (self.cumulative_squared_error / self.predictions_made as f64).sqrt()
    }

    pub fn calibration(&self) -> f64 {
        if self.predictions_made == 0 {
            return 0.0;
        }
        self.predictions_within_bounds as f64 / self.predictions_made as f64
    }

    pub fn sharpe_estimate(&self) -> f64 {
        let total = self.winning_trades + self.losing_trades;
        if total < 2 {
            return 0.0;
        }
        let avg = self.total_pnl_sol / total as f64;
        // Rough estimate: assume equal trade sizes
        let variance = if self.winning_trades > 0 && self.losing_trades > 0 {
            let avg_win = self.best_trade_pnl.abs();
            let avg_loss = self.worst_trade_pnl.abs();
            let p = self.win_rate();
            p * (avg_win - avg).powi(2) + (1.0 - p) * (avg_loss + avg).powi(2)
        } else {
            1.0
        };
        if variance <= 0.0 {
            return 0.0;
        }
        avg / variance.sqrt()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeAttribution {
    pub factor_name: String,
    pub token_mint: String,
    pub direction: Direction,
    pub pnl_sol: f64,
    pub confidence_at_signal: f64,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PredictionAttribution {
    pub factor_name: String,
    pub direction_correct: bool,
    pub within_bounds: bool,
    pub price_error: f64,
    #[serde(default)]
    pub event_density: Option<String>,
    #[serde(default)]
    pub horizon_label: Option<String>,
    #[serde(default)]
    pub regime_label: Option<String>,
    // Signal quality & P&L fields
    #[serde(default)]
    pub signal_tier: Option<SignalTier>,
    #[serde(default)]
    pub signed_pnl_bps: f64,
    #[serde(default)]
    pub pnl_after_costs_bps: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeightRecommendation {
    pub factor_name: String,
    pub current_action: String,
    pub reason: String,
}
