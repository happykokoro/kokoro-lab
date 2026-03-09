use serde::{Deserialize, Serialize};

// ──────────────────────────────────────────────────────────────────
//  Slippage result
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlippageResult {
    pub amount_out: f64,
    pub slippage_bps: f64,
    pub ticks_crossed: u32,
    pub price_impact: f64,
}

// ──────────────────────────────────────────────────────────────────
//  Fee models
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum FeeModel {
    Fixed(f64),
    VolatilityScaled { base: f64, sensitivity: f64 },
}

impl Default for FeeModel {
    fn default() -> Self {
        FeeModel::Fixed(0.003)
    }
}

pub fn effective_fee(_base_fee: f64, recent_volatility: f64, fee_model: &FeeModel) -> f64 {
    match fee_model {
        FeeModel::Fixed(fee) => *fee,
        FeeModel::VolatilityScaled { base, sensitivity } => {
            (base + sensitivity * recent_volatility).max(0.0)
        }
    }
}

// ──────────────────────────────────────────────────────────────────
//  Constant product slippage (Raydium V1, legacy Orca)
//
//  x * y = k
//  amount_out = reserve_out - k / (reserve_in + amount_in)
//  slippage = 1 - (amount_out / ideal_amount_out)
// ──────────────────────────────────────────────────────────────────

pub fn constant_product_slippage(
    amount_in: f64,
    reserve_in: f64,
    reserve_out: f64,
) -> SlippageResult {
    if reserve_in <= 0.0 || reserve_out <= 0.0 || amount_in <= 0.0 {
        return SlippageResult {
            amount_out: 0.0,
            slippage_bps: 0.0,
            ticks_crossed: 0,
            price_impact: 0.0,
        };
    }

    if reserve_in < f64::EPSILON {
        return SlippageResult {
            amount_out: 0.0,
            slippage_bps: 0.0,
            ticks_crossed: 0,
            price_impact: 0.0,
        };
    }

    let k = reserve_in * reserve_out;
    let new_reserve_in = reserve_in + amount_in;
    let new_reserve_out = k / new_reserve_in;
    let amount_out = reserve_out - new_reserve_out;

    // Ideal output (marginal price, no impact)
    let marginal_price = reserve_out / reserve_in;
    let ideal_out = amount_in * marginal_price;

    let slippage = if ideal_out > 0.0 {
        1.0 - (amount_out / ideal_out)
    } else {
        0.0
    };

    let price_impact = amount_in / (reserve_in + amount_in);

    SlippageResult {
        amount_out,
        slippage_bps: slippage * 10_000.0,
        ticks_crossed: 0,
        price_impact,
    }
}

// ──────────────────────────────────────────────────────────────────
//  Concentrated liquidity slippage (Raydium CLMM, Orca Whirlpools)
//
//  Walk through tick ranges, consuming liquidity at each level.
//  tick_data: sorted array of (tick_index, liquidity_at_tick).
//  Assumes tick_data is sorted ascending by tick_index.
// ──────────────────────────────────────────────────────────────────

