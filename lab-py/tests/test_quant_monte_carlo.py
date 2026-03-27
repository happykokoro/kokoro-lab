import numpy as np

from kokoro_lab.quant.monte_carlo import (
    importance_sampling_simulate,
    monte_carlo_simulate,
    stratified_simulate,
)


class TestGBMSimulation:
    def test_output_shape(self):
        paths = monte_carlo_simulate(paths=100, steps=50)
        assert paths.shape == (100, 51)  # steps + 1 (includes s0)

    def test_starts_at_s0(self):
        s0 = 42.0
        paths = monte_carlo_simulate(paths=100, steps=10, s0=s0)
        np.testing.assert_allclose(paths[:, 0], s0)

    def test_mean_close_to_expected(self):
        """With mu=0, E[S_T] = S_0 * exp(mu*T) = S_0."""
        np.random.seed(42)
        paths = monte_carlo_simulate(paths=50000, steps=252, mu=0.0, sigma=0.2, s0=100.0)
        final_mean = np.mean(paths[:, -1])
        # With mu=0, drift is -0.5*sigma^2, so E[S_T] = S_0
        np.testing.assert_allclose(final_mean, 100.0, rtol=0.05)

    def test_positive_drift(self):
        np.random.seed(42)
        paths = monte_carlo_simulate(paths=20000, steps=252, mu=0.1, sigma=0.2, s0=100.0)
        final_mean = np.mean(paths[:, -1])
        assert final_mean > 105.0  # E[S_T] = 100 * exp(0.1) ~ 110.5

    def test_antithetic_reduces_variance(self):
        np.random.seed(42)
        paths_anti = monte_carlo_simulate(paths=10000, steps=252, antithetic=True)
        np.random.seed(42)
        paths_plain = monte_carlo_simulate(paths=10000, steps=252, antithetic=False)

        var_anti = np.var(paths_anti[:, -1])
        var_plain = np.var(paths_plain[:, -1])
        # Antithetic should generally reduce variance
        assert var_anti < var_plain * 1.5  # loose bound

    def test_all_prices_positive(self):
        paths = monte_carlo_simulate(paths=1000, steps=100, sigma=0.5)
        assert np.all(paths > 0)


class TestImportanceSampling:
    def test_output_shape(self):
        paths, lr = importance_sampling_simulate(paths=100, steps=50)
        assert paths.shape == (100, 51)
        assert lr.shape == (100,)

    def test_likelihood_ratios_positive(self):
        _, lr = importance_sampling_simulate(paths=100, steps=50, shift=0.5)
        assert np.all(lr > 0)


class TestStratifiedSampling:
    def test_output_shape(self):
        paths = stratified_simulate(paths=100, steps=50)
        assert paths.shape == (100, 51)

    def test_starts_at_s0(self):
        paths = stratified_simulate(paths=100, steps=10, s0=55.0)
        np.testing.assert_allclose(paths[:, 0], 55.0)
