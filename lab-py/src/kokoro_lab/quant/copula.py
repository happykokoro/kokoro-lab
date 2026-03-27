import numpy as np
from scipy.stats import norm, t as t_dist


def gaussian_copula(n_samples: int, correlation_matrix: np.ndarray) -> np.ndarray:
    """Generate samples from a Gaussian copula.

    Returns uniform marginals of shape (n_samples, d).
    """
    d = correlation_matrix.shape[0]
    z = np.random.multivariate_normal(np.zeros(d), correlation_matrix, size=n_samples)
    return norm.cdf(z)


def student_t_copula(
    n_samples: int, correlation_matrix: np.ndarray, df: float = 5.0
) -> np.ndarray:
    """Generate samples from a Student-t copula.

    Returns uniform marginals of shape (n_samples, d).
    """
    d = correlation_matrix.shape[0]
    z = np.random.multivariate_normal(np.zeros(d), correlation_matrix, size=n_samples)
    chi2 = np.random.chisquare(df, size=n_samples)
    scaling = np.sqrt(df / chi2)
    t_samples = z * scaling[:, np.newaxis]
    return t_dist.cdf(t_samples, df)


def clayton_copula(n_samples: int, theta: float, d: int = 2) -> np.ndarray:
    """Generate samples from a Clayton copula (bivariate or multivariate).

    theta > 0 for positive dependence.
    Returns uniform marginals of shape (n_samples, d).
    """
    if theta <= 0:
        raise ValueError("Clayton copula requires theta > 0")

    # Marshall-Olkin algorithm
    gamma_shape = 1.0 / theta
    v = np.random.gamma(gamma_shape, 1.0, size=n_samples)
    e = np.random.exponential(1.0, size=(n_samples, d))

    # Inverse Laplace of Gamma frailty
    u = (1 + e / v[:, np.newaxis]) ** (-1.0 / theta)
    return u