pub fn concentrated_slippage(
    amount_in: f64,
    tick_data: &[(i32, f64)],
    current_tick: i32,
    fee_rate: f64,
) -> SlippageResult {
    if amount_in <= 0.0 || tick_data.is_empty() {
        return SlippageResult {
            amount_out: 0.0,
            slippage_bps: 0.0,
            ticks_crossed: 0,
            price_impact: 0.0,
        };
    }

    let amount_after_fee = amount_in * (1.0 - fee_rate);
    let mut remaining = amount_after_fee;
    let mut total_out = 0.0;
    let mut ticks_crossed: u32 = 0;

    // Find ticks above current_tick (buying direction: moving price up)
    let start_idx = tick_data.partition_point(|&(t, _)| t <= current_tick);

    // Walk through tick ranges
    for &(_tick, liquidity) in &tick_data[start_idx..] {
        if liquidity <= 0.0 {
            ticks_crossed += 1;
            continue;
        }

        // How much input this tick range can absorb
        // Simplified: each tick absorbs proportional to its liquidity
        let tick_capacity = liquidity * 0.0001; // capacity per tick (simplified)
        let consumed = remaining.min(tick_capacity);

        // Output at this liquidity level (constant product within tick)
        let out = consumed * liquidity / (liquidity + consumed);
        total_out += out;
        remaining -= consumed;
        ticks_crossed += 1;

        if remaining <= 0.0 {
            break;
        }
    }

    // If we still have remaining, use whatever was consumed
    let actually_consumed = amount_after_fee - remaining;

    // Ideal output (first tick's marginal price)
    let ideal_out = actually_consumed; // Normalized: we're computing relative slippage

    let slippage = if ideal_out > 0.0 {
        let raw = (1.0 - total_out / ideal_out).max(0.0);
        if raw.is_finite() {
            raw
        } else {
            0.0
        }
    } else {
        0.0
    };

    // Price impact: fraction of input not converted to output
    let price_impact = if actually_consumed > 0.0 {
        let raw = (actually_consumed - total_out) / actually_consumed;
        if raw.is_finite() {
            raw.abs()
        } else {
            0.0
        }
    } else {
        0.0
    };

    SlippageResult {
        amount_out: total_out,
        slippage_bps: slippage * 10_000.0,
        ticks_crossed,
        price_impact,
    }
}

// ──────────────────────────────────────────────────────────────────
//  LVR estimation (Loss-Versus-Rebalancing)
//
//  LVR ≈ σ² * L * Δt / 2
//  where σ = annualized volatility, L = total in-range liquidity,
//  Δt = time window in years.
//
//  This measures the expected profit an arbitrageur can extract from
//  an AMM due to stale pricing during the time window.
// ──────────────────────────────────────────────────────────────────

pub fn estimate_lvr(volatility: f64, total_liquidity: f64, time_window_secs: f64) -> f64 {
    if volatility <= 0.0 || total_liquidity <= 0.0 || time_window_secs <= 0.0 {
        return 0.0;
    }
    let time_years = time_window_secs / (365.25 * 24.0 * 3600.0);
    0.5 * volatility * volatility * total_liquidity * time_years
}

// ──────────────────────────────────────────────────────────────────
//  Liquidity density analysis
// ──────────────────────────────────────────────────────────────────

/// Total liquidity in a tick range around current_tick.
pub fn liquidity_in_range(tick_data: &[(i32, f64)], current_tick: i32, range_ticks: u32) -> f64 {
    let lo = current_tick - range_ticks as i32;
    let hi = current_tick + range_ticks as i32;
    tick_data
        .iter()
        .filter(|(t, _)| *t >= lo && *t <= hi)
        .map(|(_, l)| l)
        .sum()
}

