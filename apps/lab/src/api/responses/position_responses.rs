use serde::Serialize;
use typeshare::typeshare;

#[derive(Serialize)]
pub(crate) struct PositionsResponse {
    pub positions: Vec<shared::types::Position>,
    pub count: usize,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct PositionsSummaryResponse {
    #[typeshare(serialized_as = "number")]
    pub open_positions: usize,
    #[typeshare(serialized_as = "number")]
    pub closed_positions: usize,
    #[typeshare(serialized_as = "number")]
    pub total_positions: usize,
    pub total_pnl_sol: f64,
    pub total_deployed_sol: f64,
    pub total_realized_pnl: f64,
    pub total_unrealized_pnl: f64,
    pub win_rate: f64,
}
