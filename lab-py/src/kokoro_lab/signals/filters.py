"""Signal processing filters ported from Rust dsp-filters crate.

Includes KalmanFilter, HInfinityFilter, ParticleFilter, and EMA.
All operate on scalar price series with streaming (online) updates.
"""

from __future__ import annotations

from dataclasses import dataclass, field

import numpy as np


# ---------------------------------------------------------------------------
# EMA — Exponential Moving Average
# ---------------------------------------------------------------------------


class EMA:
    """Exponential moving average with auto-initialization on first sample."""

    __slots__ = ("value", "_alpha", "_initialized")

    def __init__(self, window: int = 10) -> None:
        self._alpha = 2.0 / (max(window, 1) + 1.0)
        self.value: float = 0.0
        self._initialized = False

    @classmethod
    def from_alpha(cls, alpha: float) -> EMA:
        obj = cls.__new__(cls)
        obj._alpha = alpha
        obj.value = 0.0
        obj._initialized = False
        return obj

    def update(self, sample: float) -> float:
        if not self._initialized:
            self.value = sample
            self._initialized = True
        else:
            self.value = self._alpha * sample + (1.0 - self._alpha) * self.value
        return self.value


# ---------------------------------------------------------------------------
# KalmanFilter — Standard 2-state (position + velocity) Kalman filter
# ---------------------------------------------------------------------------


@dataclass
class KalmanState:
    price: float = 0.0
    velocity: float = 0.0
    uncertainty: float = 0.0
    ticks: int = 0


class KalmanFilter:
    """Standard 2-state Kalman filter: tracks position and velocity.

    State vector: [price, velocity].
    Observation: price only.
    """

    def __init__(
        self,
        process_noise: float = 1e-4,
        measurement_noise: float = 1e-2,
    ) -> None:
        self._state = np.array([0.0, 0.0])
        self._P = np.eye(2) * 0.01
        self._Q_scale = process_noise
        self._R = measurement_noise
        self._ticks = 0

    def update(self, measurement: float, dt: float = 1.0) -> KalmanState:
        dt = max(dt, 0.001)

        if self._ticks == 0:
            self._state[0] = measurement
            self._state[1] = 0.0
            self._ticks = 1
            return self.get_state()

        # State transition: [1, dt; 0, 1]
        F = np.array([[1.0, dt], [0.0, 1.0]])
        Q = np.array([[self._Q_scale * dt, 0.0], [0.0, self._Q_scale * dt * 0.01]])

        # Predict
        x_pred = F @ self._state
        P_pred = F @ self._P @ F.T + Q

        # Observation matrix: H = [1, 0]
        H = np.array([[1.0, 0.0]])
        S = (H @ P_pred @ H.T)[0, 0] + self._R
        if abs(S) < 1e-20:
            self._ticks += 1
            return self.get_state()

        K = (P_pred @ H.T) / S  # 2x1

        innovation = measurement - x_pred[0]
        self._state = x_pred + K.ravel() * innovation
        self._P = (np.eye(2) - K @ H) @ P_pred

        self._ticks += 1
        return self.get_state()

    def get_state(self) -> KalmanState:
        return KalmanState(
            price=self._state[0],
            velocity=self._state[1],
            uncertainty=max(self._P[0, 0], 0.0) ** 0.5,
            ticks=self._ticks,
        )

    @property
    def ticks(self) -> int:
        return self._ticks


# ---------------------------------------------------------------------------
# HInfinityFilter — Robust filter with gamma parameter
# ---------------------------------------------------------------------------


@dataclass
class HInfConfig:
    gamma: float = 1.5
    process_noise: tuple[float, float, float, float] = (1e-8, 0.0, 0.0, 1e-10)
    measurement_noise: float = 1e-8
    innovation_gate_reject: float = 4.0
    innovation_gate_inflate: float = 2.5
    inflate_factor: float = 3.0
    reference_dt: float = 60.0


@dataclass
class HInfState:
    price: float = 0.0
    velocity: float = 0.0
    uncertainty: float = 0.0
    robustness: float = 1.5
    ticks: int = 0


