use super::error::AppError;
use super::responses::{
    AdfRequest, AdfResponse, AutocorrelationRequest, AutocorrelationResponse, EwmaRequest,
    EwmaResponse, GarchRequest, GarchResponse, HurstRequest, HurstResponse, JumpDetectionRequest,
    JumpDetectionResponse, JumpEntry, KmeansRequest, KmeansResponse, LagEntry,
};
use axum::{response::IntoResponse, Json};

const MAX_SERIES_LEN: usize = 10_000;
const MAX_KMEANS_POINTS: usize = 5_000;
const MAX_K: usize = 20;
const MAX_KMEANS_ITER: usize = 500;
const MAX_KMEANS_DIM: usize = 100;

// POST /api/quant/garch
pub(crate) async fn garch_endpoint(
    Json(body): Json<GarchRequest>,
) -> Result<impl IntoResponse, AppError> {
    if body.returns.len() < 3 {
        return Err(AppError::bad_request(
            "returns must contain at least 3 observations",
        ));
    }
    if body.returns.len() > MAX_SERIES_LEN {
        return Err(AppError::bad_request(format!(
            "returns length {} exceeds maximum {MAX_SERIES_LEN}",
            body.returns.len()
        )));
    }

    // If user provides alpha/beta, use those params; otherwise fit from data.
    let model = match (body.alpha, body.beta) {
        (Some(alpha), Some(beta)) => {
            let n = body.returns.len() as f64;
            let mean = body.returns.iter().sum::<f64>() / n;
            let sample_var =
                body.returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (n - 1.0);
            let persistence = alpha + beta;
            if persistence >= 1.0 {
                return Err(AppError::bad_request("alpha + beta must be < 1.0"));
            }
            let omega = sample_var * (1.0 - persistence);
            let mut m = quant_core::timeseries::Garch11::new(omega, alpha, beta);
            for &r in &body.returns {
                m.update(r);
            }
            m
        }
        _ => quant_core::timeseries::Garch11::fit(&body.returns),
    };

    let forecast = model.forecast(10);

    Ok(Json(GarchResponse {
        omega: model.omega(),
        alpha: model.alpha(),
        beta: model.beta(),
        current_volatility: model.volatility(),
        forecast,
    }))
}

// POST /api/quant/hurst
pub(crate) async fn hurst_endpoint(
    Json(body): Json<HurstRequest>,
) -> Result<impl IntoResponse, AppError> {
    if body.series.len() < 20 {
        return Err(AppError::bad_request(
            "series must contain at least 20 observations for Hurst estimation",
        ));
    }
    if body.series.len() > MAX_SERIES_LEN {
        return Err(AppError::bad_request(format!(
            "series length {} exceeds maximum {MAX_SERIES_LEN}",
            body.series.len()
        )));
    }

    let hurst = quant_core::timeseries::hurst_exponent(&body.series);

    let interpretation = if hurst > 0.55 {
        "trending"
    } else if hurst < 0.45 {
        "mean_reverting"
    } else {
        "random_walk"
    };

    Ok(Json(HurstResponse {
        hurst,
        interpretation,
    }))
}

// POST /api/quant/ewma
pub(crate) async fn ewma_endpoint(
    Json(body): Json<EwmaRequest>,
) -> Result<impl IntoResponse, AppError> {
    if body.returns.is_empty() {
        return Err(AppError::bad_request("returns cannot be empty"));
    }
    if body.returns.len() > MAX_SERIES_LEN {
        return Err(AppError::bad_request(format!(
            "returns length {} exceeds maximum {MAX_SERIES_LEN}",
            body.returns.len()
        )));
    }

    let lambda = body.lambda.unwrap_or(0.94);
    if !(0.0..1.0).contains(&lambda) {
        return Err(AppError::bad_request("lambda must be in (0, 1)"));
    }

    let mut ewma = quant_core::timeseries::EwmaVolatility::new(lambda);
    for &r in &body.returns {
        ewma.update(r);
    }

    Ok(Json(EwmaResponse {
        volatility: ewma.volatility(),
        lambda,
    }))
}

