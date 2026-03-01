use crate::types::RebalanceConfig;

/// Validate that allocation targets sum to approximately 1.0
pub fn validate_targets(config: &RebalanceConfig) -> Result<(), String> {
    let sum: f64 = config.targets.iter().map(|t| t.target_pct).sum();
    if (sum - 1.0).abs() > 0.01 {
        return Err(format!(
            "Allocation targets sum to {:.2}%, expected ~100%",
            sum * 100.0
        ));
    }
    for target in &config.targets {
        if target.target_pct < 0.0 || target.target_pct > 1.0 {
            return Err(format!(
                "Target for {} has invalid percentage: {:.2}%",
                target.token_mint,
                target.target_pct * 100.0
            ));
        }
        if target.max_pct < target.target_pct {
            return Err(format!(
                "Target for {} has max_pct ({:.2}%) < target_pct ({:.2}%)",
                target.token_mint,
                target.max_pct * 100.0,
                target.target_pct * 100.0
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::AllocationTarget;

    fn make_target(mint: &str, target_pct: f64) -> AllocationTarget {
        AllocationTarget {
            token_mint: mint.to_string(),
            symbol: Some(mint.to_string()),
            target_pct,
            band_pct: 0.05,
            max_pct: 1.0,
        }
    }

    #[test]
    fn valid_targets_pass() {
        let config = RebalanceConfig {
            targets: vec![make_target("SOL", 0.6), make_target("BONK", 0.4)],
            ..RebalanceConfig::default()
        };
        assert!(validate_targets(&config).is_ok());
    }

    #[test]
    fn targets_not_summing_to_one_fail() {
        let config = RebalanceConfig {
            targets: vec![make_target("SOL", 0.3), make_target("BONK", 0.3)],
            ..RebalanceConfig::default()
        };
        let err = validate_targets(&config).unwrap_err();
        assert!(err.contains("sum to"));
    }

    #[test]
    fn negative_target_fails() {
        let config = RebalanceConfig {
            targets: vec![make_target("SOL", -0.1), make_target("BONK", 1.1)],
            ..RebalanceConfig::default()
        };
        let err = validate_targets(&config).unwrap_err();
        assert!(err.contains("invalid percentage"));
    }

    #[test]
    fn max_pct_below_target_fails() {
        let mut target = make_target("SOL", 0.5);
        target.max_pct = 0.3; // max < target
        let config = RebalanceConfig {
            targets: vec![target, make_target("BONK", 0.5)],
            ..RebalanceConfig::default()
        };
        let err = validate_targets(&config).unwrap_err();
        assert!(err.contains("max_pct"));
    }

    #[test]
    fn empty_targets_fail() {
        let config = RebalanceConfig::default();
        let err = validate_targets(&config).unwrap_err();
        assert!(err.contains("sum to"));
    }

    #[test]
    fn targets_near_one_within_tolerance_pass() {
        let config = RebalanceConfig {
            targets: vec![make_target("SOL", 0.505), make_target("BONK", 0.5)],
            ..RebalanceConfig::default()
        };
        assert!(validate_targets(&config).is_ok());
    }
}