@dataclass
class HInfUpdateResult:
    state: HInfState = field(default_factory=HInfState)
    innovation: float = 0.0
    innovation_variance: float = 0.0
    gated: bool = False
    inflated: bool = False
    p_matrix: tuple[float, float, float, float] = (0.0, 0.0, 0.0, 0.0)
    r_effective: float = 0.0
    predicted_state: tuple[float, float] = (0.0, 0.0)
    measurement_normalized: float = 0.0
    gain: tuple[float, float] = (0.0, 0.0)
    reference_price: float = 0.0


class HInfinityFilter:
    """H-infinity robust filter with 2-state model (position + velocity).

    Operates in normalized (ratio) space internally — the first measurement
    becomes the reference price, and all internal state tracks price/ref.
    """

    def __init__(self, gamma: float = 1.5, config: HInfConfig | None = None) -> None:
        cfg = config or HInfConfig(gamma=gamma)
        self._gamma = max(cfg.gamma, 1.01)
        self._q = list(cfg.process_noise)
        self._r = cfg.measurement_noise
        self._config = cfg
        self._state = [0.0, 0.0]
        self._p = [0.01, 0.0, 0.0, 0.01]
        self._ticks = 0
        self._reference_price = 0.0
        self._reference_dt = cfg.reference_dt

    def _normalize(self, measurement: float) -> float:
        return measurement / self._reference_price

    def update(self, measurement: float, dt: float = 1.0) -> HInfState:
        dt = max(dt, 0.001)

        if self._ticks == 0:
            self._reference_price = max(measurement, 1e-12)
            self._state = [1.0, 0.0]
            self._ticks = 1
            return self.get_state()

        z_norm = self._normalize(measurement)

        x0_pred = self._state[0] + self._state[1] * dt
        x1_pred = self._state[1]

        p00, p01, p10, p11 = self._p
        pp00 = p00 + dt * p10 + dt * (p01 + dt * p11) + self._q[0] * dt
        pp01 = p01 + dt * p11 + self._q[1] * dt
        pp10 = p10 + dt * p11 + self._q[2] * dt
        pp11 = p11 + self._q[3] * dt

        gamma_sq_inv = 1.0 / (self._gamma * self._gamma)
        r_effective = self._r * max(self._reference_dt / dt, 1.0)
        s = pp00 + r_effective

        if abs(s) < 1e-20:
            self._ticks += 1
            return self.get_state()

        k0 = pp00 / s
        k1 = pp10 / s

        innovation = z_norm - x0_pred
        self._state[0] = x0_pred + k0 * innovation
        self._state[1] = x1_pred + k1 * innovation

        inflation = 1.0 + gamma_sq_inv
        self._p = [
            (1.0 - k0) * pp00 * inflation,
            (1.0 - k0) * pp01 * inflation,
            (pp10 - k1 * pp00) * inflation,
            (pp11 - k1 * pp01) * inflation,
        ]
        self._p[0] = max(self._p[0], 1e-15)
        self._p[3] = max(self._p[3], 1e-15)

        self._ticks += 1
        return self.get_state()

    def update_gated(self, measurement: float, dt: float = 1.0) -> HInfUpdateResult:
        dt = max(dt, 0.001)
        r_adapted = self._r * max(self._reference_dt / dt, 1.0)

        if self._ticks == 0:
            self._reference_price = max(measurement, 1e-12)
            self._state = [1.0, 0.0]
            self._ticks = 1
            return HInfUpdateResult(
                state=self.get_state(),
                innovation=0.0,
                innovation_variance=r_adapted,
                r_effective=r_adapted,
                predicted_state=(1.0, 0.0),
                measurement_normalized=1.0,
                reference_price=self._reference_price,
                p_matrix=tuple(self._p),  # type: ignore[arg-type]
            )

        z_norm = self._normalize(measurement)
        x0_pred = self._state[0] + self._state[1] * dt
        x1_pred = self._state[1]

        p00, p01, p10, p11 = self._p
        pp00 = p00 + dt * p10 + dt * (p01 + dt * p11) + self._q[0] * dt
        pp01 = p01 + dt * p11 + self._q[1] * dt
        pp10 = p10 + dt * p11 + self._q[2] * dt
        pp11 = p11 + self._q[3] * dt

        s = pp00 + r_adapted
        innovation = z_norm - x0_pred

        if abs(s) < 1e-20:
            self._ticks += 1
            return HInfUpdateResult(
                state=self.get_state(),
                innovation=innovation,
                innovation_variance=s,
                gated=True,
                p_matrix=tuple(self._p),  # type: ignore[arg-type]
                r_effective=r_adapted,
                predicted_state=(x0_pred, x1_pred),
                measurement_normalized=z_norm,
                reference_price=self._reference_price,
            )

        normalized_innovation = abs(innovation) / (s**0.5)

        # Gate: reject outliers
        if normalized_innovation > self._config.innovation_gate_reject:
            self._state = [x0_pred, x1_pred]
            self._p = [
                min(pp00, 1.0),
                max(-1.0, min(pp01, 1.0)),
                max(-1.0, min(pp10, 1.0)),
                min(pp11, 1.0),
            ]
            self._ticks += 1
            return HInfUpdateResult(
                state=self.get_state(),
                innovation=innovation,
                innovation_variance=s,
                gated=True,
                p_matrix=tuple(self._p),  # type: ignore[arg-type]
                r_effective=r_adapted,
                predicted_state=(x0_pred, x1_pred),
                measurement_normalized=z_norm,
                reference_price=self._reference_price,
            )

        # Inflate for moderate outliers
        inflated = False
        effective_r = r_adapted
        if normalized_innovation > self._config.innovation_gate_inflate:
            effective_r = r_adapted * self._config.inflate_factor
            inflated = True

        s_eff = pp00 + effective_r
        if abs(s_eff) < 1e-20:
            self._ticks += 1
            return HInfUpdateResult(
                state=self.get_state(),
                innovation=innovation,
                innovation_variance=s,
                inflated=inflated,
                p_matrix=tuple(self._p),  # type: ignore[arg-type]
                r_effective=effective_r,
                predicted_state=(x0_pred, x1_pred),
                measurement_normalized=z_norm,
                reference_price=self._reference_price,
            )

        gamma_sq_inv = 1.0 / (self._gamma * self._gamma)
        k0 = pp00 / s_eff
        k1 = pp10 / s_eff

        self._state[0] = x0_pred + k0 * innovation
        self._state[1] = x1_pred + k1 * innovation

        p_inflation = 1.0 + gamma_sq_inv
        self._p = [
            (1.0 - k0) * pp00 * p_inflation,
            (1.0 - k0) * pp01 * p_inflation,
            (pp10 - k1 * pp00) * p_inflation,
            (pp11 - k1 * pp01) * p_inflation,
        ]
        self._p[0] = max(self._p[0], 1e-15)
        self._p[3] = max(self._p[3], 1e-15)

        self._ticks += 1
        return HInfUpdateResult(
            state=self.get_state(),
            innovation=innovation,
            innovation_variance=s,
            inflated=inflated,
            p_matrix=tuple(self._p),  # type: ignore[arg-type]
            r_effective=effective_r,
            predicted_state=(x0_pred, x1_pred),
            measurement_normalized=z_norm,
            gain=(k0, k1),
            reference_price=self._reference_price,
        )

    def get_state(self) -> HInfState:
        ref_p = max(self._reference_price, 1e-12)
        return HInfState(
            price=self._state[0] * ref_p,
            velocity=self._state[1] * ref_p,
            uncertainty=(self._p[0] ** 0.5) * ref_p,
            robustness=self._gamma,
            ticks=self._ticks,
        )

    def scale_velocity(self, factor: float) -> None:
        self._state[1] *= factor

    def inflate_velocity_covariance(self, factor: float) -> None:
        self._p[3] *= factor

    def scale_measurement_noise(self, factor: float) -> None:
        self._r = max(self._r * factor, self._config.measurement_noise * 0.1)

    def restore_measurement_noise(self) -> None:
        self._r = self._config.measurement_noise

    def restore_velocity_covariance(self) -> None:
        self._p[3] = self._config.process_noise[3] * 100.0

    def reset(self) -> None:
        self._state = [0.0, 0.0]
        self._p = [0.01, 0.0, 0.0, 0.01]
        self._ticks = 0
        self._reference_price = 0.0

    @property
    def ticks(self) -> int:
        return self._ticks

    @property
    def reference_price(self) -> float:
        return self._reference_price