// POST /api/quant/jump-detection
pub(crate) async fn jump_detection_endpoint(
    Json(body): Json<JumpDetectionRequest>,
) -> Result<impl IntoResponse, AppError> {
    if body.returns.len() < 3 {
        return Err(AppError::bad_request(
            "returns must contain at least 3 observations",
        ));
    }
    if body.returns.len() > MAX_SERIES_LEN {
        return Err(AppError::bad_request(format!(
            "returns length {} exceeds maximum {MAX_SERIES_LEN}",
            body.returns.len()
        )));
    }

    let threshold = body.threshold.unwrap_or(3.0);
    let jump_indices = quant_core::timeseries::detect_jumps(&body.returns, threshold);

    let jumps: Vec<JumpEntry> = jump_indices
        .into_iter()
        .map(|i| JumpEntry {
            index: i,
            return_value: body.returns[i],
        })
        .collect();

    Ok(Json(JumpDetectionResponse { jumps }))
}

// POST /api/quant/autocorrelation
pub(crate) async fn autocorrelation_endpoint(
    Json(body): Json<AutocorrelationRequest>,
) -> Result<impl IntoResponse, AppError> {
    if body.series.len() < 2 {
        return Err(AppError::bad_request(
            "series must contain at least 2 observations",
        ));
    }
    if body.series.len() > MAX_SERIES_LEN {
        return Err(AppError::bad_request(format!(
            "series length {} exceeds maximum {MAX_SERIES_LEN}",
            body.series.len()
        )));
    }

    let max_lag = body.max_lag.unwrap_or(20).min(body.series.len() - 1);

    let lags: Vec<LagEntry> = (0..=max_lag)
        .map(|lag| LagEntry {
            lag,
            acf: quant_core::timeseries::autocorrelation(&body.series, lag),
        })
        .collect();

    Ok(Json(AutocorrelationResponse { lags }))
}

// POST /api/quant/adf
pub(crate) async fn adf_endpoint(
    Json(body): Json<AdfRequest>,
) -> Result<impl IntoResponse, AppError> {
    if body.series.len() < 10 {
        return Err(AppError::bad_request(
            "series must contain at least 10 observations for ADF test",
        ));
    }
    if body.series.len() > MAX_SERIES_LEN {
        return Err(AppError::bad_request(format!(
            "series length {} exceeds maximum {MAX_SERIES_LEN}",
            body.series.len()
        )));
    }

    let (statistic, is_stationary) = quant_core::timeseries::adf_statistic(&body.series);

    Ok(Json(AdfResponse {
        statistic,
        is_stationary,
    }))
}

// POST /api/quant/kmeans
pub(crate) async fn kmeans_endpoint(
    Json(body): Json<KmeansRequest>,
) -> Result<impl IntoResponse, AppError> {
    if body.data.is_empty() {
        return Err(AppError::bad_request("data cannot be empty"));
    }
    if body.k == 0 {
        return Err(AppError::bad_request("k must be > 0"));
    }
    if body.k > MAX_K {
        return Err(AppError::bad_request(format!(
            "k={} exceeds maximum {MAX_K}",
            body.k
        )));
    }
    if body.data.len() > MAX_KMEANS_POINTS {
        return Err(AppError::bad_request(format!(
            "data length {} exceeds maximum {MAX_KMEANS_POINTS}",
            body.data.len()
        )));
    }
    let dim = body.data[0].len();
    if dim > MAX_KMEANS_DIM {
        return Err(AppError::bad_request(format!(
            "dimension {dim} exceeds maximum {MAX_KMEANS_DIM}"
        )));
    }
    if body.data.iter().any(|row| row.len() != dim) {
        return Err(AppError::bad_request(
            "all data points must have the same dimension",
        ));
    }

    let max_iter = body.max_iter.unwrap_or(100).min(MAX_KMEANS_ITER);
    let result = quant_core::clustering::kmeans(&body.data, body.k, max_iter);

    Ok(Json(KmeansResponse {
        centroids: result.centroids,
        labels: result.labels,
        inertia: result.inertia,
        iterations: result.iterations,
    }))
}
