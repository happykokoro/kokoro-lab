from fastapi import APIRouter, Depends, HTTPException

from ..state import LabState
from .deps import get_state
from .models import (
    FactorAccuracyResponse,
    FactorSummary,
    FactorsResponse,
    ScorecardResponse,
)

router = APIRouter()


@router.get("/factors")
async def list_factors(
    state: LabState = Depends(get_state),
) -> FactorsResponse:
    factor_names = state.factors.list_factors()
    factors = []
    for name in factor_names:
        f = state.factors.get(name)
        if f is None:
            continue
        signal_count = sum(
            1 for s in state.signals.values() if s.factor_name == name
        )
        avg_conf = 0.0
        matching = [s for s in state.signals.values() if s.factor_name == name]
        if matching:
            avg_conf = sum(s.confidence for s in matching) / len(matching)
        factors.append(
            FactorSummary(
                name=name,
                enabled=True,
                role=f.role.value,
                weight=1.0,
                win_rate=0.0,
                total_pnl=0.0,
                consecutive_losses=0,
                total_signals=signal_count,
                avg_confidence=avg_conf,
            )
        )
    return FactorsResponse(factors=factors)


@router.get("/factors/{name}/scorecard")
async def factor_scorecard(
    name: str,
    state: LabState = Depends(get_state),
) -> ScorecardResponse:
    if name not in state.factors:
        raise HTTPException(status_code=404, detail="factor not found")
    signal_count = sum(
        1 for s in state.signals.values() if s.factor_name == name
    )
    matching = [s for s in state.signals.values() if s.factor_name == name]
    avg_conf = (sum(s.confidence for s in matching) / len(matching)) if matching else 0.0
    return ScorecardResponse(
        factor=name,
        total_pnl=0.0,
        win_rate=0.0,
        winning_trades=0,
        losing_trades=0,
        total_signals=signal_count,
        avg_confidence=avg_conf,
        max_consecutive_losses=0,
        best_trade_pnl=0.0,
        worst_trade_pnl=0.0,
    )


@router.get("/factors/{name}/accuracy")
async def factor_accuracy(
    name: str,
    state: LabState = Depends(get_state),
) -> FactorAccuracyResponse:
    if name not in state.factors:
        raise HTTPException(status_code=404, detail="factor not found")
    preds = [p for p in state.predictions if p.factor == name]
    correct = sum(1 for p in preds if p.correct)
    validated = [p for p in preds if p.validated]
    dir_accuracy = (correct / len(validated)) if validated else 0.0
    return FactorAccuracyResponse(
        factor=name,
        predictions_made=len(preds),
        directional_accuracy=dir_accuracy,
        mae=0.0,
        rmse=0.0,
        calibration=0.0,
        predictions_correct_direction=correct,
        predictions_within_bounds=0,
    )
