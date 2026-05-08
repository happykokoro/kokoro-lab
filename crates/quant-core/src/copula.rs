use nalgebra::DMatrix;
use rand::Rng;
use rand::SeedableRng;
use statrs::distribution::{ContinuousCDF, Normal, StudentsT as StudentsTDist};

pub trait Copula: Send + Sync {
    fn sample(&self, n: usize) -> Vec<Vec<f64>>;
    fn pdf(&self, u: &[f64]) -> f64;
    fn name(&self) -> &str;
}

/// Gaussian copula parameterized by correlation matrix
pub struct GaussianCopula {
    correlation: DMatrix<f64>,
    dim: usize,
}

impl GaussianCopula {
    pub fn new(correlation: DMatrix<f64>) -> Self {
        let dim = correlation.nrows();
        Self { correlation, dim }
    }

    /// Cholesky decomposition for sampling
    fn cholesky(&self) -> DMatrix<f64> {
        self.correlation
            .clone()
            .cholesky()
            .expect("Correlation matrix must be positive definite")
            .l()
    }
}

impl Copula for GaussianCopula {
    fn sample(&self, n: usize) -> Vec<Vec<f64>> {
        let normal = Normal::new(0.0, 1.0).unwrap();
        let chol = self.cholesky();
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);

        (0..n)
            .map(|_| {
                // Generate independent standard normals
                let z: Vec<f64> = (0..self.dim)
                    .map(|_| {
                        // Box-Muller transform
                        let u1: f64 = rng.gen::<f64>().max(1e-15);
                        let u2: f64 = rng.gen();
                        (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
                    })
                    .collect();

                // Correlate via Cholesky
                let z_vec = nalgebra::DVector::from_vec(z);
                let correlated = &chol * z_vec;

                // Transform to uniform via normal CDF
                correlated.iter().map(|&x| normal.cdf(x)).collect()
            })
            .collect()
    }

    fn pdf(&self, u: &[f64]) -> f64 {
        let normal = Normal::new(0.0, 1.0).unwrap();
        // Transform u -> z via inverse normal CDF
        let z: Vec<f64> = u
            .iter()
            .map(|&ui| {
                let clamped = ui.clamp(1e-10, 1.0 - 1e-10);
                normal.inverse_cdf(clamped)
            })
            .collect();

        let det = self.correlation.determinant();
        if det <= 0.0 {
            return 0.0;
        }

        let z_vec = nalgebra::DVector::from_vec(z.clone());
        let corr_inv = self
            .correlation
            .clone()
            .try_inverse()
            .unwrap_or_else(|| DMatrix::identity(self.dim, self.dim));
        let exponent =
            z_vec.transpose() * (&corr_inv - DMatrix::identity(self.dim, self.dim)) * &z_vec;

        det.powf(-0.5) * (-0.5 * exponent[(0, 0)]).exp()
    }

    fn name(&self) -> &str {
        "Gaussian"
    }
}

/// Student-t copula with df degrees of freedom
pub struct StudentTCopula {
    correlation: DMatrix<f64>,
    df: f64,
    dim: usize,
}

impl StudentTCopula {
    pub fn new(correlation: DMatrix<f64>, df: f64) -> Self {
        let dim = correlation.nrows();
        Self {
            correlation,
            df,
            dim,
        }
    }

    fn cholesky(&self) -> DMatrix<f64> {
        self.correlation
            .clone()
            .cholesky()
            .expect("Correlation matrix must be positive definite")
            .l()
    }
}

impl Copula for StudentTCopula {
    fn sample(&self, n: usize) -> Vec<Vec<f64>> {
        let chol = self.cholesky();
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);

