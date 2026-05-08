use chrono::NaiveDate;
use quant_core::options::OptionType;

use crate::types::{LegSide, MultiLegOrder, OptionsLeg, OptionsStrategy};

/// Builder helpers for standard options strategies.
/// Each function constructs a `MultiLegOrder` with the canonical legs
/// for the strategy. Callers provide the key parameters.
/// Bull Call Spread: buy lower-strike call, sell higher-strike call.
/// Max profit: spread width − net debit. Max loss: net debit.
pub fn bull_call_spread(
    order_id: impl Into<String>,
    underlying: impl Into<String>,
    expiry: NaiveDate,
    buy_strike: f64,
    sell_strike: f64,
    quantity: u32,
    net_debit: Option<f64>,
) -> MultiLegOrder {
    assert!(
        sell_strike > buy_strike,
        "Sell strike must be above buy strike"
    );
    MultiLegOrder {
        order_id: order_id.into(),
        underlying: underlying.into(),
        strategy: OptionsStrategy::BullCallSpread,
        legs: vec![
            OptionsLeg {
                side: LegSide::Buy,
                quantity,
                option_type: OptionType::Call,
                strike: buy_strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
            OptionsLeg {
                side: LegSide::Sell,
                quantity,
                option_type: OptionType::Call,
                strike: sell_strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
        ],
        net_debit_credit: net_debit,
        exchange: "SMART".to_string(),
    }
}

/// Bear Put Spread: buy higher-strike put, sell lower-strike put.
/// Max profit: spread width − net debit. Max loss: net debit.
pub fn bear_put_spread(
    order_id: impl Into<String>,
    underlying: impl Into<String>,
    expiry: NaiveDate,
    sell_strike: f64,
    buy_strike: f64,
    quantity: u32,
    net_debit: Option<f64>,
) -> MultiLegOrder {
    assert!(
        buy_strike > sell_strike,
        "Buy strike must be above sell strike"
    );
    MultiLegOrder {
        order_id: order_id.into(),
        underlying: underlying.into(),
        strategy: OptionsStrategy::BearPutSpread,
        legs: vec![
            OptionsLeg {
                side: LegSide::Buy,
                quantity,
                option_type: OptionType::Put,
                strike: buy_strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
            OptionsLeg {
                side: LegSide::Sell,
                quantity,
                option_type: OptionType::Put,
                strike: sell_strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
        ],
        net_debit_credit: net_debit,
        exchange: "SMART".to_string(),
    }
}

/// Calendar Call Spread: buy longer-dated call, sell shorter-dated call (same strike).
pub fn calendar_call_spread(
    order_id: impl Into<String>,
    underlying: impl Into<String>,
    strike: f64,
    near_expiry: NaiveDate,
    far_expiry: NaiveDate,
    quantity: u32,
    net_debit: Option<f64>,
) -> MultiLegOrder {
    assert!(
        far_expiry > near_expiry,
        "Far expiry must be after near expiry"
    );
    MultiLegOrder {
        order_id: order_id.into(),
        underlying: underlying.into(),
        strategy: OptionsStrategy::CalendarCallSpread,
        legs: vec![
            OptionsLeg {
                side: LegSide::Buy,
                quantity,
                option_type: OptionType::Call,
                strike,
                expiry: far_expiry,
                exchange: None,
                limit_price: None,
            },
            OptionsLeg {
                side: LegSide::Sell,
                quantity,
                option_type: OptionType::Call,
                strike,
                expiry: near_expiry,
                exchange: None,
                limit_price: None,
            },
        ],
        net_debit_credit: net_debit,
        exchange: "SMART".to_string(),
    }
}

/// Diagonal Spread: buy longer-dated option at one strike, sell shorter-dated at another.
#[allow(clippy::too_many_arguments)]
pub fn diagonal_spread(
    order_id: impl Into<String>,
    underlying: impl Into<String>,
    option_type: OptionType,
    buy_strike: f64,
    buy_expiry: NaiveDate,
    sell_strike: f64,
    sell_expiry: NaiveDate,
    quantity: u32,
    net_debit: Option<f64>,
) -> MultiLegOrder {
    MultiLegOrder {
        order_id: order_id.into(),
        underlying: underlying.into(),
        strategy: OptionsStrategy::DiagonalSpread,
        legs: vec![
            OptionsLeg {
                side: LegSide::Buy,
                quantity,
                option_type,
                strike: buy_strike,
                expiry: buy_expiry,
                exchange: None,
                limit_price: None,
            },
            OptionsLeg {
                side: LegSide::Sell,
                quantity,
                option_type,
                strike: sell_strike,
                expiry: sell_expiry,
                exchange: None,
                limit_price: None,
            },
        ],
        net_debit_credit: net_debit,
        exchange: "SMART".to_string(),
    }
}

/// Iron Condor:
///   sell OTM put at put_sell_strike,
///   buy OTM put at put_buy_strike (further OTM for protection),
///   sell OTM call at call_sell_strike,
///   buy OTM call at call_buy_strike (further OTM for protection).
/// Net credit strategy.
#[allow(clippy::too_many_arguments)]
pub fn iron_condor(
    order_id: impl Into<String>,
    underlying: impl Into<String>,
    expiry: NaiveDate,
    put_buy_strike: f64,
    put_sell_strike: f64,
    call_sell_strike: f64,
    call_buy_strike: f64,
    quantity: u32,
    net_credit: Option<f64>,
) -> MultiLegOrder {
    assert!(put_buy_strike < put_sell_strike);
    assert!(put_sell_strike < call_sell_strike);
    assert!(call_sell_strike < call_buy_strike);

    MultiLegOrder {
        order_id: order_id.into(),
        underlying: underlying.into(),
        strategy: OptionsStrategy::IronCondor,
        legs: vec![
            OptionsLeg {
                side: LegSide::Buy,
                quantity,
                option_type: OptionType::Put,
                strike: put_buy_strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
            OptionsLeg {
                side: LegSide::Sell,
                quantity,
                option_type: OptionType::Put,
                strike: put_sell_strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
            OptionsLeg {
                side: LegSide::Sell,
                quantity,
                option_type: OptionType::Call,
                strike: call_sell_strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
            OptionsLeg {
                side: LegSide::Buy,
                quantity,
                option_type: OptionType::Call,
                strike: call_buy_strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
        ],
        net_debit_credit: net_credit.map(|c| -c), // credit is negative debit
        exchange: "SMART".to_string(),
    }
}

/// Straddle: buy ATM call + buy ATM put at the same strike and expiry.
pub fn straddle(
    order_id: impl Into<String>,
    underlying: impl Into<String>,
    expiry: NaiveDate,
    strike: f64,
    quantity: u32,
    net_debit: Option<f64>,
) -> MultiLegOrder {
    MultiLegOrder {
        order_id: order_id.into(),
        underlying: underlying.into(),
        strategy: OptionsStrategy::Straddle,
        legs: vec![
            OptionsLeg {
                side: LegSide::Buy,
                quantity,
                option_type: OptionType::Call,
                strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
            OptionsLeg {
                side: LegSide::Buy,
                quantity,
                option_type: OptionType::Put,
                strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
        ],
        net_debit_credit: net_debit,
        exchange: "SMART".to_string(),
    }
}

/// Strangle: buy OTM call at call_strike + buy OTM put at put_strike.
pub fn strangle(
    order_id: impl Into<String>,
    underlying: impl Into<String>,
    expiry: NaiveDate,
    put_strike: f64,
    call_strike: f64,
    quantity: u32,
    net_debit: Option<f64>,
) -> MultiLegOrder {
    assert!(
        put_strike < call_strike,
        "Put strike must be below call strike"
    );
    MultiLegOrder {
        order_id: order_id.into(),
        underlying: underlying.into(),
        strategy: OptionsStrategy::Strangle,
        legs: vec![
            OptionsLeg {
                side: LegSide::Buy,
                quantity,
                option_type: OptionType::Put,
                strike: put_strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
            OptionsLeg {
                side: LegSide::Buy,
                quantity,
                option_type: OptionType::Call,
                strike: call_strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
        ],
        net_debit_credit: net_debit,
        exchange: "SMART".to_string(),
    }
}

/// Butterfly: buy lower call, sell 2x middle call, buy upper call (same expiry).
#[allow(clippy::too_many_arguments)]
pub fn butterfly(
    order_id: impl Into<String>,
    underlying: impl Into<String>,
    expiry: NaiveDate,
    lower_strike: f64,
    middle_strike: f64,
    upper_strike: f64,
    quantity: u32,
    net_debit: Option<f64>,
) -> MultiLegOrder {
    assert!(lower_strike < middle_strike && middle_strike < upper_strike);
    MultiLegOrder {
        order_id: order_id.into(),
        underlying: underlying.into(),
        strategy: OptionsStrategy::Butterfly,
        legs: vec![
            OptionsLeg {
                side: LegSide::Buy,
                quantity,
                option_type: OptionType::Call,
                strike: lower_strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
            OptionsLeg {
                side: LegSide::Sell,
                quantity: quantity * 2,
                option_type: OptionType::Call,
                strike: middle_strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
            OptionsLeg {
                side: LegSide::Buy,
                quantity,
                option_type: OptionType::Call,
                strike: upper_strike,
                expiry,
                exchange: None,
                limit_price: None,
            },
        ],
        net_debit_credit: net_debit,
        exchange: "SMART".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exp() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()
    }

    fn exp2() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 19).unwrap()
    }

    #[test]
    fn test_bull_call_spread_legs() {
        let order = bull_call_spread("o1", "AAPL", exp(), 150.0, 160.0, 1, Some(3.0));
        assert_eq!(order.strategy, OptionsStrategy::BullCallSpread);
        assert_eq!(order.legs.len(), 2);
        assert_eq!(order.legs[0].side, LegSide::Buy);
        assert_eq!(order.legs[1].side, LegSide::Sell);
        assert_eq!(order.legs[0].strike, 150.0);
        assert_eq!(order.legs[1].strike, 160.0);
    }

    #[test]
    fn test_bear_put_spread_legs() {
        let order = bear_put_spread("o2", "AAPL", exp(), 140.0, 150.0, 1, Some(4.0));
        assert_eq!(order.strategy, OptionsStrategy::BearPutSpread);
        assert_eq!(order.legs.len(), 2);
        assert_eq!(order.legs[0].option_type, OptionType::Put);
        assert_eq!(order.legs[0].strike, 150.0); // buy the higher put
        assert_eq!(order.legs[1].strike, 140.0); // sell the lower put
    }

    #[test]
    fn test_iron_condor_legs() {
        let order = iron_condor("o3", "SPY", exp(), 400.0, 410.0, 430.0, 440.0, 1, Some(2.0));
        assert_eq!(order.strategy, OptionsStrategy::IronCondor);
        assert_eq!(order.legs.len(), 4);
    }

    #[test]
    fn test_straddle_legs() {
        let order = straddle("o4", "AAPL", exp(), 155.0, 1, Some(8.0));
        assert_eq!(order.strategy, OptionsStrategy::Straddle);
        assert_eq!(order.legs.len(), 2);
        assert_eq!(order.legs[0].option_type, OptionType::Call);
        assert_eq!(order.legs[1].option_type, OptionType::Put);
        assert_eq!(order.legs[0].strike, order.legs[1].strike);
    }

    #[test]
    fn test_strangle_legs() {
        let order = strangle("o5", "AAPL", exp(), 145.0, 165.0, 1, Some(5.0));
        assert_eq!(order.strategy, OptionsStrategy::Strangle);
        assert_eq!(order.legs.len(), 2);
        assert!(order.legs[0].strike < order.legs[1].strike);
    }

    #[test]
    fn test_butterfly_legs() {
        let order = butterfly("o6", "AAPL", exp(), 145.0, 155.0, 165.0, 1, Some(2.0));
        assert_eq!(order.strategy, OptionsStrategy::Butterfly);
        assert_eq!(order.legs.len(), 3);
        assert_eq!(order.legs[1].quantity, 2); // 2x middle
    }

    #[test]
    fn test_calendar_call_legs() {
        let order = calendar_call_spread("o7", "AAPL", 150.0, exp(), exp2(), 1, Some(2.0));
        assert_eq!(order.strategy, OptionsStrategy::CalendarCallSpread);
        assert_eq!(order.legs.len(), 2);
        assert!(order.legs[0].expiry > order.legs[1].expiry); // buy far, sell near
    }
}
