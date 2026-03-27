import os

from kokoro_lab.config import LabConfig


class TestLabConfigDefaults:
    def test_default_port(self):
        config = LabConfig()
        assert config.port == 4100

    def test_default_host(self):
        config = LabConfig()
        assert config.host == "0.0.0.0"

    def test_default_redis_url(self):
        config = LabConfig()
        assert config.redis_url == "redis://127.0.0.1:6379"

    def test_default_risk_params(self):
        config = LabConfig()
        assert config.max_exposure_per_token_pct == 0.25
        assert config.max_trades_per_hour == 20
        assert config.min_confidence == 0.5
        assert config.approval_ttl_secs == 300
        assert config.slippage_pct == 1.0

    def test_default_system_tuning(self):
        config = LabConfig()
        assert config.circuit_breaker_threshold == 5
        assert config.trace_capacity == 1000
        assert config.expert_learning_rate == 0.1
        assert config.backtest_workers == 3
        assert config.consensus_window_secs == 300


class TestLabConfigEnvOverride:
    def test_port_override(self, monkeypatch):
        monkeypatch.setenv("LAB_PORT", "4200")
        config = LabConfig()
        assert config.port == 4200

    def test_redis_url_override(self, monkeypatch):
        monkeypatch.setenv("LAB_REDIS_URL", "redis://redis:6379/1")
        config = LabConfig()
        assert config.redis_url == "redis://redis:6379/1"

    def test_risk_override(self, monkeypatch):
        monkeypatch.setenv("LAB_MAX_TRADES_PER_HOUR", "50")
        monkeypatch.setenv("LAB_MIN_CONFIDENCE", "0.8")
        config = LabConfig()
        assert config.max_trades_per_hour == 50
        assert config.min_confidence == 0.8