        (0..n)
            .map(|_| {
                // Generate independent standard normals
                let z: Vec<f64> = (0..self.dim)
                    .map(|_| {
                        let u1: f64 = rng.gen::<f64>().max(1e-15);
                        let u2: f64 = rng.gen();
                        (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
                    })
                    .collect();

                // Chi-squared via sum of squared normals
                let chi2: f64 = (0..self.df as usize)
                    .map(|_| {
                        let u1: f64 = rng.gen::<f64>().max(1e-15);
                        let u2: f64 = rng.gen();
                        let n = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
                        n * n
                    })
                    .sum();

                let w = (self.df / chi2).sqrt();

                // Correlate and scale
                let z_vec = nalgebra::DVector::from_vec(z);
                let correlated = &chol * z_vec * w;

                // Transform to uniform via Student-t CDF approximation
                // For high df, approaches normal CDF
                let normal = Normal::new(0.0, 1.0).unwrap();
                correlated
                    .iter()
                    .map(|&x| {
                        // Student-t CDF approximation: scale by sqrt(df/(df-2)) for variance adjustment
                        let scaled = x / (self.df / (self.df - 2.0)).sqrt();
                        normal.cdf(scaled).clamp(1e-10, 1.0 - 1e-10)
                    })
                    .collect()
            })
            .collect()
    }

    fn pdf(&self, u: &[f64]) -> f64 {
        let t_dist = StudentsTDist::new(0.0, 1.0, self.df).unwrap();

        // Transform u -> t via Student-t inverse CDF
        let t: Vec<f64> = u
            .iter()
            .map(|&ui| {
                let clamped = ui.clamp(1e-10, 1.0 - 1e-10);
                t_dist.inverse_cdf(clamped)
            })
            .collect();

        let det = self.correlation.determinant();
        if det <= 0.0 {
            return 0.0;
        }

        let t_vec = nalgebra::DVector::from_vec(t.clone());
        let corr_inv = self
            .correlation
            .clone()
            .try_inverse()
            .unwrap_or_else(|| DMatrix::identity(self.dim, self.dim));
        let quad = (t_vec.transpose() * &corr_inv * &t_vec)[(0, 0)];
        let n = self.dim as f64;
        let v = self.df;

        // Student-t copula density:
        // c(u) = f_{v,R}(t_1,...,t_d) / prod_i f_v(t_i)
        // where f_{v,R} is the multivariate t density with correlation R,
        // and f_v is the univariate t density.

        // Multivariate t numerator terms (up to shared constants that cancel):
        // |R|^{-1/2} * Gamma((v+d)/2) / Gamma(v/2) * [Gamma(v/2) / Gamma((v+1)/2)]^d
        //   * (1 + quad/v)^{-(v+d)/2} / prod_i (1 + t_i^2/v)^{-(v+1)/2}
        use statrs::function::gamma::ln_gamma;
        let lg_vd2 = ln_gamma((v + n) / 2.0);
        let lg_v2 = ln_gamma(v / 2.0);
        let lg_v12 = ln_gamma((v + 1.0) / 2.0);

        let log_numerator = lg_vd2 - lg_v2 + n * (lg_v2 - lg_v12)
            - 0.5 * det.ln()
            - (v + n) / 2.0 * (1.0 + quad / v).ln();

        let log_denominator: f64 = t
            .iter()
            .map(|&ti| -(v + 1.0) / 2.0 * (1.0 + ti * ti / v).ln())
            .sum();

        (log_numerator - log_denominator).exp()
    }

    fn name(&self) -> &str {
        "StudentT"
    }
}

/// Clayton copula (lower tail dependency)
pub struct ClaytonCopula {
    theta: f64,
}

impl ClaytonCopula {
    pub fn new(theta: f64) -> Self {
        assert!(theta > 0.0, "Clayton theta must be positive");
        Self { theta }
    }

    pub fn lower_tail_dependency(&self) -> f64 {
        2.0_f64.powf(-1.0 / self.theta)
    }
}

impl Copula for ClaytonCopula {
    fn sample(&self, n: usize) -> Vec<Vec<f64>> {
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);

