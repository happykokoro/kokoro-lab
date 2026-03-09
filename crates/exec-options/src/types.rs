use chrono::NaiveDate;
use quant_core::options::OptionType;
use serde::{Deserialize, Serialize};

/// A single leg of a multi-leg options order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionsLeg {
    /// Buy or Sell this leg
    pub side: LegSide,
    /// Number of contracts (1 contract = 100 shares)
    pub quantity: u32,
    pub option_type: OptionType,
    pub strike: f64,
    pub expiry: NaiveDate,
    /// Exchange to route this leg to (None = SMART routing)
    pub exchange: Option<String>,
    /// Limit price for this leg (None = market)
    pub limit_price: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LegSide {
    Buy,
    Sell,
}

impl LegSide {
    pub fn as_str(&self) -> &str {
        match self {
            LegSide::Buy => "BUY",
            LegSide::Sell => "SELL",
        }
    }
}

/// A complete multi-leg options order (combo order).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiLegOrder {
    pub order_id: String,
    pub underlying: String,
    pub strategy: OptionsStrategy,
    pub legs: Vec<OptionsLeg>,
    /// Net debit (positive) or credit (negative) limit price for the combo
    pub net_debit_credit: Option<f64>,
    pub exchange: String,
}

/// Named options strategies for documentation and routing hints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OptionsStrategy {
    /// Long call, short call at higher strike (same expiry)
    BullCallSpread,
    /// Long put, short put at lower strike (same expiry)
    BearPutSpread,
    /// Long call + short call at different expiries (same strike)
    CalendarCallSpread,
    /// Long put + short put at different expiries (same strike)
    CalendarPutSpread,
    /// Diagonal: different strikes AND different expiries
    DiagonalSpread,
    /// Short OTM put + short OTM call + long further OTM put + long further OTM call
    IronCondor,
    /// Long call + long put at different strikes (same expiry)
    Strangle,
    /// Long call + long put at same strike (same expiry)
    Straddle,
    /// Long call + long put + short 2x ATM call (same expiry)
    Butterfly,
    /// Custom / user-defined legs
    Custom,
}

/// Result of multi-leg order execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiLegResult {
    pub order_id: String,
    pub success: bool,
    pub leg_results: Vec<LegResult>,
    pub net_fill_price: Option<f64>,
    pub error: Option<String>,
    pub execution_time_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegResult {
    pub leg_index: usize,
    pub success: bool,
    pub fill_price: Option<f64>,
    pub filled_quantity: u32,
    pub ib_order_id: Option<String>,
    pub error: Option<String>,
}

/// Tracks expiring positions for exercise/assignment handling.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpiringPosition {
    pub underlying: String,
    pub option_type: OptionType,
    pub strike: f64,
    pub expiry: NaiveDate,
    pub quantity: i32, // positive = long, negative = short
    pub current_underlying_price: f64,
}

impl ExpiringPosition {
    /// Returns true if the option is in-the-money.
    pub fn is_itm(&self) -> bool {
        match self.option_type {
            OptionType::Call => self.current_underlying_price > self.strike,
            OptionType::Put => self.current_underlying_price < self.strike,
        }
    }

    /// Intrinsic value per share.
    pub fn intrinsic_value(&self) -> f64 {
        match self.option_type {
            OptionType::Call => (self.current_underlying_price - self.strike).max(0.0),
            OptionType::Put => (self.strike - self.current_underlying_price).max(0.0),
        }
    }
}

/// Exercise decision for an expiring position.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ExerciseDecision {
    /// Auto-exercise: intrinsic value exceeds threshold
    AutoExercise { intrinsic_value: f64 },
    /// Let expire worthless
    Expire,
    /// Assignment (short position, ITM)
    Assignment { intrinsic_value: f64 },
    /// Not expiring today or not actionable
    NoAction,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tomorrow() -> NaiveDate {
        chrono::Utc::now().date_naive() + chrono::Duration::days(1)
    }

    #[test]
    fn test_itm_call() {
        let pos = ExpiringPosition {
            underlying: "AAPL".to_string(),
            option_type: OptionType::Call,
            strike: 150.0,
            expiry: tomorrow(),
            quantity: 1,
            current_underlying_price: 160.0,
        };
        assert!(pos.is_itm());
        assert!((pos.intrinsic_value() - 10.0).abs() < 1e-10);
    }

    #[test]
    fn test_otm_call() {
        let pos = ExpiringPosition {
            underlying: "AAPL".to_string(),
            option_type: OptionType::Call,
            strike: 170.0,
            expiry: tomorrow(),
            quantity: 1,
            current_underlying_price: 160.0,
        };
        assert!(!pos.is_itm());
        assert_eq!(pos.intrinsic_value(), 0.0);
    }

    #[test]
    fn test_itm_put() {
        let pos = ExpiringPosition {
            underlying: "AAPL".to_string(),
            option_type: OptionType::Put,
            strike: 170.0,
            expiry: tomorrow(),
            quantity: 1,
            current_underlying_price: 160.0,
        };
        assert!(pos.is_itm());
        assert!((pos.intrinsic_value() - 10.0).abs() < 1e-10);
    }

    #[test]
    fn test_leg_side_str() {
        assert_eq!(LegSide::Buy.as_str(), "BUY");
        assert_eq!(LegSide::Sell.as_str(), "SELL");
    }
}
