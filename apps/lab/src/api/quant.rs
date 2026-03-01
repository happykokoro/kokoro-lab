use super::error::AppError;
use axum::{response::IntoResponse, Json};
use nalgebra::DMatrix;
use serde::{Deserialize, Serialize};

// ── Brier Score / Log Loss ──

#[derive(Deserialize)]
pub(crate) struct BrierRequest {
    predictions: Vec<(f64, bool)>,
}

#[derive(Serialize)]
pub(crate) struct BrierResponse {
    brier_score: f64,
    log_loss: f64,
}

pub(crate) async fn brier_score_endpoint(
    Json(body): Json<BrierRequest>,
) -> Result<impl IntoResponse, AppError> {
    if body.predictions.is_empty() {
        return Err(AppError::bad_request("predictions cannot be empty"));
    }
    let brier = quant_core::scoring::brier_score(&body.predictions);
    let ll = quant_core::scoring::log_loss(&body.predictions);
    Ok(Json(BrierResponse {
        brier_score: brier,
        log_loss: ll,
    }))
}

// ── GBM Simulation ──

#[derive(Deserialize)]
pub(crate) struct GbmRequest {
    s0: f64,
    mu: f64,
    sigma: f64,
    t: f64,
    num_paths: Option<usize>,
    num_steps: Option<usize>,
    seed: Option<u64>,
}

#[derive(Serialize)]
pub(crate) struct GbmResponse {
    mean: f64,
    std_dev: f64,
    confidence_interval: (f64, f64),
    percentiles: Vec<(f64, f64)>,
    num_paths: usize,
    sample_paths: Vec<Vec<f64>>,
}

pub(crate) async fn gbm_endpoint(
    Json(body): Json<GbmRequest>,
) -> Result<impl IntoResponse, AppError> {
    let num_paths = body.num_paths.unwrap_or(10_000);
    let num_steps = body.num_steps.unwrap_or(252);

    let result = quant_core::montecarlo::gbm_simulate(
        body.s0,
        body.mu,
        body.sigma,
        body.t,
        num_paths,
        num_steps,
        body.seed,
        true,
    );

    let sample_paths: Vec<Vec<f64>> = result
        .paths
        .unwrap_or_default()
        .into_iter()
        .take(5)
        .collect();

    Ok(Json(GbmResponse {
        mean: result.stats.mean,
        std_dev: result.stats.std_dev,
        confidence_interval: result.stats.confidence_interval,
        percentiles: result.stats.percentiles,
        num_paths: result.stats.num_paths,
        sample_paths,
    }))
}

// ── Monte Carlo Option Pricing ──

#[derive(Deserialize)]
pub(crate) struct McOptionRequest {
    s: f64,
    k: f64,
    t: f64,
    r: f64,
    sigma: f64,
    option_type: String,
    num_sims: Option<usize>,
    seed: Option<u64>,
}

#[derive(Serialize)]
pub(crate) struct McOptionResponse {
    price: f64,
    std_error: f64,
    ci_95: (f64, f64),
    bs_price: f64,
    num_sims: usize,
}

pub(crate) async fn mc_option_endpoint(
    Json(body): Json<McOptionRequest>,
) -> Result<impl IntoResponse, AppError> {
    let option_type = parse_option_type(&body.option_type)?;
    let num_sims = body.num_sims.unwrap_or(10_000);

    let result = quant_core::options::mc_option_price(
        body.s,
        body.k,
        body.t,
        body.r,
        body.sigma,
        option_type,
        num_sims,
        body.seed,
    );

    Ok(Json(McOptionResponse {
        price: result.price,
        std_error: result.std_error,
        ci_95: result.ci_95,
        bs_price: result.bs_price,
        num_sims: result.num_sims,
    }))
}

// ── Black-Scholes ──

#[derive(Deserialize)]
pub(crate) struct BsRequest {
    s: f64,
    k: f64,
    t: f64,
    r: f64,
    sigma: f64,
    option_type: String,
}

