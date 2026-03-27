"""Tests for all 7 core factors + composer. Verifies AlphaFactor protocol compliance."""

import time

import pytest

from kokoro_lab.factors import (
    AlphaFactor,
    AlphaSignal,
    ClusterActivityFactor,
    ComposedSignal,
    Composer,
    CompositionConfig,
    DepthQualityFactor,
    Direction,
    FactorConfig,
    FactorRegistry,
    FactorRole,
    OrderFlowFactor,
    PriceTrendFactor,
    SmartMoneyFactor,
    SwapMomentumFactor,
    WhaleFlowFactor,
    create_default_registry,
)


# ── Protocol compliance ──────────────────────────────────────────


ALL_FACTOR_CLASSES = [
    PriceTrendFactor,
    SwapMomentumFactor,
    OrderFlowFactor,
    DepthQualityFactor,
    WhaleFlowFactor,
    SmartMoneyFactor,
    ClusterActivityFactor,
]


@pytest.mark.parametrize("cls", ALL_FACTOR_CLASSES)
def test_protocol_compliance(cls):
    """Every factor must satisfy the AlphaFactor protocol."""
    factor = cls()
    assert isinstance(factor, AlphaFactor)
    assert isinstance(factor.name, str)
    assert len(factor.name) > 0
    assert isinstance(factor.role, FactorRole)
    # process must accept a dict and return AlphaSignal | None
    result = factor.process({})
    assert result is None or isinstance(result, AlphaSignal)


@pytest.mark.parametrize("cls", ALL_FACTOR_CLASSES)
def test_from_config(cls):
    """Every factor must have a from_config classmethod."""
    factor = cls.from_config({})
    assert isinstance(factor, cls)


# ── PriceTrendFactor ─────────────────────────────────────────────


class TestPriceTrend:
    def test_first_price_returns_none(self):
        factor = PriceTrendFactor(ema_period=20, threshold_pct=0.02, warmup_ticks=5)
        result = factor.process({"input_type": "price_update", "price": 100.0, "token_mint": "T1"})
        assert result is None

    def test_buy_signal_on_uptrend(self):
        factor = PriceTrendFactor(ema_period=5, threshold_pct=0.02, warmup_ticks=0)
        # Initialize
        factor.process({"input_type": "price_update", "price": 100.0, "token_mint": "T1"})
        # Feed stable prices to set EMA near 100
        for _ in range(10):
            factor.process({"input_type": "price_update", "price": 100.0, "token_mint": "T1"})
        # Big jump above EMA
        signal = factor.process({"input_type": "price_update", "price": 105.0, "token_mint": "T1"})
        assert signal is not None
        assert signal.direction == Direction.LONG

    def test_sell_signal_on_downtrend(self):
        factor = PriceTrendFactor(ema_period=5, threshold_pct=0.02, warmup_ticks=0)
        factor.process({"input_type": "price_update", "price": 100.0, "token_mint": "T1"})
        for _ in range(10):
            factor.process({"input_type": "price_update", "price": 100.0, "token_mint": "T1"})
        signal = factor.process({"input_type": "price_update", "price": 95.0, "token_mint": "T1"})
        assert signal is not None
        assert signal.direction == Direction.SHORT

    def test_no_signal_within_threshold(self):
        factor = PriceTrendFactor(ema_period=5, threshold_pct=0.05, warmup_ticks=0)
        factor.process({"input_type": "price_update", "price": 100.0, "token_mint": "T1"})
        for _ in range(10):
            factor.process({"input_type": "price_update", "price": 100.0, "token_mint": "T1"})
        signal = factor.process({"input_type": "price_update", "price": 101.0, "token_mint": "T1"})
        assert signal is None

    def test_ignores_non_price_input(self):
        factor = PriceTrendFactor()
        assert factor.process({"input_type": "swap", "price": 100.0}) is None

    def test_reset(self):
        factor = PriceTrendFactor(ema_period=5, threshold_pct=0.02, warmup_ticks=5)
        factor.process({"input_type": "price_update", "price": 100.0, "token_mint": "T1"})
        assert factor._tick_count > 0
        factor.reset()
        assert factor._tick_count == 0
        assert len(factor._ema_states) == 0

    def test_warmup(self):
        factor = PriceTrendFactor(warmup_ticks=5)
        assert not factor.warmup_complete()
        for i in range(5):
            factor.process({"input_type": "price_update", "price": 100.0 + i, "token_mint": "T1"})
        assert factor.warmup_complete()


# ── SwapMomentumFactor ───────────────────────────────────────────


