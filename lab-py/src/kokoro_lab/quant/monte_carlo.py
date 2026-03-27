import numpy as np


def monte_carlo_simulate(
    paths: int = 10000,
    steps: int = 252,
    mu: float = 0.0,
    sigma: float = 0.2,
    s0: float = 100.0,
    dt: float = 1 / 252,
    antithetic: bool = True,
) -> np.ndarray:
    """Geometric Brownian Motion Monte Carlo simulation.

    Returns an array of shape (paths, steps + 1) where column 0 is s0.
    When antithetic=True, half the paths use negated random draws to reduce variance.
    """
    if antithetic:
        half = paths // 2
        z = np.random.standard_normal((half, steps))
        z = np.concatenate([z, -z], axis=0)
        # If paths is odd, add one extra path
        if paths % 2 == 1:
            z = np.concatenate([z, np.random.standard_normal((1, steps))], axis=0)
    else:
        z = np.random.standard_normal((paths, steps))

    drift = (mu - 0.5 * sigma**2) * dt
    diffusion = sigma * np.sqrt(dt) * z

    log_returns = drift + diffusion
    log_prices = np.cumsum(log_returns, axis=1)
    log_prices = np.insert(log_prices, 0, 0.0, axis=1)

    return s0 * np.exp(log_prices)


def importance_sampling_simulate(
    paths: int = 10000,
    steps: int = 252,
    mu: float = 0.0,
    sigma: float = 0.2,
    s0: float = 100.0,
    dt: float = 1 / 252,
    shift: float = 0.0,
) -> tuple[np.ndarray, np.ndarray]:
    """GBM simulation with importance sampling.

    Shifts the drift by `shift` and returns (price_paths, likelihood_ratios).
    """
    z = np.random.standard_normal((paths, steps))

    drift_original = (mu - 0.5 * sigma**2) * dt
    drift_shifted = drift_original + shift * np.sqrt(dt)

    diffusion = sigma * np.sqrt(dt) * z
    log_returns = drift_shifted + diffusion

    log_prices = np.cumsum(log_returns, axis=1)
    log_prices = np.insert(log_prices, 0, 0.0, axis=1)
    price_paths = s0 * np.exp(log_prices)

    # Likelihood ratio: product over steps of p_original(z) / p_shifted(z)
    lr_per_step = np.exp(-shift * np.sqrt(dt) * z - 0.5 * shift**2 * dt)
    likelihood_ratios = np.prod(lr_per_step, axis=1)

    return price_paths, likelihood_ratios


def stratified_simulate(
    paths: int = 10000,
    steps: int = 252,
    mu: float = 0.0,
    sigma: float = 0.2,
    s0: float = 100.0,
    dt: float = 1 / 252,
) -> np.ndarray:
    """GBM simulation with stratified sampling on the first step."""
    strata = np.arange(paths) / paths
    u = strata + np.random.uniform(0, 1 / paths, size=paths)
    from scipy.stats import norm

    z_first = norm.ppf(u)

    z_rest = np.random.standard_normal((paths, steps - 1))
    z = np.column_stack([z_first, z_rest])

    drift = (mu - 0.5 * sigma**2) * dt
    diffusion = sigma * np.sqrt(dt) * z

    log_returns = drift + diffusion
    log_prices = np.cumsum(log_returns, axis=1)
    log_prices = np.insert(log_prices, 0, 0.0, axis=1)

    return s0 * np.exp(log_prices)
