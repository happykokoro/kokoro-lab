use serde::{Deserialize, Serialize};

// ──────────────────────────────────────────────────────────────────
//  Nelder-Mead simplex optimizer for gradient-free parameter tuning.
//
//  Minimizes an objective function f(params) → f64 over a bounded
//  parameter space. Used to tune filter parameters by minimizing
//  prediction error (MAE/RMSE) over recent validation data.
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParamBound {
    pub name: String,
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TuningResult {
    pub best_params: Vec<f64>,
    pub best_score: f64,
    pub iterations: usize,
    pub converged: bool,
}

#[derive(Debug, Clone)]
pub struct NelderMeadConfig {
    pub max_iterations: usize,
    pub tolerance: f64,
    pub alpha: f64, // reflection
    pub gamma: f64, // expansion
    pub rho: f64,   // contraction
    pub sigma: f64, // shrink
}

impl Default for NelderMeadConfig {
    fn default() -> Self {
        Self {
            max_iterations: 200,
            tolerance: 1e-6,
            alpha: 1.0,
            gamma: 2.0,
            rho: 0.5,
            sigma: 0.5,
        }
    }
}

/// Nelder-Mead simplex optimizer.
pub struct NelderMead {
    config: NelderMeadConfig,
    bounds: Vec<ParamBound>,
}

impl NelderMead {
    pub fn new(bounds: Vec<ParamBound>, config: NelderMeadConfig) -> Self {
        Self { config, bounds }
    }

    /// Clamp a parameter vector to bounds.
    fn clamp(&self, params: &mut [f64]) {
        for (i, p) in params.iter_mut().enumerate() {
            if i < self.bounds.len() {
                *p = p.clamp(self.bounds[i].min, self.bounds[i].max);
            }
        }
    }

    /// Run optimization. `objective` should return lower = better (e.g., MAE).
    pub fn optimize<F>(&self, initial: &[f64], objective: F) -> TuningResult
    where
        F: Fn(&[f64]) -> f64,
    {
        let n = initial.len();
        if n == 0 {
            return TuningResult {
                best_params: vec![],
                best_score: f64::INFINITY,
                iterations: 0,
                converged: false,
            };
        }

        // Initialize simplex: n+1 vertices
        let mut simplex: Vec<Vec<f64>> = Vec::with_capacity(n + 1);
        simplex.push(initial.to_vec());
        for i in 0..n {
            let mut vertex = initial.to_vec();
            let step = (self.bounds[i].max - self.bounds[i].min) * 0.05;
            vertex[i] += step.max(1e-8);
            self.clamp(&mut vertex);
            simplex.push(vertex);
        }

        // Evaluate all vertices
        let mut scores: Vec<f64> = simplex
            .iter()
            .map(|v| {
                let s = objective(v);
                if s.is_finite() {
                    s
                } else {
                    f64::MAX
                }
            })
            .collect();
        let mut iterations = 0;

        for _ in 0..self.config.max_iterations {
            iterations += 1;

            // Sort by score (ascending = best first)
            let mut indices: Vec<usize> = (0..=n).collect();
            indices.sort_by(|&a, &b| {
                scores[a]
                    .partial_cmp(&scores[b])
                    .unwrap_or(std::cmp::Ordering::Equal)
            });

            let best_idx = indices[0];
            let worst_idx = indices[n];
            let second_worst_idx = indices[n - 1];

            // Check convergence: score range below tolerance
            let score_range = scores[worst_idx] - scores[best_idx];
            if score_range < self.config.tolerance {
                return TuningResult {
                    best_params: simplex[best_idx].clone(),
                    best_score: scores[best_idx],
                    iterations,
                    converged: true,
                };
            }

            // Centroid of all vertices except worst
            let mut centroid = vec![0.0; n];
            for &idx in &indices[..n] {
                for j in 0..n {
                    centroid[j] += simplex[idx][j];
                }
            }
            for c in &mut centroid {
                *c /= n as f64;
            }

            // Reflection
            let mut reflected: Vec<f64> = centroid
                .iter()
                .enumerate()
                .map(|(j, &c)| c + self.config.alpha * (c - simplex[worst_idx][j]))
                .collect();
            self.clamp(&mut reflected);
            let reflected_score = objective(&reflected);

            if reflected_score < scores[second_worst_idx] && reflected_score >= scores[best_idx] {
                // Accept reflection
                simplex[worst_idx] = reflected;
                scores[worst_idx] = reflected_score;
                continue;
            }

            if reflected_score < scores[best_idx] {
                // Try expansion
                let mut expanded: Vec<f64> = centroid
                    .iter()
                    .enumerate()
                    .map(|(j, &c)| c + self.config.gamma * (reflected[j] - c))
                    .collect();
                self.clamp(&mut expanded);
                let expanded_score = objective(&expanded);

                if expanded_score < reflected_score {
                    simplex[worst_idx] = expanded;
                    scores[worst_idx] = expanded_score;
                } else {
                    simplex[worst_idx] = reflected;
                    scores[worst_idx] = reflected_score;
                }
                continue;
            }

            // Contraction
            let mut contracted: Vec<f64> = centroid
                .iter()
                .enumerate()
                .map(|(j, &c)| c + self.config.rho * (simplex[worst_idx][j] - c))
                .collect();
            self.clamp(&mut contracted);
            let contracted_score = objective(&contracted);

            if contracted_score < scores[worst_idx] {
                simplex[worst_idx] = contracted;
                scores[worst_idx] = contracted_score;
                continue;
            }

            // Shrink: move all vertices toward best
            let best_vertex = simplex[best_idx].clone();
            for &idx in &indices[1..] {
                for (val, best) in simplex[idx].iter_mut().zip(best_vertex.iter()) {
                    *val = best + self.config.sigma * (*val - best);
                }
                self.clamp(&mut simplex[idx]);
                scores[idx] = objective(&simplex[idx]);
            }
        }

        // Return best found
        let best_idx = scores
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, _)| i)
            .unwrap_or(0);

        TuningResult {
            best_params: simplex[best_idx].clone(),
            best_score: scores[best_idx],
            iterations,
            converged: false,
        }
    }
}

