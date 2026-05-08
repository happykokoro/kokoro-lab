pub fn brier_score(predictions: &[(f64, bool)]) -> f64 {
    if predictions.is_empty() {
        return 0.0;
    }
    let sum: f64 = predictions
        .iter()
        .map(|&(p, outcome)| {
            let o = if outcome { 1.0 } else { 0.0 };
            (p - o).powi(2)
        })
        .sum();
    sum / predictions.len() as f64
}

pub fn log_loss(predictions: &[(f64, bool)]) -> f64 {
    if predictions.is_empty() {
        return 0.0;
    }
    let sum: f64 = predictions
        .iter()
        .map(|&(p, outcome)| {
            let p = p.clamp(1e-15, 1.0 - 1e-15);
            let o = if outcome { 1.0 } else { 0.0 };
            o * p.ln() + (1.0 - o) * (1.0 - p).ln()
        })
        .sum();
    -sum / predictions.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_brier_score_perfect() {
        let preds = vec![(1.0, true), (0.0, false), (1.0, true)];
        let score = brier_score(&preds);
        assert!(
            score.abs() < 1e-15,
            "Perfect predictions should give 0.0, got {score}"
        );
    }

    #[test]
    fn test_brier_score_worst() {
        let preds = vec![(0.0, true), (1.0, false)];
        let score = brier_score(&preds);
        assert!(
            (score - 1.0).abs() < 1e-15,
            "Worst predictions should give 1.0, got {score}"
        );
    }

    #[test]
    fn test_brier_score_known_value() {
        let preds = vec![(0.8, true), (0.3, false)];
        // (0.8 - 1)^2 = 0.04, (0.3 - 0)^2 = 0.09 => mean = 0.065
        let score = brier_score(&preds);
        assert!((score - 0.065).abs() < 1e-10, "Expected 0.065, got {score}");
    }

    #[test]
    fn test_log_loss_perfect() {
        let preds = vec![(1.0, true), (0.0, false)];
        let score = log_loss(&preds);
        // With clamping, ln(1-1e-15) and ln(1-1e-15) are near 0
        assert!(
            score < 1e-10,
            "Near-perfect predictions should give ~0.0, got {score}"
        );
    }

    #[test]
    fn test_log_loss_known_value() {
        let preds = vec![(0.9, true), (0.1, false)];
        // -mean(ln(0.9) + ln(0.9)) = -ln(0.9)
        let expected = -(0.9_f64.ln());
        let score = log_loss(&preds);
        assert!(
            (score - expected).abs() < 1e-10,
            "Expected {expected}, got {score}"
        );
    }

    #[test]
    fn test_log_loss_empty() {
        let score = log_loss(&[]);
        assert!(score.abs() < 1e-15);
    }

    #[test]
    fn test_brier_score_empty() {
        let score = brier_score(&[]);
        assert!(score.abs() < 1e-15);
    }
}