class TestSwapMomentum:
    def _make_swap(self, action="Buy", amount=5.0, ts=None):
        return {
            "input_type": "swap",
            "action": action,
            "token_mint": "TargetToken",
            "amount_in": amount if action == "Buy" else amount * 1000,
            "amount_out": amount * 1000 if action == "Buy" else amount,
            "timestamp": ts or time.time(),
        }

    def test_process_buy_swap(self):
        factor = SwapMomentumFactor(min_confidence=0.0)
        signal = factor.process(self._make_swap("Buy"))
        assert signal is not None
        assert signal.direction == Direction.LONG
        assert signal.factor_name == "swap-momentum"

    def test_process_sell_swap(self):
        factor = SwapMomentumFactor(min_confidence=0.0)
        signal = factor.process(self._make_swap("Sell"))
        assert signal is not None
        assert signal.direction == Direction.SHORT

    def test_ignores_non_swap_input(self):
        factor = SwapMomentumFactor(min_confidence=0.0)
        assert factor.process({"input_type": "price_update"}) is None

    def test_warmup_tracking(self):
        factor = SwapMomentumFactor(min_confidence=0.0)
        assert not factor.warmup_complete()
        for i in range(20):
            factor.process(self._make_swap("Buy", ts=time.time() + i))
        assert factor.warmup_complete()

    def test_reset_clears_state(self):
        factor = SwapMomentumFactor(min_confidence=0.0)
        factor.process(self._make_swap("Buy"))
        assert factor._warmup_count > 0
        factor.reset()
        assert factor._warmup_count == 0
        assert len(factor._kalman_states) == 0

    def test_confidence_gate(self):
        # With high min_confidence, first swap (low Kalman confidence) is gated
        factor = SwapMomentumFactor(min_confidence=0.99)
        signal = factor.process(self._make_swap("Buy"))
        assert signal is None


# ── OrderFlowFactor ──────────────────────────────────────────────


class TestOrderFlow:
    def test_strong_buy_signal(self):
        factor = OrderFlowFactor(warmup_ticks=0)
        signal = factor.process({
            "input_type": "ofi_update",
            "normalized_ofi": 3.0,
            "token_mint": "T1",
        })
        assert signal is not None
        assert signal.direction == Direction.LONG
        assert abs(signal.confidence - 0.85) < 0.01

    def test_mild_buy_signal(self):
        factor = OrderFlowFactor(warmup_ticks=0)
        signal = factor.process({
            "input_type": "ofi_update",
            "normalized_ofi": 1.0,
            "token_mint": "T1",
        })
        assert signal is not None
        assert signal.direction == Direction.LONG
        assert abs(signal.confidence - 0.5) < 0.01

    def test_strong_sell_signal(self):
        factor = OrderFlowFactor(warmup_ticks=0)
        signal = factor.process({
            "input_type": "ofi_update",
            "normalized_ofi": -3.0,
            "token_mint": "T1",
        })
        assert signal is not None
        assert signal.direction == Direction.SHORT
        assert abs(signal.confidence - 0.85) < 0.01

    def test_neutral_produces_none(self):
        factor = OrderFlowFactor(warmup_ticks=0)
        signal = factor.process({
            "input_type": "ofi_update",
            "normalized_ofi": 0.1,
            "token_mint": "T1",
        })
        assert signal is None

    def test_warmup(self):
        factor = OrderFlowFactor(warmup_ticks=3)
        assert not factor.warmup_complete()
        for _ in range(3):
            factor.process({
                "input_type": "ofi_update",
                "normalized_ofi": 3.0,
                "token_mint": "T1",
            })
        assert factor.warmup_complete()


# ── DepthQualityFactor ───────────────────────────────────────────


