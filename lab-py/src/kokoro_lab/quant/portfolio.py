import numpy as np
from scipy.optimize import minimize


def markowitz_optimize(
    expected_returns: np.ndarray,
    cov_matrix: np.ndarray,
    risk_free_rate: float = 0.0,
    target_return: float | None = None,
) -> dict[str, np.ndarray | float]:
    """Mean-variance portfolio optimization.

    If target_return is None, maximizes the Sharpe ratio.
    Returns dict with keys: weights, return, volatility, sharpe.
    """
    n = len(expected_returns)

    def neg_sharpe(w: np.ndarray) -> float:
        ret = w @ expected_returns
        vol = np.sqrt(w @ cov_matrix @ w)
        return -(ret - risk_free_rate) / vol if vol > 1e-12 else 0.0

    constraints: list[dict] = [{"type": "eq", "fun": lambda w: np.sum(w) - 1.0}]
    if target_return is not None:
        constraints.append({"type": "eq", "fun": lambda w: w @ expected_returns - target_return})

    bounds = [(0.0, 1.0)] * n
    w0 = np.ones(n) / n

    if target_return is not None:
        # Minimize variance for target return
        result = minimize(
            lambda w: w @ cov_matrix @ w,
            w0,
            method="SLSQP",
            bounds=bounds,
            constraints=constraints,
        )
    else:
        result = minimize(neg_sharpe, w0, method="SLSQP", bounds=bounds, constraints=constraints)

    weights = result.x
    port_return = float(weights @ expected_returns)
    port_vol = float(np.sqrt(weights @ cov_matrix @ weights))
    sharpe = (port_return - risk_free_rate) / port_vol if port_vol > 1e-12 else 0.0

    return {
        "weights": weights,
        "return": port_return,
        "volatility": port_vol,
        "sharpe": sharpe,
    }


def efficient_frontier(
    expected_returns: np.ndarray,
    cov_matrix: np.ndarray,
    n_points: int = 50,
    risk_free_rate: float = 0.0,
) -> list[dict[str, float]]:
    """Compute the efficient frontier as a list of {return, volatility, sharpe} points."""
    min_ret = float(np.min(expected_returns))
    max_ret = float(np.max(expected_returns))
    target_returns = np.linspace(min_ret, max_ret, n_points)

    frontier = []
    for target in target_returns:
        result = markowitz_optimize(expected_returns, cov_matrix, risk_free_rate, target)
        frontier.append({
            "return": result["return"],
            "volatility": result["volatility"],
            "sharpe": result["sharpe"],
        })

    return frontier


def kelly_sizing(
    win_prob: float,
    win_return: float,
    loss_return: float,
    fraction: float = 1.0,
) -> float:
    """Kelly criterion position sizing.

    Returns optimal fraction of bankroll to bet.
    fraction < 1.0 gives fractional Kelly (more conservative).
    """
    if win_return <= 0 or loss_return >= 0:
        raise ValueError("win_return must be > 0 and loss_return must be < 0")

    b = win_return / abs(loss_return)
    kelly = (b * win_prob - (1 - win_prob)) / b

    return max(0.0, kelly * fraction)