/// Check if price is approaching a thin liquidity zone.
/// Returns (ahead_liquidity, behind_liquidity) relative to current tick.
pub fn directional_liquidity(
    tick_data: &[(i32, f64)],
    current_tick: i32,
    lookahead_ticks: u32,
) -> (f64, f64) {
    let ahead: f64 = tick_data
        .iter()
        .filter(|(t, _)| *t > current_tick && *t <= current_tick + lookahead_ticks as i32)
        .map(|(_, l)| l)
        .sum();
    let behind: f64 = tick_data
        .iter()
        .filter(|(t, _)| *t < current_tick && *t >= current_tick - lookahead_ticks as i32)
        .map(|(_, l)| l)
        .sum();
    (ahead, behind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_constant_product_no_slippage_tiny_trade() {
        let result = constant_product_slippage(0.001, 10000.0, 10000.0);
        assert!(result.slippage_bps < 1.0);
        assert!(result.amount_out > 0.0);
    }

    #[test]
    fn test_constant_product_large_trade_high_slippage() {
        let result = constant_product_slippage(1000.0, 10000.0, 10000.0);
        assert!(result.slippage_bps > 100.0);
        assert!(result.amount_out < 1000.0);
    }

    #[test]
    fn test_constant_product_amount_out_correct() {
        // x*y = k, 100*100 = 10000
        // Trade 10 in: new_x = 110, new_y = 10000/110 ≈ 90.91
        // amount_out = 100 - 90.91 = 9.09
        let result = constant_product_slippage(10.0, 100.0, 100.0);
        assert!((result.amount_out - 9.0909).abs() < 0.01);
    }

    #[test]
    fn test_constant_product_zero_inputs() {
        let r = constant_product_slippage(0.0, 100.0, 100.0);
        assert_eq!(r.amount_out, 0.0);
        let r = constant_product_slippage(10.0, 0.0, 100.0);
        assert_eq!(r.amount_out, 0.0);
    }

    #[test]
    fn test_concentrated_slippage_basic() {
        let tick_data = vec![(100, 50000.0), (101, 80000.0), (102, 30000.0)];
        let result = concentrated_slippage(1.0, &tick_data, 99, 0.003);
        assert!(result.amount_out > 0.0);
        assert!(result.ticks_crossed > 0);
    }

    #[test]
    fn test_concentrated_slippage_empty_ticks() {
        let result = concentrated_slippage(1.0, &[], 100, 0.003);
        assert_eq!(result.amount_out, 0.0);
        assert_eq!(result.ticks_crossed, 0);
    }

    #[test]
    fn test_concentrated_slippage_respects_fee() {
        let tick_data = vec![(101, 100000.0)];
        let r1 = concentrated_slippage(10.0, &tick_data, 100, 0.0);
        let r2 = concentrated_slippage(10.0, &tick_data, 100, 0.1); // 10% fee
        assert!(r2.amount_out < r1.amount_out);
    }

    #[test]
    fn test_estimate_lvr_basic() {
        // 50% annual vol, 1M liquidity, 1 hour
        let lvr = estimate_lvr(0.5, 1_000_000.0, 3600.0);
        assert!(lvr > 0.0);
    }

    #[test]
    fn test_estimate_lvr_zero_inputs() {
        assert_eq!(estimate_lvr(0.0, 1000.0, 3600.0), 0.0);
        assert_eq!(estimate_lvr(0.5, 0.0, 3600.0), 0.0);
        assert_eq!(estimate_lvr(0.5, 1000.0, 0.0), 0.0);
    }

    #[test]
    fn test_estimate_lvr_scales_with_volatility() {
        let lvr1 = estimate_lvr(0.5, 1000.0, 3600.0);
        let lvr2 = estimate_lvr(1.0, 1000.0, 3600.0); // 2x vol → 4x LVR
        assert!((lvr2 / lvr1 - 4.0).abs() < 0.01);
    }

    #[test]
    fn test_effective_fee_fixed() {
        assert_eq!(effective_fee(0.003, 0.5, &FeeModel::Fixed(0.003)), 0.003);
    }

    #[test]
    fn test_effective_fee_volatility_scaled() {
        let model = FeeModel::VolatilityScaled {
            base: 0.003,
            sensitivity: 0.01,
        };
        let fee = effective_fee(0.003, 0.5, &model);
        assert!((fee - 0.008).abs() < 1e-10); // 0.003 + 0.01 * 0.5
    }

    #[test]
    fn test_liquidity_in_range() {
        let tick_data = vec![
            (98, 100.0),
            (99, 200.0),
            (100, 300.0),
            (101, 400.0),
            (102, 500.0),
        ];
        let total = liquidity_in_range(&tick_data, 100, 1);
        assert!((total - 900.0).abs() < f64::EPSILON); // 200+300+400
    }

    #[test]
    fn test_directional_liquidity() {
        let tick_data = vec![
            (98, 100.0),
            (99, 200.0),
            (100, 300.0),
            (101, 400.0),
            (102, 500.0),
        ];
        let (ahead, behind) = directional_liquidity(&tick_data, 100, 2);
        assert!((ahead - 900.0).abs() < f64::EPSILON); // 400+500
        assert!((behind - 300.0).abs() < f64::EPSILON); // 100+200
    }
}