# ---------------------------------------------------------------------------
# ParticleFilter — Sequential Monte Carlo with resampling
# ---------------------------------------------------------------------------


class ParticleFilter:
    """Particle filter with regime-aware state transition model.

    Tracks price and velocity with optional regime switching
    (trending vs ranging). Uses adaptive measurement variance
    scaled by reference price level.
    """

    def __init__(
        self,
        initial_price: float,
        num_particles: int = 1000,
        price_noise: float = 0.002,
        velocity_noise: float = 0.001,
        measurement_var: float = 0.002,
    ) -> None:
        self._num_particles = num_particles
        self._measurement_var = measurement_var
        self._reference_price = initial_price
        self._ticks = 0

        rng = np.random.default_rng()
        # Particle states: columns [price, velocity, regime]
        # regime: 0=trending, 1=ranging
        self._prices = initial_price * (
            1.0 + rng.uniform(-price_noise, price_noise, num_particles)
        )
        self._velocities = initial_price * rng.uniform(
            -velocity_noise, velocity_noise, num_particles
        )
        self._regimes = rng.choice([0, 1], size=num_particles)
        self._weights = np.full(num_particles, 1.0 / num_particles)
        self._rng = rng

    def update(self, measurement: float, dt: float = 1.0) -> dict:
        dt = max(dt, 0.001)
        rng = self._rng
        n = self._num_particles

        # Track reference price
        self._reference_price = 0.99 * self._reference_price + 0.01 * measurement

        price_scale = max(abs(measurement), 1.0)

        # Transition model
        trending = self._regimes == 0
        ranging = ~trending

        # Trending particles
        noise_t = rng.uniform(-1.0, 1.0, n) * price_scale * 0.0002
        new_prices = np.where(
            trending,
            self._prices + self._velocities * dt + noise_t,
            self._prices,
        )
        vel_noise_t = rng.uniform(-1.0, 1.0, n) * price_scale * 0.00002
        new_velocities = np.where(
            trending,
            self._velocities * 0.99 + vel_noise_t,
            self._velocities,
        )

        # Ranging particles: mean-revert to measurement
        mean_rev = 0.1
        new_prices = np.where(
            ranging,
            self._prices + mean_rev * (measurement - self._prices) * dt,
            new_prices,
        )
        new_velocities = np.where(
            ranging,
            -mean_rev * (self._prices - measurement),
            new_velocities,
        )

        # Regime switching (5% chance)
        switch = rng.random(n) < 0.05
        new_regimes = np.where(switch, 1 - self._regimes, self._regimes)

        self._prices = new_prices
        self._velocities = new_velocities
        self._regimes = new_regimes

        # Weight update (Gaussian likelihood)
        adaptive_var = (self._reference_price * self._measurement_var) ** 2
        errors = measurement - self._prices
        self._weights = np.exp(-errors**2 / (2.0 * adaptive_var))

        total = self._weights.sum()
        if total > 0:
            self._weights /= total
        else:
            self._weights[:] = 1.0 / n

        # Effective sample size
        ess = 1.0 / (self._weights**2).sum()
        if ess < n / 2.0:
            self._resample()

        self._ticks += 1
        return self._estimate()

    def _resample(self) -> None:
        n = self._num_particles
        cumsum = np.cumsum(self._weights)
        cumsum[-1] = 1.0  # ensure exact sum
        indices = np.searchsorted(cumsum, self._rng.random(n))
        indices = np.clip(indices, 0, n - 1)
        self._prices = self._prices[indices].copy()
        self._velocities = self._velocities[indices].copy()
        self._regimes = self._regimes[indices].copy()
        self._weights[:] = 1.0 / n

    def _estimate(self) -> dict:
        price_mean = float(np.sum(self._prices * self._weights))
        price_var = float(np.sum((self._prices - price_mean) ** 2 * self._weights))
        trending_prob = float(np.sum(self._weights[self._regimes == 0]))
        ranging_prob = float(np.sum(self._weights[self._regimes == 1]))
        regime = "trending" if trending_prob > ranging_prob else "ranging"
        return {
            "price_mean": price_mean,
            "price_std": price_var**0.5,
            "trending_probability": trending_prob,
            "ranging_probability": ranging_prob,
            "regime": regime,
        }

    @property
    def ticks(self) -> int:
        return self._ticks
