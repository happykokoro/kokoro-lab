import numpy as np


def garch_fit(
    returns: np.ndarray,
    omega: float = 1e-6,
    alpha: float = 0.1,
    beta: float = 0.85,
    max_iter: int = 100,
    lr: float = 1e-5,
) -> dict[str, float]:
    """Estimate GARCH(1,1) parameters via simple gradient ascent on log-likelihood.

    sigma_t^2 = omega + alpha * r_{t-1}^2 + beta * sigma_{t-1}^2

    Returns dict with keys: omega, alpha, beta, log_likelihood.
    """
    n = len(returns)
    if n < 3:
        raise ValueError("Need at least 3 return observations")

    best_params = {"omega": omega, "alpha": alpha, "beta": beta}
    best_ll = -np.inf

    for _ in range(max_iter):
        sigma2 = np.zeros(n)
        sigma2[0] = np.var(returns)

        for i in range(1, n):
            sigma2[i] = omega + alpha * returns[i - 1] ** 2 + beta * sigma2[i - 1]
            sigma2[i] = max(sigma2[i], 1e-12)

        ll = -0.5 * np.sum(np.log(sigma2[1:]) + returns[1:] ** 2 / sigma2[1:])

        if ll > best_ll:
            best_ll = ll
            best_params = {"omega": omega, "alpha": alpha, "beta": beta}

        # Numerical gradient
        eps = 1e-8
        for param_name, param_val in [("omega", omega), ("alpha", alpha), ("beta", beta)]:
            sigma2_plus = np.zeros(n)
            sigma2_plus[0] = np.var(returns)
            o_p, a_p, b_p = omega, alpha, beta
            if param_name == "omega":
                o_p += eps
            elif param_name == "alpha":
                a_p += eps
            else:
                b_p += eps

            for i in range(1, n):
                sigma2_plus[i] = o_p + a_p * returns[i - 1] ** 2 + b_p * sigma2_plus[i - 1]
                sigma2_plus[i] = max(sigma2_plus[i], 1e-12)

            ll_plus = -0.5 * np.sum(np.log(sigma2_plus[1:]) + returns[1:] ** 2 / sigma2_plus[1:])
            grad = (ll_plus - ll) / eps

            if param_name == "omega":
                omega = max(1e-10, omega + lr * grad)
            elif param_name == "alpha":
                alpha = np.clip(alpha + lr * grad, 1e-6, 0.999)
            else:
                beta = np.clip(beta + lr * grad, 1e-6, 0.999)

    best_params["log_likelihood"] = best_ll
    return best_params


def garch_forecast(
    returns: np.ndarray,
    omega: float,
    alpha: float,
    beta: float,
    horizon: int = 1,
) -> np.ndarray:
    """Forecast conditional variance for `horizon` steps ahead."""
    n = len(returns)
    sigma2 = np.zeros(n)
    sigma2[0] = np.var(returns)

    for i in range(1, n):
        sigma2[i] = omega + alpha * returns[i - 1] ** 2 + beta * sigma2[i - 1]

    forecasts = np.zeros(horizon)
    last_sigma2 = sigma2[-1]
    last_r2 = returns[-1] ** 2

    forecasts[0] = omega + alpha * last_r2 + beta * last_sigma2
    for h in range(1, horizon):
        forecasts[h] = omega + (alpha + beta) * forecasts[h - 1]

    return forecasts
