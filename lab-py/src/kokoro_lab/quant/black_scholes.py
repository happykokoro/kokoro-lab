import numpy as np
from scipy.stats import norm


def _d1(s: float, k: float, t: float, r: float, sigma: float) -> float:
    return (np.log(s / k) + (r + 0.5 * sigma**2) * t) / (sigma * np.sqrt(t))


def _d2(s: float, k: float, t: float, r: float, sigma: float) -> float:
    return _d1(s, k, t, r, sigma) - sigma * np.sqrt(t)


def black_scholes_price(
    s: float, k: float, t: float, r: float, sigma: float, option_type: str = "call"
) -> float:
    """Black-Scholes option price."""
    d1 = _d1(s, k, t, r, sigma)
    d2 = _d2(s, k, t, r, sigma)

    if option_type == "call":
        return s * norm.cdf(d1) - k * np.exp(-r * t) * norm.cdf(d2)
    elif option_type == "put":
        return k * np.exp(-r * t) * norm.cdf(-d2) - s * norm.cdf(-d1)
    else:
        raise ValueError(f"option_type must be 'call' or 'put', got '{option_type}'")


def delta(
    s: float, k: float, t: float, r: float, sigma: float, option_type: str = "call"
) -> float:
    """Option delta."""
    d1 = _d1(s, k, t, r, sigma)
    if option_type == "call":
        return float(norm.cdf(d1))
    return float(norm.cdf(d1) - 1)


def gamma(s: float, k: float, t: float, r: float, sigma: float) -> float:
    """Option gamma (same for call and put)."""
    d1 = _d1(s, k, t, r, sigma)
    return float(norm.pdf(d1) / (s * sigma * np.sqrt(t)))


def theta(
    s: float, k: float, t: float, r: float, sigma: float, option_type: str = "call"
) -> float:
    """Option theta (per year)."""
    d1 = _d1(s, k, t, r, sigma)
    d2 = _d2(s, k, t, r, sigma)
    common = -(s * norm.pdf(d1) * sigma) / (2 * np.sqrt(t))

    if option_type == "call":
        return float(common - r * k * np.exp(-r * t) * norm.cdf(d2))
    return float(common + r * k * np.exp(-r * t) * norm.cdf(-d2))


def vega(s: float, k: float, t: float, r: float, sigma: float) -> float:
    """Option vega (per 1 unit change in sigma)."""
    d1 = _d1(s, k, t, r, sigma)
    return float(s * norm.pdf(d1) * np.sqrt(t))


def implied_volatility(
    price: float,
    s: float,
    k: float,
    t: float,
    r: float,
    option_type: str = "call",
    tol: float = 1e-6,
    max_iter: int = 100,
) -> float:
    """Solve for implied volatility using Newton-Raphson."""
    sigma = 0.2  # initial guess

    for _ in range(max_iter):
        bs_price = black_scholes_price(s, k, t, r, sigma, option_type)
        v = vega(s, k, t, r, sigma)

        if v < 1e-12:
            break

        diff = bs_price - price
        if abs(diff) < tol:
            return sigma

        sigma -= diff / v
        sigma = max(sigma, 1e-6)

    return sigma
