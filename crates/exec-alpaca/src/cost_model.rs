use execution::types::{CostComponent, CostEstimate, CostUnit, DenominationUnit};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlpacaCostModel {
    /// Commission per share ($0 for Alpaca)
    pub commission_per_share: f64,
    /// SEC fee per dollar ($27.80 per million = 0.0000278)
    pub sec_fee_per_dollar: f64,
    /// FINRA TAF per share ($0.000166)
    pub finra_taf_per_share: f64,
    /// Estimated spread in basis points
    pub spread_bps: f64,
    /// Average price for TAF calculation (default $100)
    pub average_price: f64,
}

impl Default for AlpacaCostModel {
    fn default() -> Self {
        Self {
            commission_per_share: 0.0,
            sec_fee_per_dollar: 0.0000278,
            finra_taf_per_share: 0.000166,
            spread_bps: 2.0,
            average_price: 100.0,
        }
    }
}

impl AlpacaCostModel {
    pub fn new(spread_bps: f64, average_price: f64) -> Self {
        Self {
            spread_bps,
            average_price,
            ..Default::default()
        }
    }

    pub fn total_bps(&self) -> f64 {
        let sec_bps = self.sec_fee_per_dollar * 10_000.0;
        let taf_bps = self.finra_taf_per_share / self.average_price * 10_000.0;
        self.spread_bps + sec_bps + taf_bps
    }
}

impl CostEstimate for AlpacaCostModel {
    fn total_bps(&self) -> f64 {
        self.total_bps()
    }

    fn fixed_cost_native(&self) -> f64 {
        0.0
    }

    fn denomination(&self) -> DenominationUnit {
        DenominationUnit::Usd
    }

    fn components(&self) -> Vec<CostComponent> {
        vec![
            CostComponent {
                name: "spread".into(),
                value: self.spread_bps,
                unit: CostUnit::Bps,
            },
            CostComponent {
                name: "sec_fee".into(),
                value: self.sec_fee_per_dollar * 10_000.0,
                unit: CostUnit::Bps,
            },
            CostComponent {
                name: "finra_taf".into(),
                value: self.finra_taf_per_share / self.average_price * 10_000.0,
                unit: CostUnit::Bps,
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_total_bps() {
        let cost = AlpacaCostModel::default();
        let total = cost.total_bps();
        // spread: 2.0 bps
        // SEC: 0.0000278 * 10000 = 0.278 bps
        // TAF: 0.000166 / 100 * 10000 = 0.0166 bps
        // Total ~ 2.2946 bps
        let expected = 2.0 + 0.278 + 0.0166;
        assert!((total - expected).abs() < 0.001);
    }

    #[test]
    fn test_total_bps_custom_price() {
        let cost = AlpacaCostModel::new(3.0, 200.0);
        let total = cost.total_bps();
        // spread: 3.0 bps
        // SEC: 0.278 bps
        // TAF: 0.000166 / 200 * 10000 = 0.0083 bps
        let expected = 3.0 + 0.278 + 0.0083;
        assert!((total - expected).abs() < 0.001);
    }

    #[test]
    fn test_components() {
        let cost = AlpacaCostModel::default();
        let components = CostEstimate::components(&cost);
        assert_eq!(components.len(), 3);
        assert_eq!(components[0].name, "spread");
        assert_eq!(components[1].name, "sec_fee");
        assert_eq!(components[2].name, "finra_taf");
    }
}
