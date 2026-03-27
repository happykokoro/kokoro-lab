from fastapi import APIRouter, Depends

from ..state import LabState
from .deps import get_state
from .models import (
    ConfidenceBreakdownResponse,
    ConfidenceComponent,
    ConvergenceEventItem,
    ConvergenceHistoryResponse,
    FilterLayerState,
    FilterStateResponse,
    HorizonPrediction,
    PredictionInternalsResponse,
)

router = APIRouter()


@router.get("/diagnostics/filter-state")
async def get_filter_state(
    state: LabState = Depends(get_state),
) -> FilterStateResponse:
    gen = state.generator
    layers = []
    for name, filt in [("fast", gen._fast), ("medium", gen._medium), ("slow", gen._slow)]:
        layers.append(
            FilterLayerState(
                name=name,
                state=[filt._state[0], filt._state[1]],
                p_matrix=list(filt._p),
                innovation=0.0,
                innovation_variance=0.0,
                gain=[0.0, 0.0],
                r_effective=filt._config.measurement_noise,
                reference_price=filt._reference_price,
                gated=False,
                inflated=False,
            )
        )
    return FilterStateResponse(
        layers=layers,
        precision_active=False,
        precision_ticks_remaining=0,
        precision_trigger=None,
    )


@router.get("/diagnostics/confidence")
async def get_confidence(
    state: LabState = Depends(get_state),
) -> ConfidenceBreakdownResponse:
    components = [
        ConfidenceComponent(name="innovation_quality", value=0.0),
        ConfidenceComponent(name="velocity_freshness", value=0.0),
        ConfidenceComponent(name="filter_agreement", value=0.0),
        ConfidenceComponent(name="uncertainty_conf", value=0.0),
        ConfidenceComponent(name="regime_clarity", value=0.0),
    ]
    return ConfidenceBreakdownResponse(
        total_confidence=0.0,
        filter_confidence=0.0,
        components=components,
    )


@router.get("/diagnostics/predictions")
async def get_prediction_diagnostics(
    state: LabState = Depends(get_state),
) -> PredictionInternalsResponse:
    return PredictionInternalsResponse(horizons=[])


@router.get("/diagnostics/convergence-history")
async def get_convergence_history(
    state: LabState = Depends(get_state),
) -> ConvergenceHistoryResponse:
    events = [
        ConvergenceEventItem(
            timestamp=e.timestamp,
            gate_name=e.gate_name,
            passed=e.passed,
            score=e.score,
            threshold=e.threshold,
        )
        for e in state.convergence_history
    ]
    return ConvergenceHistoryResponse(events=events, count=len(events))