/// Convenience: tune filter parameters using historical prediction errors.
///
/// `validation_errors` is a list of `(params_used, prediction_error)` pairs
/// collected from past validation cycles. Rather than re-running the full
/// filter (which would require raw price history), this fits a local quadratic
/// response surface to the observed `(params, error)` cloud and lets
/// Nelder-Mead minimize that surface.
///
/// The response surface objective for a candidate point `p` is:
///   score(p) = Σᵢ  w(p, pᵢ) · errorᵢ  /  Σᵢ w(p, pᵢ)
/// where w(p, pᵢ) = exp(−‖p − pᵢ‖² / (2σ²)) with σ = mean pairwise distance.
/// This is an inverse-distance-weighted (Nadaraya-Watson) kernel regression —
/// a well-behaved smooth approximation of the true error surface.
pub fn tune_from_validation(
    bounds: &[ParamBound],
    initial_params: &[f64],
    validation_errors: &[(Vec<f64>, f64)],
) -> TuningResult {
    if validation_errors.is_empty() || bounds.is_empty() {
        return TuningResult {
            best_params: initial_params.to_vec(),
            best_score: f64::INFINITY,
            iterations: 0,
            converged: false,
        };
    }

    // Compute bandwidth σ² as the mean squared pairwise distance (or a fixed
    // fraction of the parameter range when only one observation exists).
    let sigma_sq = {
        if validation_errors.len() == 1 {
            // Fall back to 10% of average range squared
            let range_sq: f64 = bounds
                .iter()
                .map(|b| {
                    let r = (b.max - b.min) * 0.1;
                    r * r
                })
                .sum::<f64>()
                / bounds.len() as f64;
            range_sq.max(1e-8)
        } else {
            let mut total = 0.0;
            let mut count = 0usize;
            for (i, (pi, _)) in validation_errors.iter().enumerate() {
                for (pj, _) in validation_errors.iter().skip(i + 1) {
                    let d2: f64 = pi
                        .iter()
                        .zip(pj.iter())
                        .map(|(a, b)| (a - b).powi(2))
                        .sum();
                    total += d2;
                    count += 1;
                }
            }
            if count == 0 || total == 0.0 {
                1.0
            } else {
                (total / count as f64).max(1e-8)
            }
        }
    };

    let errors = validation_errors.to_vec();
    let nm = NelderMead::new(bounds.to_vec(), NelderMeadConfig::default());

    nm.optimize(initial_params, |params| {
        // Nadaraya-Watson kernel regression: weighted mean of known errors.
        let mut weight_sum = 0.0;
        let mut weighted_error = 0.0;
        for (known_params, known_error) in &errors {
            let d2: f64 = params
                .iter()
                .zip(known_params.iter())
                .map(|(a, b)| (a - b).powi(2))
                .sum();
            let w = (-d2 / (2.0 * sigma_sq)).exp();
            weight_sum += w;
            weighted_error += w * known_error.abs();
        }
        if weight_sum < 1e-12 {
            // Candidate is far from all observations — return max error.
            errors.iter().map(|(_, e)| e.abs()).fold(0.0_f64, f64::max)
        } else {
            weighted_error / weight_sum
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_nelder_mead_minimizes_quadratic() {
        // Minimize f(x, y) = (x - 3)^2 + (y - 5)^2
        let bounds = vec![
            ParamBound {
                name: "x".into(),
                min: 0.0,
                max: 10.0,
            },
            ParamBound {
                name: "y".into(),
                min: 0.0,
                max: 10.0,
            },
        ];
        let nm = NelderMead::new(bounds, NelderMeadConfig::default());
        let result = nm.optimize(&[0.0, 0.0], |p| (p[0] - 3.0).powi(2) + (p[1] - 5.0).powi(2));

        assert!(result.converged);
        assert!((result.best_params[0] - 3.0).abs() < 0.1);
        assert!((result.best_params[1] - 5.0).abs() < 0.1);
        assert!(result.best_score < 0.01);
    }

    #[test]
    fn test_nelder_mead_respects_bounds() {
        // Minimum at (-5, -5) but bounds constrain to [0, 10]
        let bounds = vec![
            ParamBound {
                name: "x".into(),
                min: 0.0,
                max: 10.0,
            },
            ParamBound {
                name: "y".into(),
                min: 0.0,
                max: 10.0,
            },
        ];
        let nm = NelderMead::new(bounds, NelderMeadConfig::default());
        let result = nm.optimize(&[5.0, 5.0], |p| (p[0] + 5.0).powi(2) + (p[1] + 5.0).powi(2));

        // Should converge to (0, 0) — the closest feasible point
        assert!(result.best_params[0] >= 0.0);
        assert!(result.best_params[1] >= 0.0);
        assert!(result.best_params[0] < 0.5);
        assert!(result.best_params[1] < 0.5);
    }

    #[test]
    fn test_nelder_mead_1d() {
        let bounds = vec![ParamBound {
            name: "x".into(),
            min: -10.0,
            max: 10.0,
        }];
        let nm = NelderMead::new(bounds, NelderMeadConfig::default());
        let result = nm.optimize(&[0.0], |p| (p[0] - 7.0).powi(2));

        assert!((result.best_params[0] - 7.0).abs() < 0.1);
    }

    #[test]
    fn test_nelder_mead_empty_params() {
        let nm = NelderMead::new(vec![], NelderMeadConfig::default());
        let result = nm.optimize(&[], |_| 0.0);
        assert!(result.best_params.is_empty());
    }

    #[test]
    fn test_tune_from_validation_empty() {
        let result = tune_from_validation(&[], &[], &[]);
        assert!(!result.converged);
        assert!(result.best_params.is_empty());
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_rosenbrock_2d() {
        // Rosenbrock: f(x,y) = (1-x)^2 + 100*(y-x^2)^2, minimum at (1,1)
        let bounds = vec![
            ParamBound {
                name: "x".into(),
                min: -5.0,
                max: 5.0,
            },
            ParamBound {
                name: "y".into(),
                min: -5.0,
                max: 5.0,
            },
        ];
        let config = NelderMeadConfig {
            max_iterations: 1000,
            tolerance: 1e-8,
            ..Default::default()
        };
        let nm = NelderMead::new(bounds, config);
        let result = nm.optimize(&[0.0, 0.0], |p| {
            (1.0 - p[0]).powi(2) + 100.0 * (p[1] - p[0].powi(2)).powi(2)
        });

        assert!((result.best_params[0] - 1.0).abs() < 0.5);
        assert!((result.best_params[1] - 1.0).abs() < 0.5);
    }
}
