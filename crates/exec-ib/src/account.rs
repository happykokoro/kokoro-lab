use crate::types::{IbAccountSummary, IbPosition};

/// Account data manager for IB positions and P&L.
/// In a real implementation, data is populated via TWS EWrapper callbacks
/// (updatePortfolio, updateAccountValue, accountSummary).
/// This stub provides the structure and a synthetic paper account.
pub struct IbAccountManager {
    pub account_id: String,
}

impl IbAccountManager {
    pub fn new(account_id: impl Into<String>) -> Self {
        Self {
            account_id: account_id.into(),
        }
    }

    /// Get a snapshot of account summary.
    /// Stub: returns synthetic values. Real impl: query reqAccountSummary.
    pub fn account_summary(&self) -> IbAccountSummary {
        IbAccountSummary {
            account_id: self.account_id.clone(),
            net_liquidation: 100_000.0,
            total_cash: 50_000.0,
            buying_power: 200_000.0,
            gross_position_value: 50_000.0,
            day_trades_remaining: Some(3),
        }
    }

    /// Get current positions. Stub: returns empty list.
    /// Real impl: subscribe to updatePortfolio callbacks.
    pub fn positions(&self) -> Vec<IbPosition> {
        vec![]
    }

    /// Compute total unrealized P&L across all positions.
    pub fn total_unrealized_pnl(&self) -> f64 {
        self.positions().iter().map(|p| p.unrealized_pnl).sum()
    }

    /// Compute total realized P&L across all positions.
    pub fn total_realized_pnl(&self) -> f64 {
        self.positions().iter().map(|p| p.realized_pnl).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_account_summary_stub() {
        let mgr = IbAccountManager::new("DU123456");
        let summary = mgr.account_summary();
        assert_eq!(summary.account_id, "DU123456");
        assert!(summary.net_liquidation > 0.0);
        assert!(summary.buying_power > 0.0);
    }

    #[test]
    fn test_positions_empty() {
        let mgr = IbAccountManager::new("DU123456");
        assert!(mgr.positions().is_empty());
    }

    #[test]
    fn test_pnl_with_no_positions() {
        let mgr = IbAccountManager::new("DU123456");
        assert_eq!(mgr.total_unrealized_pnl(), 0.0);
        assert_eq!(mgr.total_realized_pnl(), 0.0);
    }
}
