/// LMSR (Logarithmic Market Scoring Rule) cost function.
/// C(q) = b * ln(sum(exp(q_i / b)))
pub fn lmsr_cost(quantities: &[f64], b: f64) -> f64 {
    let max_q = quantities.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let sum_exp: f64 = quantities.iter().map(|q| ((q - max_q) / b).exp()).sum();
    b * (max_q / b + sum_exp.ln())
}

/// LMSR price for outcome i: p_i = exp(q_i / b) / sum(exp(q_j / b))
pub fn lmsr_price(quantities: &[f64], b: f64, outcome: usize) -> f64 {
    let max_q = quantities.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let exps: Vec<f64> = quantities.iter().map(|q| ((q - max_q) / b).exp()).collect();
    let sum: f64 = exps.iter().sum();
    exps[outcome] / sum
}

/// All LMSR prices (softmax over q/b)
pub fn lmsr_prices(quantities: &[f64], b: f64) -> Vec<f64> {
    (0..quantities.len())
        .map(|i| lmsr_price(quantities, b, i))
        .collect()
}

/// Bregman divergence D(mu || theta) for LMSR
/// D = R(mu) + C(theta) - theta . mu
/// where R(mu) = -H(mu) = sum(mu_i * ln(mu_i)) (neg entropy)
/// and C(theta) = ln(sum(exp(theta_i))) (log partition)
pub fn bregman_divergence(mu: &[f64], theta: &[f64]) -> f64 {
    assert_eq!(mu.len(), theta.len());
    let neg_entropy: f64 = mu.iter().filter(|&&m| m > 0.0).map(|&m| m * m.ln()).sum();
    let max_t = theta.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let log_partition = max_t + theta.iter().map(|t| (t - max_t).exp()).sum::<f64>().ln();
    let dot: f64 = mu.iter().zip(theta.iter()).map(|(m, t)| m * t).sum();
    neg_entropy + log_partition - dot
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lmsr_prices_sum_to_one() {
        let quantities = vec![10.0, 20.0, 15.0];
        let b = 100.0;
        let prices = lmsr_prices(&quantities, b);
        let sum: f64 = prices.iter().sum();
        assert!(
            (sum - 1.0).abs() < 1e-10,
            "Prices sum to {sum}, expected 1.0"
        );
    }

    #[test]
    fn test_lmsr_cost_increases_with_quantity() {
        let q1 = vec![10.0, 10.0];
        let q2 = vec![20.0, 10.0];
        let b = 50.0;
        assert!(lmsr_cost(&q2, b) > lmsr_cost(&q1, b));
    }

    #[test]
    fn test_bregman_divergence_non_negative() {
        let mu = vec![0.3, 0.7];
        let theta = vec![0.5, -0.5];
        let div = bregman_divergence(&mu, &theta);
        assert!(
            div >= -1e-10,
            "Bregman divergence should be non-negative, got {div}"
        );
    }
}
