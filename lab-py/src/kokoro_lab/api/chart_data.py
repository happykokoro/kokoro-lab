from fastapi import APIRouter, Depends

from ..state import LabState
from .deps import get_state
from .models import (
    EquityCurveResponse,
    EquityPointItem,
    PriceHistoryResponse,
    PricePointItem,
)

router = APIRouter()


@router.get("/price-history")
async def get_price_history(
    state: LabState = Depends(get_state),
) -> PriceHistoryResponse:
    candles = [
        PricePointItem(
            timestamp=p.timestamp,
            open=p.open,
            high=p.high,
            low=p.low,
            close=p.close,
            volume=p.volume,
        )
        for p in state.price_history
    ]
    return PriceHistoryResponse(candles=candles)


@router.get("/equity-curve")
async def get_equity_curve(
    state: LabState = Depends(get_state),
) -> EquityCurveResponse:
    points = [
        EquityPointItem(
            timestamp=p.timestamp,
            equity=p.equity,
            pnl=p.pnl,
        )
        for p in state.equity_history
    ]
    return EquityCurveResponse(points=points)
