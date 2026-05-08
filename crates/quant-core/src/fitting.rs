use crate::types::FitResult;
use statrs::function::gamma::ln_gamma;
use std::f64::consts::PI;

fn student_t_log_likelihood(data: &[f64], df: f64, loc: f64, scale: f64) -> f64 {
    let half_dfp1 = (df + 1.0) / 2.0;
    let half_df = df / 2.0;
    let log_norm =
        ln_gamma(half_dfp1) - ln_gamma(half_df) - 0.5 * (df * PI * scale * scale).max(1e-300).ln();

    data.iter()
        .map(|&x| {
            let z = (x - loc) / scale;
            log_norm - half_dfp1 * (1.0 + z * z / df).ln()
        })
        .sum()
}

pub fn fit_student_t(data: &[f64], max_iter: usize, tol: f64) -> FitResult {
    let n = data.len() as f64;
    let mean = data.iter().sum::<f64>() / n;
    let variance = data.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0);
    let std = variance.sqrt().max(1e-10);

    // Nelder-Mead simplex in 3D: [df, loc, scale]
    let alpha = 1.0; // reflection
    let gamma = 2.0; // expansion
    let rho = 0.5; // contraction
    let sigma_shrink = 0.5; // shrink

    // Initial simplex: 4 vertices for 3 parameters
    let mut simplex: Vec<[f64; 3]> = vec![
        [5.0, mean, std],
        [8.0, mean, std],
        [5.0, mean + 0.5 * std, std],
        [5.0, mean, std * 1.5],
    ];

    let constrain = |p: &mut [f64; 3]| {
        if p[0] < 1.001 {
            p[0] = 1.001;
        }
        if p[2] < 1e-10 {
            p[2] = 1e-10;
        }
    };

    for v in simplex.iter_mut() {
        constrain(v);
    }

    let neg_ll = |p: &[f64; 3]| -> f64 { -student_t_log_likelihood(data, p[0], p[1], p[2]) };

    let mut values: Vec<f64> = simplex.iter().map(&neg_ll).collect();

    for _ in 0..max_iter {
        // Sort vertices by function value
        let mut indices: Vec<usize> = (0..4).collect();
        indices.sort_by(|&a, &b| values[a].partial_cmp(&values[b]).unwrap());
        let sorted_simplex: Vec<[f64; 3]> = indices.iter().map(|&i| simplex[i]).collect();
        let sorted_values: Vec<f64> = indices.iter().map(|&i| values[i]).collect();
        simplex = sorted_simplex;
        values = sorted_values;

        // Check convergence
        let range = values[3] - values[0];
        if range.abs() < tol {
            break;
        }

        // Centroid of all but worst
        let mut centroid = [0.0; 3];
        for v in simplex.iter().take(3) {
            for j in 0..3 {
                centroid[j] += v[j] / 3.0;
            }
        }

        // Reflect
        let mut reflected = [0.0; 3];
        for j in 0..3 {
            reflected[j] = centroid[j] + alpha * (centroid[j] - simplex[3][j]);
        }
        constrain(&mut reflected);
        let f_r = neg_ll(&reflected);

        if f_r < values[0] {
            // Expand
            let mut expanded = [0.0; 3];
            for j in 0..3 {
                expanded[j] = centroid[j] + gamma * (reflected[j] - centroid[j]);
            }
            constrain(&mut expanded);
            let f_e = neg_ll(&expanded);

            if f_e < f_r {
                simplex[3] = expanded;
                values[3] = f_e;
            } else {
                simplex[3] = reflected;
                values[3] = f_r;
            }
        } else if f_r < values[2] {
            simplex[3] = reflected;
            values[3] = f_r;
        } else {
            // Contract
            let use_reflected = f_r < values[3];
            let base = if use_reflected { reflected } else { simplex[3] };
            let f_base = if use_reflected { f_r } else { values[3] };

            let mut contracted = [0.0; 3];
            for j in 0..3 {
                contracted[j] = centroid[j] + rho * (base[j] - centroid[j]);
            }
            constrain(&mut contracted);
            let f_c = neg_ll(&contracted);

            if f_c < f_base {
                simplex[3] = contracted;
                values[3] = f_c;
            } else {
                // Shrink toward best
                let best = simplex[0];
                for i in 1..4 {
                    for j in 0..3 {
                        simplex[i][j] = best[j] + sigma_shrink * (simplex[i][j] - best[j]);
                    }
                    constrain(&mut simplex[i]);
                    values[i] = neg_ll(&simplex[i]);
                }
            }
        }
    }

    // Find best vertex
    let best_idx = values
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap())
        .unwrap()
        .0;
    let best = simplex[best_idx];
    let log_likelihood = -values[best_idx];
    let aic = 2.0 * 3.0 - 2.0 * log_likelihood;

    FitResult {
        df: best[0],
        loc: best[1],
        scale: best[2],
        log_likelihood,
        aic,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::Rng;
    use rand::SeedableRng;

    #[test]
    fn test_fit_student_t_recovers_df() {
        // Generate data from a t-distribution with df=4 using inverse CDF-like approach
        // Use normal / sqrt(chi2/df) construction
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let n = 2000;
        let true_df = 4.0;
        let true_loc = 2.0;
        let true_scale = 1.5;

        let mut data = Vec::with_capacity(n);
        for _ in 0..n {
            // Generate t-distributed sample using ratio of normal to chi-squared
            // Z ~ N(0,1), V ~ chi2(df) => Z / sqrt(V/df) ~ t(df)
            let z: f64 = {
                // Box-Muller
                let u1: f64 = rng.gen::<f64>().max(1e-15);
                let u2: f64 = rng.gen::<f64>();
                (-2.0 * u1.ln()).sqrt() * (2.0 * PI * u2).cos()
            };

            // chi-squared(df) = sum of df standard normals squared
            let mut chi2 = 0.0;
            for _ in 0..true_df as usize {
                let u1: f64 = rng.gen::<f64>().max(1e-15);
                let u2: f64 = rng.gen::<f64>();
                let normal = (-2.0 * u1.ln()).sqrt() * (2.0 * PI * u2).cos();
                chi2 += normal * normal;
            }

            let t_sample = z / (chi2 / true_df).sqrt();
            data.push(true_loc + true_scale * t_sample);
        }

        let result = fit_student_t(&data, 1000, 1e-8);

        assert!(
            (result.df - true_df).abs() < 3.0,
            "Recovered df {} should be near {true_df}",
            result.df
        );
        assert!(
            (result.loc - true_loc).abs() < 0.5,
            "Recovered loc {} should be near {true_loc}",
            result.loc
        );
        assert!(
            (result.scale - true_scale).abs() < 0.5,
            "Recovered scale {} should be near {true_scale}",
            result.scale
        );
    }

    #[test]
    fn test_fit_student_t_aic() {
        let data = vec![1.0, 2.0, 3.0, 2.5, 1.5, 2.2, 3.1, 1.8, 2.7, 2.0];
        let result = fit_student_t(&data, 500, 1e-8);
        // AIC = 2*3 - 2*LL = 6 - 2*LL
        let expected_aic = 6.0 - 2.0 * result.log_likelihood;
        assert!(
            (result.aic - expected_aic).abs() < 1e-10,
            "AIC {} should equal 6 - 2*LL = {expected_aic}",
            result.aic
        );
    }

    #[test]
    fn test_fit_student_t_positive_scale() {
        let data = vec![0.0; 50];
        let result = fit_student_t(&data, 500, 1e-8);
        assert!(
            result.scale > 0.0,
            "Scale must be positive, got {}",
            result.scale
        );
        assert!(result.df > 1.0, "df must be > 1.0, got {}", result.df);
    }
}
