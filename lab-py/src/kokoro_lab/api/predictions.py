from fastapi import APIRouter, Depends

from ..state import LabState
from .deps import get_state
from .models import (
    PredictionItem,
    PredictionResult,
    PredictionResultsResponse,
    PredictionsResponse,
)

router = APIRouter()


@router.get("/predictions")
async def list_predictions(
    state: LabState = Depends(get_state),
) -> PredictionsResponse:
    preds = state.predictions
    return PredictionsResponse(
        predictions=[
            PredictionItem(
                id=p.id,
                factor=p.factor,
                token_mint=p.token_mint,
                predicted_direction=p.predicted_direction,
                predicted_price=p.predicted_price,
                horizon_secs=p.horizon_secs,
                created_at=p.created_at,
                validated=p.validated,
                correct=p.correct,
            )
            for p in preds
        ],
        count=len(preds),
    )


@router.get("/predictions/results")
async def prediction_results(
    state: LabState = Depends(get_state),
) -> PredictionResultsResponse:
    by_factor: dict[str, list] = {}
    for p in state.predictions:
        by_factor.setdefault(p.factor, []).append(p)

    results = []
    for factor, preds in by_factor.items():
        if not preds:
            continue
        validated = [p for p in preds if p.validated]
        correct = sum(1 for p in validated if p.correct)
        dir_accuracy = (correct / len(validated)) if validated else 0.0
        results.append(
            PredictionResult(
                factor=factor,
                predictions_made=len(preds),
                directional_accuracy=dir_accuracy,
                mae=0.0,
                rmse=0.0,
                calibration=0.0,
            )
        )

    return PredictionResultsResponse(results=results, count=len(results))