#[derive(Serialize)]
pub(crate) struct BsResponse {
    price: f64,
    delta: f64,
    gamma: f64,
    theta: f64,
    vega: f64,
    rho: f64,
}

pub(crate) async fn bs_endpoint(
    Json(body): Json<BsRequest>,
) -> Result<impl IntoResponse, AppError> {
    let option_type = parse_option_type(&body.option_type)?;

    let pricing = quant_core::options::greeks(body.s, body.k, body.t, body.r, body.sigma, option_type);

    Ok(Json(BsResponse {
        price: pricing.price,
        delta: pricing.delta,
        gamma: pricing.gamma,
        theta: pricing.theta,
        vega: pricing.vega,
        rho: pricing.rho,
    }))
}

// ── Student-t Fit ──

#[derive(Deserialize)]
pub(crate) struct FitTRequest {
    data: Vec<f64>,
    max_iter: Option<usize>,
    tol: Option<f64>,
}

#[derive(Serialize)]
pub(crate) struct FitTResponse {
    df: f64,
    loc: f64,
    scale: f64,
    log_likelihood: f64,
    aic: f64,
}

pub(crate) async fn fit_t_endpoint(
    Json(body): Json<FitTRequest>,
) -> Result<impl IntoResponse, AppError> {
    if body.data.len() < 3 {
        return Err(AppError::bad_request(
            "data must contain at least 3 observations",
        ));
    }

    let max_iter = body.max_iter.unwrap_or(100);
    let tol = body.tol.unwrap_or(1e-6);

    let result = quant_core::fitting::fit_student_t(&body.data, max_iter, tol);

    Ok(Json(FitTResponse {
        df: result.df,
        loc: result.loc,
        scale: result.scale,
        log_likelihood: result.log_likelihood,
        aic: result.aic,
    }))
}

// ── Markowitz Optimization ──

#[derive(Deserialize)]
pub(crate) struct MarkowitzRequest {
    expected_returns: Vec<f64>,
    cov_matrix: Vec<Vec<f64>>,
    target_return: Option<f64>,
    risk_free_rate: Option<f64>,
    constraints: Option<ConstraintsInput>,
}

#[derive(Deserialize)]
pub(crate) struct ConstraintsInput {
    min_weight: Option<f64>,
    max_weight: Option<f64>,
    fully_invested: Option<bool>,
}

#[derive(Serialize)]
pub(crate) struct PortfolioResponse {
    weights: Vec<f64>,
    expected_return: f64,
    volatility: f64,
    sharpe_ratio: f64,
}

pub(crate) async fn markowitz_endpoint(
    Json(body): Json<MarkowitzRequest>,
) -> Result<impl IntoResponse, AppError> {
    let n = body.expected_returns.len();
    let cov = parse_cov_matrix(&body.cov_matrix, n)?;

    let risk_free_rate = body.risk_free_rate.unwrap_or(0.02);
    let constraints = match body.constraints {
        Some(c) => quant_core::PortfolioConstraints {
            min_weight: c.min_weight.unwrap_or(0.0),
            max_weight: c.max_weight.unwrap_or(1.0),
            fully_invested: c.fully_invested.unwrap_or(true),
        },
        None => quant_core::PortfolioConstraints {
            min_weight: 0.0,
            max_weight: 1.0,
            fully_invested: true,
        },
    };

    let result = quant_core::portfolio::markowitz_optimize(
        &body.expected_returns,
        &cov,
        body.target_return,
        risk_free_rate,
        constraints,
    );

    Ok(Json(PortfolioResponse {
        weights: result.weights,
        expected_return: result.expected_return,
        volatility: result.volatility,
        sharpe_ratio: result.sharpe_ratio,
    }))
}

// ── Efficient Frontier ──

#[derive(Deserialize)]
pub(crate) struct FrontierRequest {
    expected_returns: Vec<f64>,
    cov_matrix: Vec<Vec<f64>>,
    n_points: Option<usize>,
    risk_free_rate: Option<f64>,
}