        (0..n)
            .map(|_| {
                // Bivariate Clayton sampling via conditional method
                let u1: f64 = rng.gen::<f64>().max(1e-10);
                let t: f64 = rng.gen::<f64>().max(1e-10);
                // Conditional inversion: u2 = (u1^(-theta) * (t^(-theta/(1+theta)) - 1) + 1)^(-1/theta)
                let u2 = (u1.powf(-self.theta) * (t.powf(-self.theta / (1.0 + self.theta)) - 1.0)
                    + 1.0)
                    .powf(-1.0 / self.theta)
                    .clamp(1e-10, 1.0 - 1e-10);
                vec![u1, u2]
            })
            .collect()
    }

    fn pdf(&self, u: &[f64]) -> f64 {
        if u.len() != 2 {
            return 0.0;
        }
        let u1 = u[0].clamp(1e-10, 1.0 - 1e-10);
        let u2 = u[1].clamp(1e-10, 1.0 - 1e-10);

        // Clayton bivariate PDF:
        // c(u1,u2) = (1+theta) * (u1*u2)^(-theta-1) * (u1^-theta + u2^-theta - 1)^(-1/theta - 2)
        let a = (1.0 + self.theta) * (u1 * u2).powf(-self.theta - 1.0);
        let b = u1.powf(-self.theta) + u2.powf(-self.theta) - 1.0;
        if b <= 0.0 {
            return 0.0;
        }
        a * b.powf(-1.0 / self.theta - 2.0)
    }

    fn name(&self) -> &str {
        "Clayton"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_copula_samples_in_unit_interval() {
        // Gaussian copula
        let corr = DMatrix::from_row_slice(2, 2, &[1.0, 0.5, 0.5, 1.0]);
        let gaussian = GaussianCopula::new(corr);
        let g_samples = gaussian.sample(1000);
        assert_eq!(g_samples.len(), 1000);
        assert_eq!(g_samples[0].len(), 2);
        for sample in &g_samples {
            for &u in sample {
                assert!(
                    (0.0..=1.0).contains(&u),
                    "Gaussian sample {u} outside [0,1]"
                );
            }
        }

        // Clayton copula
        let clayton = ClaytonCopula::new(1.0);
        let c_samples = clayton.sample(500);
        for sample in &c_samples {
            assert_eq!(sample.len(), 2);
            for &u in sample {
                assert!(u > 0.0 && u < 1.0, "Clayton sample {u} outside (0,1)");
            }
        }
    }

    #[test]
    fn test_copula_pdf_positive() {
        let corr = DMatrix::from_row_slice(2, 2, &[1.0, 0.3, 0.3, 1.0]);
        let gaussian = GaussianCopula::new(corr);
        assert!(
            gaussian.pdf(&[0.5, 0.5]) > 0.0,
            "Gaussian PDF should be positive"
        );

        let clayton = ClaytonCopula::new(1.5);
        assert!(
            clayton.pdf(&[0.3, 0.7]) > 0.0,
            "Clayton PDF should be positive"
        );
    }

    #[test]
    fn test_clayton_lower_tail_dependency() {
        let copula = ClaytonCopula::new(2.0);
        let ltd = copula.lower_tail_dependency();
        // 2^(-1/2) ≈ 0.7071
        assert!(
            (ltd - 2.0_f64.powf(-0.5)).abs() < 1e-10,
            "LTD {ltd} should be 2^(-1/2)"
        );
    }

    #[test]
    fn test_student_t_high_df_approaches_gaussian() {
        let corr = DMatrix::from_row_slice(2, 2, &[1.0, 0.5, 0.5, 1.0]);
        let gaussian = GaussianCopula::new(corr.clone());
        let student = StudentTCopula::new(corr, 100.0);

        let u = &[0.5, 0.5];
        let g_pdf = gaussian.pdf(u);
        let t_pdf = student.pdf(u);

        // At high df, the densities should be in the same ballpark
        let ratio = t_pdf / g_pdf;
        assert!(
            ratio > 0.1 && ratio < 10.0,
            "Student-t(df=100) pdf={t_pdf} should be close to Gaussian pdf={g_pdf}, ratio={ratio}"
        );
    }
}
