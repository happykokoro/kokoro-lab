use crate::api::responses::ScenariosResponse;
use axum::{response::IntoResponse, Json};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub(crate) struct ScenarioInfo {
    pub name: &'static str,
    pub default_steps: u64,
    pub description: &'static str,
}

pub(crate) async fn list_scenarios() -> impl IntoResponse {
    Json(ScenariosResponse {
        scenarios: vec![
            ScenarioInfo {
                name: "crash",
                default_steps: 120,
                description: "Ramp up 25% then crash 60% — tests drawdown handling",
            },
            ScenarioInfo {
                name: "ramp",
                default_steps: 120,
                description: "Steady 150% uptrend — tests trend-following factors",
            },
            ScenarioInfo {
                name: "sideways",
                default_steps: 120,
                description: "Oscillating ±5% — tests mean-reversion and noise filtering",
            },
        ],
    })
}