class TestDepthQuality:
    def test_low_depth_score_vetoes(self):
        factor = DepthQualityFactor(warmup_ticks=0)
        signal = factor.process({
            "input_type": "depth_update",
            "depth_score": 0.1,
            "token_mint": "T1",
            "slippage_estimates": [{"trade_size_sol": 1.0, "slippage_bps": 50}],
        })
        assert signal is not None
        assert signal.direction == Direction.SHORT
        assert signal.confidence == 0.9

    def test_high_slippage_vetoes(self):
        factor = DepthQualityFactor(warmup_ticks=0)
        signal = factor.process({
            "input_type": "depth_update",
            "depth_score": 0.8,
            "token_mint": "T1",
            "slippage_estimates": [{"trade_size_sol": 1.0, "slippage_bps": 500}],
        })
        assert signal is not None
        assert signal.direction == Direction.SHORT

    def test_good_depth_passes(self):
        factor = DepthQualityFactor(warmup_ticks=0)
        signal = factor.process({
            "input_type": "depth_update",
            "depth_score": 0.8,
            "token_mint": "T1",
            "slippage_estimates": [{"trade_size_sol": 1.0, "slippage_bps": 50}],
        })
        assert signal is None

    def test_filter_role(self):
        factor = DepthQualityFactor()
        assert factor.role == FactorRole.FILTER

    def test_warmup(self):
        factor = DepthQualityFactor(warmup_ticks=3)
        assert not factor.warmup_complete()
        for _ in range(3):
            factor.process({
                "input_type": "depth_update",
                "depth_score": 0.1,
                "token_mint": "T1",
            })
        assert factor.warmup_complete()


# ── WhaleFlowFactor ──────────────────────────────────────────────


class TestWhaleFlow:
    def _make_whale_input(self, token, direction, value_usd, ts=100):
        return {
            "input_type": "custom",
            "event_type": "whale_alert",
            "token_mint": token,
            "direction": direction,
            "value_usd": value_usd,
            "timestamp": ts,
        }

    def test_ignores_non_custom_input(self):
        factor = WhaleFlowFactor()
        assert factor.process({"input_type": "price_update"}) is None

    def test_ignores_non_whale_event(self):
        factor = WhaleFlowFactor()
        assert factor.process({
            "input_type": "custom",
            "event_type": "governance",
            "token_mint": "SOL",
        }) is None

    def test_buy_signal_on_large_outflow(self):
        factor = WhaleFlowFactor(min_flow_usd=50_000, decay=0.95, warmup_ticks=0)
        signal = factor.process(self._make_whale_input("SOL", "Outflow", 200_000))
        assert signal is not None
        assert signal.direction == Direction.LONG
        assert signal.confidence >= 0.3

    def test_sell_signal_on_large_inflow(self):
        factor = WhaleFlowFactor(min_flow_usd=50_000, decay=0.95, warmup_ticks=0)
        signal = factor.process(self._make_whale_input("SOL", "Inflow", 200_000))
        assert signal is not None
        assert signal.direction == Direction.SHORT

    def test_no_signal_below_threshold(self):
        factor = WhaleFlowFactor(min_flow_usd=100_000, decay=0.95, warmup_ticks=0)
        signal = factor.process(self._make_whale_input("SOL", "Outflow", 10_000))
        assert signal is None

    def test_accumulates_multiple_events(self):
        factor = WhaleFlowFactor(min_flow_usd=100_000, decay=1.0, warmup_ticks=0)
        assert factor.process(self._make_whale_input("SOL", "Outflow", 60_000, 100)) is None
        signal = factor.process(self._make_whale_input("SOL", "Outflow", 60_000, 200))
        assert signal is not None
        assert signal.direction == Direction.LONG

    def test_opposing_flows_cancel(self):
        factor = WhaleFlowFactor(min_flow_usd=50_000, decay=1.0, warmup_ticks=0)
        factor.process(self._make_whale_input("SOL", "Outflow", 100_000, 100))
        signal = factor.process(self._make_whale_input("SOL", "Inflow", 100_000, 200))
        assert signal is None  # net = 0

    def test_reset_clears_state(self):
        factor = WhaleFlowFactor()
        factor.process(self._make_whale_input("SOL", "Outflow", 200_000))
        assert len(factor._token_flows) > 0
        factor.reset()
        assert len(factor._token_flows) == 0
        assert factor._tick_count == 0

    def test_warmup_tracking(self):
        factor = WhaleFlowFactor(min_flow_usd=50_000, warmup_ticks=3)
        assert not factor.warmup_complete()
        for i in range(3):
            factor.process(self._make_whale_input("SOL", "Outflow", 100_000, 100 + i * 100))
        assert factor.warmup_complete()


# ── SmartMoneyFactor ─────────────────────────────────────────────


