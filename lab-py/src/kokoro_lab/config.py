from pydantic_settings import BaseSettings, SettingsConfigDict


class LabConfig(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="LAB_")

    # Server
    port: int = 4100
    host: str = "0.0.0.0"
    redis_url: str = "redis://127.0.0.1:6379"

    # Risk overrides
    max_exposure_per_token_pct: float = 0.25
    max_trades_per_hour: int = 20
    min_confidence: float = 0.5
    approval_ttl_secs: int = 300
    slippage_pct: float = 1.0

    # Stream staleness
    stale_threshold_secs: int = 30
    dead_threshold_secs: int = 120

    # System tuning
    circuit_breaker_threshold: int = 5
    trace_capacity: int = 1000
    expert_learning_rate: float = 0.1
    backtest_workers: int = 3
    consensus_window_secs: int = 300
