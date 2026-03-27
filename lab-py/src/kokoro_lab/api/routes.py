from fastapi import FastAPI

from . import (
    backtest,
    chart_data,
    diagnostics,
    execution,
    factors,
    health,
    metrics,
    positions,
    predictions,
    quant,
    signals,
    strategy,
)


def register(app: FastAPI) -> None:
    app.include_router(health.router)
    app.include_router(quant.router, prefix="/api/quant", tags=["quant"])
    app.include_router(signals.router, prefix="/api", tags=["signals"])
    app.include_router(positions.router, prefix="/api", tags=["positions"])
    app.include_router(factors.router, prefix="/api", tags=["factors"])
    app.include_router(predictions.router, prefix="/api", tags=["predictions"])
    app.include_router(strategy.router, prefix="/api", tags=["strategy"])
    app.include_router(execution.router, prefix="/api", tags=["execution"])
    app.include_router(diagnostics.router, prefix="/api", tags=["diagnostics"])
    app.include_router(chart_data.router, prefix="/api", tags=["chart_data"])
    app.include_router(metrics.router, prefix="/api", tags=["metrics"])
    app.include_router(backtest.router, prefix="/api", tags=["backtest"])
