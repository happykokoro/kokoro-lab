use crate::types::{PortfolioConstraints, PortfolioResult};
use nalgebra::{DMatrix, DVector};

pub fn markowitz_optimize(
    expected_returns: &[f64],
    cov_matrix: &DMatrix<f64>,
    target_return: Option<f64>,
    risk_free_rate: f64,
    constraints: PortfolioConstraints,
) -> PortfolioResult {
    let n = expected_returns.len();
    let mu = DVector::from_row_slice(expected_returns);
    let is_unconstrained = constraints.min_weight <= 0.0
        && constraints.max_weight >= 1.0
        && constraints.fully_invested;

    let weights = if is_unconstrained {
        match target_return {
            None => {
                // Maximize Sharpe: w* = Σ^{-1} * (mu - rf), then normalize
                let mu_excess = &mu - DVector::from_element(n, risk_free_rate);
                let cov_inv = cov_matrix
                    .clone()
                    .try_inverse()
                    .unwrap_or_else(|| DMatrix::identity(n, n));
                let raw = &cov_inv * &mu_excess;
                let sum: f64 = raw.iter().sum();
                if sum.abs() < 1e-15 {
                    DVector::from_element(n, 1.0 / n as f64)
                } else {
                    raw / sum
                }
            }
            Some(target) => {
                // Lagrangian with two constraints: w'*mu = target, w'*1 = 1
                let cov_inv = cov_matrix
                    .clone()
                    .try_inverse()
                    .unwrap_or_else(|| DMatrix::identity(n, n));
                let ones = DVector::from_element(n, 1.0);

                let a = mu.dot(&(&cov_inv * &mu));
                let b = mu.dot(&(&cov_inv * &ones));
                let c = ones.dot(&(&cov_inv * &ones));
                let det = a * c - b * b;

                if det.abs() < 1e-15 {
                    DVector::from_element(n, 1.0 / n as f64)
                } else {
                    let lambda1 = (c * target - b) / det;
                    let lambda2 = (a - b * target) / det;
                    &cov_inv * (lambda1 * &mu + lambda2 * &ones)
                }
            }
        }
    } else {
        // Projected gradient descent
        let mu_excess = &mu - DVector::from_element(n, risk_free_rate);
        let mut w = DVector::from_element(n, 1.0 / n as f64);
        let lr = 0.001;

        for _ in 0..5000 {
            // Gradient of Sharpe-like objective: maximize w'*mu_excess - 0.5*w'*Σ*w
            let grad = &mu_excess - cov_matrix * &w;

            w += lr * &grad;

            // Project: clamp weights
            for i in 0..n {
                w[i] = w[i].clamp(constraints.min_weight, constraints.max_weight);
            }

            // Normalize if fully_invested
            if constraints.fully_invested {
                let sum: f64 = w.iter().sum();
                if sum.abs() > 1e-15 {
                    w /= sum;
                }
            }
        }

        w
    };

    let w_vec: Vec<f64> = weights.iter().cloned().collect();
    let expected_return = weights.dot(&mu);
    let vol_sq = weights.dot(&(cov_matrix * &weights));
    let volatility = vol_sq.max(0.0).sqrt();
    let sharpe_ratio = if volatility > 1e-15 {
        (expected_return - risk_free_rate) / volatility
    } else {
        0.0
    };

    PortfolioResult {
        weights: w_vec,
        expected_return,
        volatility,
        sharpe_ratio,
    }
}

