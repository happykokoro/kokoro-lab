/// Controls how much replay output is shown.
///
/// Tiers are ordered: Minimal < Standard < Detailed < Full.
/// Each tier includes everything from the tier below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OutputTier {
    /// Summary line only: total trades, PnL, best tier EV
    Minimal = 0,
    /// + factor table + signal quality table
    Standard = 1,
    /// + direction accuracy, calibration, regime, convergence, tier x horizon
    Detailed = 2,
    /// + filter health, distributions, profitable segments, empirical accuracy
    Full = 3,
}

impl OutputTier {
    pub fn parse(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "minimal" | "min" => Self::Minimal,
            "standard" | "std" => Self::Standard,
            "detailed" | "detail" => Self::Detailed,
            "full" | "all" => Self::Full,
            _ => Self::Standard,
        }
    }

    #[allow(dead_code)]
    pub fn show_summary(self) -> bool {
        true
    }

    pub fn show_factor_table(self) -> bool {
        self >= Self::Standard
    }

    pub fn show_signal_quality(self) -> bool {
        self >= Self::Standard
    }

    pub fn show_direction_accuracy(self) -> bool {
        self >= Self::Detailed
    }

    pub fn show_calibration(self) -> bool {
        self >= Self::Detailed
    }

    pub fn show_regime_accuracy(self) -> bool {
        self >= Self::Detailed
    }

    pub fn show_convergence(self) -> bool {
        self >= Self::Detailed
    }

    pub fn show_tier_horizon(self) -> bool {
        self >= Self::Detailed
    }

    pub fn show_filter_health(self) -> bool {
        self >= Self::Full
    }

    pub fn show_distributions(self) -> bool {
        self >= Self::Full
    }

    pub fn show_profitable_segments(self) -> bool {
        self >= Self::Full
    }

    pub fn show_empirical_accuracy(self) -> bool {
        self >= Self::Full
    }
}
