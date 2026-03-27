import numpy as np
import pytest

from kokoro_lab.quant.black_scholes import (
    black_scholes_price,
    delta,
    gamma,
    implied_volatility,
    theta,
    vega,
)


class TestBlackScholes:
    """Test against known analytical values."""

    # Standard test params: S=100, K=100, T=1, r=5%, sigma=20%
    S, K, T, R, SIGMA = 100.0, 100.0, 1.0, 0.05, 0.20

    def test_call_price_known(self):
        price = black_scholes_price(self.S, self.K, self.T, self.R, self.SIGMA, "call")
        # Known value: ~10.4506
        np.testing.assert_allclose(price, 10.4506, atol=0.01)

    def test_put_price_known(self):
        price = black_scholes_price(self.S, self.K, self.T, self.R, self.SIGMA, "put")
        # Known value: ~5.5735
        np.testing.assert_allclose(price, 5.5735, atol=0.01)

    def test_put_call_parity(self):
        """C - P = S - K * exp(-rT)"""
        call = black_scholes_price(self.S, self.K, self.T, self.R, self.SIGMA, "call")
        put = black_scholes_price(self.S, self.K, self.T, self.R, self.SIGMA, "put")
        parity = self.S - self.K * np.exp(-self.R * self.T)
        np.testing.assert_allclose(call - put, parity, atol=1e-10)

    def test_put_call_parity_otm(self):
        """Put-call parity with OTM options."""
        s, k = 90.0, 110.0
        call = black_scholes_price(s, k, self.T, self.R, self.SIGMA, "call")
        put = black_scholes_price(s, k, self.T, self.R, self.SIGMA, "put")
        parity = s - k * np.exp(-self.R * self.T)
        np.testing.assert_allclose(call - put, parity, atol=1e-10)

    def test_invalid_option_type(self):
        with pytest.raises(ValueError, match="option_type"):
            black_scholes_price(self.S, self.K, self.T, self.R, self.SIGMA, "straddle")


class TestGreeks:
    S, K, T, R, SIGMA = 100.0, 100.0, 1.0, 0.05, 0.20

    def test_call_delta_range(self):
        d = delta(self.S, self.K, self.T, self.R, self.SIGMA, "call")
        assert 0 < d < 1

    def test_put_delta_range(self):
        d = delta(self.S, self.K, self.T, self.R, self.SIGMA, "put")
        assert -1 < d < 0

    def test_call_put_delta_relation(self):
        """Delta_call - Delta_put = 1"""
        dc = delta(self.S, self.K, self.T, self.R, self.SIGMA, "call")
        dp = delta(self.S, self.K, self.T, self.R, self.SIGMA, "put")
        np.testing.assert_allclose(dc - dp, 1.0, atol=1e-10)

    def test_gamma_positive(self):
        g = gamma(self.S, self.K, self.T, self.R, self.SIGMA)
        assert g > 0

    def test_vega_positive(self):
        v = vega(self.S, self.K, self.T, self.R, self.SIGMA)
        assert v > 0

    def test_theta_call_negative(self):
        """Call theta is typically negative (time decay)."""
        t = theta(self.S, self.K, self.T, self.R, self.SIGMA, "call")
        assert t < 0


class TestImpliedVolatility:
    S, K, T, R = 100.0, 100.0, 1.0, 0.05

    def test_roundtrip(self):
        """Price -> IV -> Price should match."""
        sigma = 0.25
        price = black_scholes_price(self.S, self.K, self.T, self.R, sigma, "call")
        iv = implied_volatility(price, self.S, self.K, self.T, self.R, "call")
        np.testing.assert_allclose(iv, sigma, atol=1e-4)

    def test_roundtrip_put(self):
        sigma = 0.30
        price = black_scholes_price(self.S, self.K, self.T, self.R, sigma, "put")
        iv = implied_volatility(price, self.S, self.K, self.T, self.R, "put")
        np.testing.assert_allclose(iv, sigma, atol=1e-4)

    def test_roundtrip_otm(self):
        sigma = 0.35
        price = black_scholes_price(80.0, 100.0, self.T, self.R, sigma, "call")
        iv = implied_volatility(price, 80.0, 100.0, self.T, self.R, "call")
        np.testing.assert_allclose(iv, sigma, atol=1e-3)