class TestSmartMoney:
    def _make_sm_input(self, token, wallet, action, win_rate, ts=100):
        return {
            "input_type": "custom",
            "event_type": "smart_money",
            "token_mint": token,
            "wallet": wallet,
            "action": action,
            "wallet_win_rate": win_rate,
            "confidence": 0.8,
            "timestamp": ts,
        }

    def test_ignores_non_custom_input(self):
        factor = SmartMoneyFactor()
        assert factor.process({"input_type": "price_update"}) is None

    def test_ignores_non_smart_money_event(self):
        factor = SmartMoneyFactor()
        assert factor.process({
            "input_type": "custom",
            "event_type": "whale_alert",
            "token_mint": "SOL",
        }) is None

    def test_no_signal_with_single_wallet(self):
        factor = SmartMoneyFactor(min_wallets=2, min_consensus=0.3, decay=1.0, warmup_ticks=0)
        signal = factor.process(self._make_sm_input("SOL", "s1", "Accumulating", 0.8))
        assert signal is None

    def test_buy_signal_on_accumulation_consensus(self):
        factor = SmartMoneyFactor(min_wallets=2, min_consensus=0.3, decay=1.0, warmup_ticks=0)
        factor.process(self._make_sm_input("SOL", "s1", "Accumulating", 0.8, 100))
        signal = factor.process(self._make_sm_input("SOL", "s2", "Accumulating", 0.75, 200))
        assert signal is not None
        assert signal.direction == Direction.LONG
        assert signal.confidence >= 0.3

    def test_sell_signal_on_distribution_consensus(self):
        factor = SmartMoneyFactor(min_wallets=2, min_consensus=0.3, decay=1.0, warmup_ticks=0)
        factor.process(self._make_sm_input("SOL", "s1", "ExitPosition", 0.8, 100))
        signal = factor.process(self._make_sm_input("SOL", "s2", "Distributing", 0.7, 200))
        assert signal is not None
        assert signal.direction == Direction.SHORT

    def test_mixed_signals_cancel(self):
        factor = SmartMoneyFactor(min_wallets=2, min_consensus=0.5, decay=1.0, warmup_ticks=0)
        factor.process(self._make_sm_input("SOL", "s1", "Accumulating", 0.8, 100))
        signal = factor.process(self._make_sm_input("SOL", "s2", "ExitPosition", 0.8, 200))
        assert signal is None

    def test_tracks_per_token(self):
        factor = SmartMoneyFactor(min_wallets=2, min_consensus=0.3, decay=1.0, warmup_ticks=0)
        factor.process(self._make_sm_input("SOL", "s1", "Accumulating", 0.8, 100))
        factor.process(self._make_sm_input("SOL", "s2", "Accumulating", 0.75, 200))
        bonk_signal = factor.process(self._make_sm_input("BONK", "s1", "Accumulating", 0.8, 300))
        assert bonk_signal is None  # only 1 wallet for BONK
        assert len(factor._token_consensus) == 2

    def test_reset_clears_state(self):
        factor = SmartMoneyFactor()
        factor.process(self._make_sm_input("SOL", "s1", "Accumulating", 0.8))
        assert len(factor._token_consensus) > 0
        factor.reset()
        assert len(factor._token_consensus) == 0
        assert factor._tick_count == 0

    def test_warmup_tracking(self):
        factor = SmartMoneyFactor(min_wallets=1, min_consensus=0.1, decay=1.0, warmup_ticks=3)
        assert not factor.warmup_complete()
        for i in range(3):
            factor.process(
                self._make_sm_input("SOL", f"w{i}", "Accumulating", 0.8, i * 100)
            )
        assert factor.warmup_complete()


# ── ClusterActivityFactor ────────────────────────────────────────


class TestClusterActivity:
    def _make_cluster_input(self, action, coordination, volume, wallets):
        return {
            "input_type": "cluster_event",
            "token_mint": "T1",
            "action": action,
            "coordination_score": coordination,
            "total_volume_sol": volume,
            "participating_wallets": wallets,
        }

    def test_high_coordination_buy(self):
        factor = ClusterActivityFactor(volume_threshold_sol=1.0, warmup_ticks=0)
        signal = factor.process(self._make_cluster_input("Buy", 0.9, 10.0, 5))
        assert signal is not None
        assert signal.direction == Direction.LONG
        assert signal.confidence > 0.5

    def test_low_coordination_rejected(self):
        factor = ClusterActivityFactor(volume_threshold_sol=1.0, warmup_ticks=0)
        signal = factor.process(self._make_cluster_input("Buy", 0.3, 10.0, 5))
        assert signal is None

    def test_low_volume_rejected(self):
        factor = ClusterActivityFactor(volume_threshold_sol=5.0, warmup_ticks=0)
        signal = factor.process(self._make_cluster_input("Buy", 0.9, 2.0, 5))
        assert signal is None

    def test_sell_direction(self):
        factor = ClusterActivityFactor(volume_threshold_sol=1.0, warmup_ticks=0)
        signal = factor.process(self._make_cluster_input("Sell", 0.85, 10.0, 3))
        assert signal is not None
        assert signal.direction == Direction.SHORT

    def test_ignores_non_cluster_input(self):
        factor = ClusterActivityFactor()
        assert factor.process({"input_type": "price_update"}) is None