pub fn efficient_frontier(
    expected_returns: &[f64],
    cov_matrix: &DMatrix<f64>,
    n_points: usize,
    risk_free_rate: f64,
) -> Vec<PortfolioResult> {
    let min_ret = expected_returns
        .iter()
        .cloned()
        .fold(f64::INFINITY, f64::min);
    let max_ret = expected_returns
        .iter()
        .cloned()
        .fold(f64::NEG_INFINITY, f64::max);

    let constraints = PortfolioConstraints {
        min_weight: -1.0,
        max_weight: 2.0,
        fully_invested: true,
    };

    let step = if n_points > 1 {
        (max_ret - min_ret) / (n_points - 1) as f64
    } else {
        0.0
    };

    (0..n_points)
        .map(|i| {
            let target = min_ret + step * i as f64;
            markowitz_optimize(
                expected_returns,
                cov_matrix,
                Some(target),
                risk_free_rate,
                constraints.clone(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_2asset_cov() -> DMatrix<f64> {
        DMatrix::from_row_slice(2, 2, &[0.04, 0.006, 0.006, 0.09])
    }

    #[test]
    fn test_markowitz_weights_sum_to_one() {
        let returns = vec![0.10, 0.15];
        let cov = make_2asset_cov();
        let constraints = PortfolioConstraints {
            min_weight: -1.0,
            max_weight: 2.0,
            fully_invested: true,
        };

        let result = markowitz_optimize(&returns, &cov, None, 0.02, constraints);
        let sum: f64 = result.weights.iter().sum();
        assert!(
            (sum - 1.0).abs() < 1e-6,
            "Weights should sum to 1.0, got {sum}"
        );
    }

    #[test]
    fn test_markowitz_positive_sharpe() {
        let returns = vec![0.10, 0.15, 0.08];
        let cov = DMatrix::from_row_slice(
            3,
            3,
            &[0.04, 0.006, 0.002, 0.006, 0.09, 0.004, 0.002, 0.004, 0.01],
        );
        let constraints = PortfolioConstraints {
            min_weight: -1.0,
            max_weight: 2.0,
            fully_invested: true,
        };

        let result = markowitz_optimize(&returns, &cov, None, 0.02, constraints);
        assert!(
            result.sharpe_ratio > 0.0,
            "Sharpe should be positive for positive excess returns, got {}",
            result.sharpe_ratio
        );
    }

    #[test]
    fn test_markowitz_target_return() {
        let returns = vec![0.10, 0.20];
        let cov = make_2asset_cov();
        let constraints = PortfolioConstraints {
            min_weight: -1.0,
            max_weight: 2.0,
            fully_invested: true,
        };

        let target = 0.15;
        let result = markowitz_optimize(&returns, &cov, Some(target), 0.02, constraints);
        assert!(
            (result.expected_return - target).abs() < 1e-6,
            "Portfolio return {} should match target {target}",
            result.expected_return
        );
    }

    #[test]
    fn test_efficient_frontier_monotonic_return() {
        let returns = vec![0.05, 0.15, 0.10];
        let cov = DMatrix::from_row_slice(
            3,
            3,
            &[0.04, 0.006, 0.002, 0.006, 0.09, 0.004, 0.002, 0.004, 0.01],
        );

        let frontier = efficient_frontier(&returns, &cov, 10, 0.02);
        assert_eq!(frontier.len(), 10);

        for i in 1..frontier.len() {
            assert!(
                frontier[i].expected_return >= frontier[i - 1].expected_return - 1e-10,
                "Frontier returns should be non-decreasing at point {i}"
            );
        }
    }

    #[test]
    fn test_constrained_markowitz() {
        let returns = vec![0.10, 0.15];
        let cov = make_2asset_cov();
        let constraints = PortfolioConstraints {
            min_weight: 0.2,
            max_weight: 0.8,
            fully_invested: true,
        };

        let result = markowitz_optimize(&returns, &cov, None, 0.02, constraints.clone());
        let sum: f64 = result.weights.iter().sum();
        assert!(
            (sum - 1.0).abs() < 1e-4,
            "Constrained weights should sum to ~1.0, got {sum}"
        );
        for (i, &w) in result.weights.iter().enumerate() {
            assert!(
                w >= constraints.min_weight - 1e-6 && w <= constraints.max_weight + 1e-6,
                "Weight {i} = {w} violates bounds [{}, {}]",
                constraints.min_weight,
                constraints.max_weight
            );
        }
    }
}
