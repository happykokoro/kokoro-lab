use crate::types::{MultiLegOrder, OptionsStrategy};

/// Exchange selection hint for a multi-leg order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExchangeRoute {
    /// IB SMART routing — selects best exchange automatically
    Smart,
    /// Route to a specific named exchange
    Named(String),
}

/// Smart order routing for multi-leg options.
///
/// Routing logic:
/// - Iron condors / butterflies: always SMART (complex combo routing)
/// - Calendar/diagonal spreads: CBOE preferred (best liquidity for term-structure trades)
/// - Standard spreads with low urgency: CBOE (typically best spread)
/// - Everything else: SMART
///
/// For single-exchange execution (current implementation), the chosen exchange
/// is applied to the whole combo order. Per-leg exchange selection is a stub
/// for future multi-exchange routing.
pub struct OptionsRouter;

impl OptionsRouter {
    pub fn select_exchange(order: &MultiLegOrder) -> ExchangeRoute {
        match order.strategy {
            OptionsStrategy::IronCondor | OptionsStrategy::Butterfly => {
                // Complex combos: always use SMART routing
                ExchangeRoute::Smart
            }
            OptionsStrategy::CalendarCallSpread
            | OptionsStrategy::CalendarPutSpread
            | OptionsStrategy::DiagonalSpread => {
                // Term-structure trades: CBOE has best liquidity
                ExchangeRoute::Named("CBOE".to_string())
            }
            OptionsStrategy::BullCallSpread
            | OptionsStrategy::BearPutSpread
            | OptionsStrategy::Straddle
            | OptionsStrategy::Strangle => {
                // Standard strategies: CBOE or SMART depending on liquidity
                // Stub: use SMART for now; real routing would check bid-ask spread per exchange
                ExchangeRoute::Smart
            }
            OptionsStrategy::Custom => ExchangeRoute::Smart,
        }
    }

    /// Apply the routing decision to the order, setting the exchange field.
    pub fn apply_route(order: &mut MultiLegOrder) {
        let route = Self::select_exchange(order);
        order.exchange = match route {
            ExchangeRoute::Smart => "SMART".to_string(),
            ExchangeRoute::Named(ex) => ex,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategies::{bull_call_spread, calendar_call_spread, iron_condor};
    use chrono::NaiveDate;

    fn exp1() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()
    }
    fn exp2() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 19).unwrap()
    }

    #[test]
    fn test_iron_condor_routes_smart() {
        let order = iron_condor("o1", "SPY", exp1(), 400.0, 410.0, 430.0, 440.0, 1, None);
        assert_eq!(OptionsRouter::select_exchange(&order), ExchangeRoute::Smart);
    }

    #[test]
    fn test_calendar_routes_cboe() {
        let order = calendar_call_spread("o2", "AAPL", 150.0, exp1(), exp2(), 1, None);
        assert_eq!(
            OptionsRouter::select_exchange(&order),
            ExchangeRoute::Named("CBOE".to_string())
        );
    }

    #[test]
    fn test_bull_call_routes_smart() {
        let order = bull_call_spread("o3", "AAPL", exp1(), 150.0, 160.0, 1, None);
        assert_eq!(OptionsRouter::select_exchange(&order), ExchangeRoute::Smart);
    }

    #[test]
    fn test_apply_route_mutates_order() {
        let mut order = calendar_call_spread("o4", "AAPL", 150.0, exp1(), exp2(), 1, None);
        OptionsRouter::apply_route(&mut order);
        assert_eq!(order.exchange, "CBOE");
    }
}