#[derive(Serialize)]
pub(crate) struct FrontierResponse {
    frontier: Vec<PortfolioResponse>,
}

pub(crate) async fn frontier_endpoint(
    Json(body): Json<FrontierRequest>,
) -> Result<impl IntoResponse, AppError> {
    let n = body.expected_returns.len();
    let cov = parse_cov_matrix(&body.cov_matrix, n)?;

    let n_points = body.n_points.unwrap_or(20);
    let risk_free_rate = body.risk_free_rate.unwrap_or(0.02);

    let results =
        quant_core::portfolio::efficient_frontier(&body.expected_returns, &cov, n_points, risk_free_rate);

    let frontier = results
        .into_iter()
        .map(|r| PortfolioResponse {
            weights: r.weights,
            expected_return: r.expected_return,
            volatility: r.volatility,
            sharpe_ratio: r.sharpe_ratio,
        })
        .collect();

    Ok(Json(FrontierResponse { frontier }))
}

// ── Copula Simulation ──

#[derive(Deserialize)]
pub(crate) struct CopulaRequest {
    copula_type: String,
    correlation: f64,
    df: Option<f64>,
    num_samples: Option<usize>,
}

#[derive(Serialize)]
pub(crate) struct CopulaResponse {
    copula_type: String,
    num_samples: usize,
    samples: Vec<Vec<f64>>,
}

pub(crate) async fn copula_endpoint(
    Json(body): Json<CopulaRequest>,
) -> Result<impl IntoResponse, AppError> {
    use quant_core::copula::{ClaytonCopula, Copula, GaussianCopula, StudentTCopula};

    let num_samples = body.num_samples.unwrap_or(1000);
    let rho = body.correlation;

    let corr_matrix = DMatrix::from_row_slice(2, 2, &[1.0, rho, rho, 1.0]);

    let samples = match body.copula_type.to_lowercase().as_str() {
        "gaussian" => {
            let copula = GaussianCopula::new(corr_matrix);
            copula.sample(num_samples)
        }
        "student_t" | "studentt" | "student-t" => {
            let df = body.df.unwrap_or(5.0);
            let copula = StudentTCopula::new(corr_matrix, df);
            copula.sample(num_samples)
        }
        "clayton" => {
            if rho <= 0.0 {
                return Err(AppError::bad_request(
                    "Clayton copula requires positive theta (correlation > 0)",
                ));
            }
            let copula = ClaytonCopula::new(rho);
            copula.sample(num_samples)
        }
        other => {
            return Err(AppError::bad_request(format!(
                "unknown copula type '{other}', expected 'gaussian', 'student_t', or 'clayton'"
            )));
        }
    };

    Ok(Json(CopulaResponse {
        copula_type: body.copula_type,
        num_samples,
        samples,
    }))
}

// ── Helpers ──

fn parse_option_type(s: &str) -> Result<quant_core::options::OptionType, AppError> {
    match s.to_lowercase().as_str() {
        "call" => Ok(quant_core::options::OptionType::Call),
        "put" => Ok(quant_core::options::OptionType::Put),
        other => Err(AppError::bad_request(format!(
            "invalid option_type '{other}', expected 'call' or 'put'"
        ))),
    }
}

fn parse_cov_matrix(rows: &[Vec<f64>], n: usize) -> Result<DMatrix<f64>, AppError> {
    if rows.len() != n {
        return Err(AppError::bad_request(format!(
            "cov_matrix must be {n}x{n}, got {} rows",
            rows.len()
        )));
    }
    let mut flat = Vec::with_capacity(n * n);
    for row in rows {
        if row.len() != n {
            return Err(AppError::bad_request(format!(
                "cov_matrix row length mismatch: expected {n}, got {}",
                row.len()
            )));
        }
        flat.extend_from_slice(row);
    }
    Ok(DMatrix::from_row_slice(n, n, &flat))
}
