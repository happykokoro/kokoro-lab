from fastapi import APIRouter, Depends

from ..state import LabState
from .deps import get_state
from .models import (
    BacktestJobItem,
    BacktestJobsResponse,
    BacktestSubmitRequest,
    BacktestSubmitResponse,
    ScenarioInfo,
    ScenariosResponse,
)

router = APIRouter()

SCENARIOS = [
    ScenarioInfo(
        name="crash",
        default_steps=120,
        description="Ramp up 25% then crash 60% — tests drawdown handling",
    ),
    ScenarioInfo(
        name="ramp",
        default_steps=120,
        description="Steady 150% uptrend — tests trend-following factors",
    ),
    ScenarioInfo(
        name="sideways",
        default_steps=120,
        description="Oscillating +/-5% — tests mean-reversion and noise filtering",
    ),
]


@router.get("/backtest/scenarios")
async def list_scenarios() -> ScenariosResponse:
    return ScenariosResponse(scenarios=SCENARIOS)


@router.post("/backtest/submit")
async def submit_backtest(
    req: BacktestSubmitRequest,
    state: LabState = Depends(get_state),
) -> BacktestSubmitResponse:
    job = state.submit_backtest(req.scenario)
    return BacktestSubmitResponse(job_id=job.id, status=job.status)


@router.get("/backtest/jobs")
async def list_jobs(
    state: LabState = Depends(get_state),
) -> BacktestJobsResponse:
    jobs = list(state.backtest_jobs.values())
    return BacktestJobsResponse(
        jobs=[
            BacktestJobItem(
                id=j.id,
                scenario=j.scenario,
                status=j.status,
                submitted_at=j.submitted_at,
                completed_at=j.completed_at,
                result=j.result,
            )
            for j in jobs
        ],
        count=len(jobs),
    )
