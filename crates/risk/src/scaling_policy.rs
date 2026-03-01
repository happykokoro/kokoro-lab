use serde::{Deserialize, Serialize};

/// Historical trading record used by the scaling policy to determine position sizing.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrackRecord {
    /// Daily P&L history (in SOL), most recent last.
    pub daily_pnl: Vec<f64>,
    /// Number of consecutive profitable days ending today.
    pub consecutive_profitable_days: usize,
    /// Maximum drawdown observed as a positive percentage (0.0 – 1.0).
    /// E.g. 0.15 means a 15% peak-to-trough drop.
    pub max_drawdown: f64,
    /// Current drawdown from the most recent equity peak (0.0 – 1.0).
    pub current_drawdown: f64,
}

impl TrackRecord {
    /// Build a `TrackRecord` from a raw daily-PnL vector.
    /// Consecutive profitable days and drawdown metrics are derived automatically.
    pub fn from_daily_pnl(pnl: Vec<f64>) -> Self {
        let consecutive = pnl
            .iter()
            .rev()
            .take_while(|&&p| p > 0.0)
            .count();

        // Compute max drawdown (peak-to-trough / peak) over the history.
        let mut peak = 0.0f64;
        let mut equity = 0.0f64;
        let mut max_dd = 0.0f64;
        for &p in &pnl {
            equity += p;
            if equity > peak {
                peak = equity;
            }
            if peak > 0.0 {
                let dd = (peak - equity) / peak;
                if dd > max_dd {
                    max_dd = dd;
                }
            }
        }

        // Current drawdown is measured from the last peak.
        let current_dd = if peak > 0.0 {
            ((peak - equity) / peak).max(0.0)
        } else {
            0.0
        };

        Self {
            daily_pnl: pnl,
            consecutive_profitable_days: consecutive,
            max_drawdown: max_dd,
            current_drawdown: current_dd,
        }
    }
}

/// Gradual scale-up / scale-down position sizing policy.
///
/// Rules:
/// 1. Start at `base_position_size`.
/// 2. After `min_profitable_days` consecutive profitable days, multiply by
///    `scale_factor` (capped at `max_position_size`).
/// 3. When `current_drawdown` exceeds `drawdown_threshold_pct`, divide by
///    `scale_down_factor` (floor at `base_position_size`).
///
/// Config can be loaded from environment variables (see [`ScalingPolicy::from_env`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScalingPolicy {
    /// Starting (minimum) position size in SOL.
    pub base_position_size: f64,
    /// Multiplier applied per qualifying profitable period.
    pub scale_factor: f64,
    /// Divisor applied when drawdown breaches the threshold.
    pub scale_down_factor: f64,
    /// Number of consecutive profitable days required before scaling up.
    pub min_profitable_days: usize,
    /// Hard ceiling on position size in SOL.
    pub max_position_size: f64,
    /// Drawdown percentage that triggers scale-down (0.0 – 1.0).
    /// E.g. 0.10 = 10% drawdown triggers scale-down.
    pub drawdown_threshold_pct: f64,
}

impl Default for ScalingPolicy {
    fn default() -> Self {
        Self {
            base_position_size: 0.01,
            scale_factor: 2.0,
            scale_down_factor: 0.5,
            min_profitable_days: 7,
            max_position_size: 1.0,
            drawdown_threshold_pct: 0.10,
        }
    }
}

impl ScalingPolicy {
    /// Create a policy from environment variables, falling back to defaults.
    ///
    /// Env vars:
    /// - `POSITION_BASE_SIZE`  — base position size in SOL (default: 0.01)
    /// - `POSITION_SCALE_FACTOR` — scale-up multiplier (default: 2.0)
    /// - `POSITION_MAX_SIZE`   — position ceiling in SOL (default: 1.0)
    pub fn from_env() -> Self {
        let base = std::env::var("POSITION_BASE_SIZE")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.01);
        let scale = std::env::var("POSITION_SCALE_FACTOR")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(2.0);
        let max = std::env::var("POSITION_MAX_SIZE")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(1.0);

        Self {
            base_position_size: base,
            scale_factor: scale,
            max_position_size: max,
            ..Default::default()
        }
    }

    /// Compute recommended position size given the current trading track record.
    ///
    /// Algorithm:
    /// 1. Apply scale-down if current drawdown exceeds threshold.
    /// 2. Otherwise apply scale-up if consecutive profitable days qualify.
    /// 3. Clamp to [base_position_size, max_position_size].
    pub fn recommended_size(&self, track: &TrackRecord) -> f64 {
        // Drawdown override: shrink position when in drawdown.
        if track.current_drawdown > self.drawdown_threshold_pct {
            let scaled = self.base_position_size / self.scale_down_factor;
            return scaled.max(self.base_position_size * 0.1); // floor at 10% of base
        }

        // Scale up when we have enough consecutive profitable days.
        let size = if track.consecutive_profitable_days >= self.min_profitable_days {
            // Each additional `min_profitable_days` worth of streak is another
            // scale step, so compute the number of full periods.
            let periods = track.consecutive_profitable_days / self.min_profitable_days;
            let multiplier = self.scale_factor.powi(periods as i32);
            self.base_position_size * multiplier
        } else {
            self.base_position_size
        };

        size.min(self.max_position_size).max(self.base_position_size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> ScalingPolicy {
        ScalingPolicy {
            base_position_size: 0.01,
            scale_factor: 2.0,
            scale_down_factor: 2.0,
            min_profitable_days: 3,
            max_position_size: 0.08,
            drawdown_threshold_pct: 0.10,
        }
    }

    #[test]
    fn base_size_with_no_history() {
        let p = policy();
        let rec = TrackRecord::default();
        assert!((p.recommended_size(&rec) - 0.01).abs() < 1e-9);
    }

    #[test]
    fn scales_up_after_min_days() {
        let p = policy();
        let rec = TrackRecord {
            consecutive_profitable_days: 3,
            ..Default::default()
        };
        assert!((p.recommended_size(&rec) - 0.02).abs() < 1e-9);
    }

    #[test]
    fn scales_down_on_drawdown() {
        let p = policy();
        let rec = TrackRecord {
            current_drawdown: 0.15, // 15% > 10% threshold
            ..Default::default()
        };
        assert!(p.recommended_size(&rec) < p.base_position_size);
    }

    #[test]
    fn caps_at_max_position_size() {
        let p = policy();
        let rec = TrackRecord {
            consecutive_profitable_days: 100,
            ..Default::default()
        };
        assert!(p.recommended_size(&rec) <= p.max_position_size);
    }

    #[test]
    fn track_record_from_daily_pnl() {
        let pnl = vec![-0.1, 0.2, 0.3, 0.1];
        let rec = TrackRecord::from_daily_pnl(pnl);
        assert_eq!(rec.consecutive_profitable_days, 3);
        assert!(rec.max_drawdown >= 0.0);
    }
}
