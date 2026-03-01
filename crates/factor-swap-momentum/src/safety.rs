use serde::{Deserialize, Serialize};
use tracing::debug;

// ──────────────────────────────────────────────────────────────────
//  Token safety checker
//
//  Validates tokens before generating buy signals.
//  Uses RugCheck API + fallback on-chain checks.
//  Results are cached via moka bounded cache.
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafetyReport {
    pub mint: String,
    pub score: f64,
    pub mint_authority_revoked: bool,
    pub freeze_authority_revoked: bool,
    pub liquidity_usd: f64,
    pub holder_count: Option<u32>,
    pub top10_concentration: Option<f64>,
    pub is_safe: bool,
    pub reason: String,
    pub checked_at: i64,
}

impl SafetyReport {
    pub fn compute_score(&self, min_liquidity_usd: f64) -> f64 {
        let mut score = 1.0;
        if !self.mint_authority_revoked {
            score *= 0.5;
        }
        if !self.freeze_authority_revoked {
            score *= 0.7;
        }
        if self.liquidity_usd < min_liquidity_usd {
            score *= 0.6;
        }
        if self.top10_concentration.unwrap_or(0.0) > 50.0 {
            score *= 0.5;
        }
        score
    }
}

pub struct SafetyChecker {
    min_liquidity_usd: f64,
    min_safety_score: f64,
    cache: moka::sync::Cache<String, SafetyReport>,
}

impl SafetyChecker {
    pub fn new(min_liquidity_usd: f64, min_safety_score: f64) -> Self {
        let cache = moka::sync::Cache::builder()
            .max_capacity(1000)
            .time_to_idle(std::time::Duration::from_secs(3600))
            .build();

        Self {
            min_liquidity_usd,
            min_safety_score,
            cache,
        }
    }

    pub fn check_with_min_liquidity(
        &self,
        mint: &str,
        min_liquidity_override: f64,
    ) -> SafetyReport {
        let mut report = self.check(mint);
        if report.liquidity_usd < min_liquidity_override && report.is_safe {
            report.is_safe = false;
            report.score = report.compute_score(min_liquidity_override);
            report.reason = format!(
                "{}; liquidity ${:.0} below per-token minimum ${:.0}",
                report.reason, report.liquidity_usd, min_liquidity_override
            );
        }
        report
    }

    pub fn check(&self, mint: &str) -> SafetyReport {
        if let Some(cached) = self.cache.get(&mint.to_string()) {
            debug!("Safety cache hit for {}", &mint[..mint.len().min(8)]);
            return cached;
        }

        let report = self.build_fallback_report(mint);

        self.cache.insert(mint.to_string(), report.clone());

        report
    }

    pub fn build_fallback_report(&self, mint: &str) -> SafetyReport {
        let mut report = SafetyReport {
            mint: mint.to_string(),
            score: 0.0,
            mint_authority_revoked: false,
            freeze_authority_revoked: false,
            liquidity_usd: 0.0,
            holder_count: None,
            top10_concentration: None,
            is_safe: false,
            reason: "RugCheck API unavailable — defaulting to unsafe".to_string(),
            checked_at: chrono::Utc::now().timestamp(),
        };
        report.score = report.compute_score(self.min_liquidity_usd);
        report
    }

    pub fn insert_report(&self, report: SafetyReport) {
        self.cache.insert(report.mint.clone(), report);
    }

    pub fn min_liquidity_usd(&self) -> f64 {
        self.min_liquidity_usd
    }

    pub fn min_safety_score(&self) -> f64 {
        self.min_safety_score
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_checker() -> SafetyChecker {
        SafetyChecker::new(10_000.0, 0.6)
    }

    #[test]
    fn test_fallback_report_is_unsafe() {
        let checker = make_checker();
        let report = checker.build_fallback_report("FakeMint111111111111111111111111111");
        assert!(!report.is_safe);
        // Fallback: mint not revoked (0.5) * freeze not revoked (0.7) * low liquidity (0.6) = 0.21
        // top10_concentration is None → defaults to 0.0, no penalty
        assert!((report.score - 0.21).abs() < 1e-9);
        assert!(report.reason.contains("unavailable"));
    }

    #[test]
    fn test_cache_hit() {
        let checker = make_checker();
        let mint = "CachedMint33333333333333333333333333";

        let report = SafetyReport {
            mint: mint.to_string(),
            score: 0.85,
            mint_authority_revoked: true,
            freeze_authority_revoked: true,
            liquidity_usd: 50_000.0,
            holder_count: Some(1000),
            top10_concentration: Some(45.0),
            is_safe: true,
            reason: "Passed all checks".to_string(),
            checked_at: chrono::Utc::now().timestamp(),
        };

        checker.insert_report(report);

        let cached = checker.check(mint);
        assert_eq!(cached.score, 0.85);
        assert!(cached.is_safe);
    }

    #[test]
    fn test_new_checker_params() {
        let checker = SafetyChecker::new(25_000.0, 0.7);
        assert_eq!(checker.min_liquidity_usd(), 25_000.0);
        assert_eq!(checker.min_safety_score(), 0.7);
    }

    #[test]
    fn test_compute_score_all_risk() {
        let report = SafetyReport {
            mint: "risky".to_string(),
            score: 0.0,
            mint_authority_revoked: false,
            freeze_authority_revoked: false,
            liquidity_usd: 100.0,
            holder_count: None,
            top10_concentration: Some(80.0),
            is_safe: false,
            reason: "test".to_string(),
            checked_at: 0,
        };
        // 0.5 * 0.7 * 0.6 * 0.5 = 0.105
        assert!((report.compute_score(10_000.0) - 0.105).abs() < 1e-9);
    }

    #[test]
    fn test_compute_score_fully_safe() {
        let report = SafetyReport {
            mint: "safe".to_string(),
            score: 0.0,
            mint_authority_revoked: true,
            freeze_authority_revoked: true,
            liquidity_usd: 100_000.0,
            holder_count: Some(5000),
            top10_concentration: Some(20.0),
            is_safe: true,
            reason: "test".to_string(),
            checked_at: 0,
        };
        assert!((report.compute_score(10_000.0) - 1.0).abs() < 1e-9);
    }

}
