use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoolState {
    pub pool_address: String,
    pub dex: String,
    pub token_a: String,
    pub token_b: String,
    pub current_tick: i32,
    pub sqrt_price: f64,
    #[serde(default)]
    pub tick_data: Vec<(i32, f64)>,
    pub fee_rate: f64,
    pub timestamp: i64,
}
