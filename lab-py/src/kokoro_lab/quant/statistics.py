import numpy as np
from scipy import stats


def hurst_exponent(series: np.ndarray, max_lag: int = 20) -> float:
    """Estimate the Hurst exponent using the R/S method.

    H < 0.5: mean-reverting, H = 0.5: random walk, H > 0.5: trending.
    """
    if len(series) < max_lag * 2:
        raise ValueError("Series too short for given max_lag")

    lags = range(2, max_lag + 1)
    rs_values = []

    for lag in lags:
        subseries = [series[i : i + lag] for i in range(0, len(series) - lag, lag)]
        rs_lag = []
        for ss in subseries:
            if len(ss) < 2:
                continue
            mean = np.mean(ss)
            deviations = np.cumsum(ss - mean)
            r = np.max(deviations) - np.min(deviations)
            s = np.std(ss, ddof=1)
            if s > 1e-12:
                rs_lag.append(r / s)
        if rs_lag:
            rs_values.append(np.mean(rs_lag))
        else:
            rs_values.append(np.nan)

    valid = [(lag, rs) for lag, rs in zip(lags, rs_values) if not np.isnan(rs) and rs > 0]
    if len(valid) < 2:
        return 0.5

    log_lags = np.log([v[0] for v in valid])
    log_rs = np.log([v[1] for v in valid])

    slope, _, _, _, _ = stats.linregress(log_lags, log_rs)
    return float(slope)


def adf_test(series: np.ndarray, max_lags: int = 1) -> dict[str, float]:
    """Augmented Dickey-Fuller test for stationarity.

    Returns dict with keys: adf_statistic, p_value.
    Uses scipy's linregress for the regression step.
    """
    n = len(series)
    if n < max_lags + 3:
        raise ValueError("Series too short for ADF test")

    dy = np.diff(series)
    y_lag = series[:-1]

    # Build regression: dy_t = alpha + beta * y_{t-1} + sum(gamma_i * dy_{t-i}) + eps
    x_vars = [y_lag[max_lags:]]
    for lag in range(1, max_lags + 1):
        x_vars.append(dy[max_lags - lag : -lag] if lag < len(dy) else dy[:1])

    y = dy[max_lags:]
    x = np.column_stack([np.ones(len(y))] + x_vars)

    # OLS
    coeffs, residuals, _, _ = np.linalg.lstsq(x, y, rcond=None)
    beta = coeffs[1]  # coefficient on y_{t-1}

    y_hat = x @ coeffs
    eps = y - y_hat
    se_beta = np.sqrt(np.sum(eps**2) / (len(y) - len(coeffs)) / np.sum((x[:, 1] - x[:, 1].mean()) ** 2))

    adf_stat = beta / se_beta if se_beta > 1e-12 else 0.0

    # Approximate p-value using MacKinnon critical values (rough interpolation)
    # For n > 100: 1% = -3.43, 5% = -2.86, 10% = -2.57
    if adf_stat < -3.43:
        p_value = 0.005
    elif adf_stat < -2.86:
        p_value = 0.03
    elif adf_stat < -2.57:
        p_value = 0.07
    elif adf_stat < -1.94:
        p_value = 0.15
    else:
        p_value = 0.5

    return {"adf_statistic": float(adf_stat), "p_value": p_value}


def kmeans(data: np.ndarray, k: int, max_iter: int = 100) -> tuple[np.ndarray, np.ndarray]:
    """Simple k-means clustering.

    Returns (labels, centroids).
    """
    n = data.shape[0]
    if data.ndim == 1:
        data = data.reshape(-1, 1)

    # Initialize centroids with k-means++
    centroids = np.zeros((k, data.shape[1]))
    idx = np.random.randint(n)
    centroids[0] = data[idx]

    for i in range(1, k):
        dists = np.min([np.sum((data - centroids[j]) ** 2, axis=1) for j in range(i)], axis=0)
        probs = dists / dists.sum()
        centroids[i] = data[np.random.choice(n, p=probs)]

    labels = np.zeros(n, dtype=int)
    for _ in range(max_iter):
        dists = np.array([np.sum((data - c) ** 2, axis=1) for c in centroids])
        new_labels = np.argmin(dists, axis=0)

        if np.array_equal(labels, new_labels):
            break
        labels = new_labels

        for j in range(k):
            mask = labels == j
            if mask.any():
                centroids[j] = data[mask].mean(axis=0)

    return labels, centroids


def autocorrelation(series: np.ndarray, max_lag: int = 20) -> np.ndarray:
    """Compute autocorrelation for lags 1..max_lag."""
    n = len(series)
    mean = np.mean(series)
    var = np.var(series)

    if var < 1e-12:
        return np.zeros(max_lag)

    acf = np.zeros(max_lag)
    for lag in range(1, max_lag + 1):
        if lag >= n:
            break
        acf[lag - 1] = np.mean((series[:n - lag] - mean) * (series[lag:] - mean)) / var

    return acf