# ── Composer ─────────────────────────────────────────────────────


class TestComposer:
    def _make_signal(self, name, token, direction, confidence):
        return AlphaSignal(
            factor_name=name,
            token_mint=token,
            direction=direction,
            confidence=confidence,
            role=FactorRole.PRIMARY,
            timestamp=time.time(),
        )

    def _test_composer(self):
        configs = [
            FactorConfig(name="alpha", enabled=True, role=FactorRole.PRIMARY, weight=1.0),
            FactorConfig(name="beta", enabled=True, role=FactorRole.CONFIRMATION, weight=0.5),
            FactorConfig(name="gamma", enabled=True, role=FactorRole.FILTER, weight=1.0),
            FactorConfig(name="delta", enabled=True, role=FactorRole.OBSERVER, weight=1.0),
        ]
        return Composer(factor_configs=configs, composition_config=CompositionConfig())

    def test_compose_primary_only(self):
        composer = self._test_composer()
        signals = [self._make_signal("alpha", "SOL/BONK", Direction.LONG, 0.8)]
        composed, observers = composer.compose("SOL/BONK", signals)
        assert composed is not None
        assert composed.direction == Direction.LONG
        assert composed.confidence > 0.0
        assert composed.vetoed_by is None
        assert len(observers) == 0

    def test_compose_no_primary_returns_none(self):
        composer = self._test_composer()
        signals = [self._make_signal("beta", "SOL/BONK", Direction.LONG, 0.8)]
        composed, _ = composer.compose("SOL/BONK", signals)
        assert composed is None

    def test_compose_confirmation_boost(self):
        composer = self._test_composer()

        signals_no_confirm = [self._make_signal("alpha", "SOL/BONK", Direction.LONG, 0.7)]
        c1, _ = composer.compose("SOL/BONK", signals_no_confirm)

        signals_with_confirm = [
            self._make_signal("alpha", "SOL/BONK", Direction.LONG, 0.7),
            self._make_signal("beta", "SOL/BONK", Direction.LONG, 0.9),
        ]
        c2, _ = composer.compose("SOL/BONK", signals_with_confirm)

        assert c1 is not None and c2 is not None
        assert c2.confidence >= c1.confidence

    def test_compose_observers_returned_separately(self):
        composer = self._test_composer()
        signals = [
            self._make_signal("alpha", "SOL/BONK", Direction.LONG, 0.8),
            self._make_signal("delta", "SOL/BONK", Direction.LONG, 0.5),
        ]
        composed, observers = composer.compose("SOL/BONK", signals)
        assert composed is not None
        assert len(observers) == 1
        assert observers[0].factor_name == "delta"

    def test_compose_ignores_wrong_token(self):
        composer = self._test_composer()
        signals = [self._make_signal("alpha", "ETH/USDC", Direction.LONG, 0.8)]
        composed, _ = composer.compose("SOL/BONK", signals)
        assert composed is None

    def test_compose_from_config(self):
        config = {
            "factors": [
                {"name": "alpha", "enabled": True, "role": "primary", "weight": 1.0},
                {"name": "beta", "enabled": True, "role": "confirmation", "weight": 0.5},
            ],
            "composition": {"require_primary": True, "amplification_cap": 1.2},
        }
        composer = Composer.from_config(config)
        signals = [self._make_signal("alpha", "SOL", Direction.LONG, 0.8)]
        composed, _ = composer.compose("SOL", signals)
        assert composed is not None
        assert composed.direction == Direction.LONG


# ── Registry ─────────────────────────────────────────────────────


class TestRegistry:
    def test_default_registry_has_all_factors(self):
        registry = create_default_registry()
        assert len(registry) == 7
        assert "price-trend" in registry
        assert "swap-momentum" in registry
        assert "order-flow" in registry
        assert "depth-quality" in registry
        assert "whale-flow" in registry
        assert "smart-money" in registry
        assert "cluster-activity" in registry

    def test_register_and_get(self):
        registry = FactorRegistry()
        factor = PriceTrendFactor()
        registry.register(factor)
        assert registry.get("price-trend") is factor
        assert registry.get("nonexistent") is None

    def test_list_factors(self):
        registry = create_default_registry()
        names = registry.list_factors()
        assert len(names) == 7
        assert "price-trend" in names
