from fastapi import APIRouter
from pydantic import BaseModel, Field

from ..quant import black_scholes, monte_carlo, portfolio

router = APIRouter()


class MCRequest(BaseModel):
    paths: int = Field(10_000, ge=1, le=50_000)
    steps: int = Field(252, ge=1, le=2_000)
    mu: float = 0.0
    sigma: float = 0.2
    s0: float = 100.0
    antithetic: bool = True


class BSRequest(BaseModel):
    s: float
    k: float
    t: float
    r: float
    sigma: float
    option_type: str = "call"


class IVRequest(BaseModel):
    price: float
    s: float
    k: float
    t: float
    r: float
    option_type: str = "call"


class MarkowitzRequest(BaseModel):
    expected_returns: list[float]
    cov_matrix: list[list[float]]
    risk_free_rate: float = 0.0
    target_return: float | None = None


@router.post("/gbm")
async def gbm_simulate(req: MCRequest) -> dict:
    import numpy as np

    paths = monte_carlo.monte_carlo_simulate(
        paths=req.paths,
        steps=req.steps,
        mu=req.mu,
        sigma=req.sigma,
        s0=req.s0,
        antithetic=req.antithetic,
    )
    final_prices = paths[:, -1]
    return {
        "mean": float(np.mean(final_prices)),
        "std": float(np.std(final_prices)),
        "min": float(np.min(final_prices)),
        "max": float(np.max(final_prices)),
        "paths_count": len(final_prices),
    }


@router.post("/black-scholes")
async def bs_price(req: BSRequest) -> dict:
    price = black_scholes.black_scholes_price(req.s, req.k, req.t, req.r, req.sigma, req.option_type)
    d = black_scholes.delta(req.s, req.k, req.t, req.r, req.sigma, req.option_type)
    g = black_scholes.gamma(req.s, req.k, req.t, req.r, req.sigma)
    t = black_scholes.theta(req.s, req.k, req.t, req.r, req.sigma, req.option_type)
    v = black_scholes.vega(req.s, req.k, req.t, req.r, req.sigma)
    return {"price": price, "delta": d, "gamma": g, "theta": t, "vega": v}


@router.post("/implied-vol")
async def implied_vol(req: IVRequest) -> dict:
    iv = black_scholes.implied_volatility(req.price, req.s, req.k, req.t, req.r, req.option_type)
    return {"implied_volatility": iv}


@router.post("/markowitz")
async def markowitz(req: MarkowitzRequest) -> dict:
    import numpy as np

    result = portfolio.markowitz_optimize(
        expected_returns=np.array(req.expected_returns),
        cov_matrix=np.array(req.cov_matrix),
        risk_free_rate=req.risk_free_rate,
        target_return=req.target_return,
    )
    return {
        "weights": result["weights"].tolist(),
        "return": result["return"],
        "volatility": result["volatility"],
        "sharpe": result["sharpe"],
    }
