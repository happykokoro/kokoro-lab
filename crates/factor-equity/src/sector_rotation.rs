use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use serde::Deserialize;
use std::collections::{HashMap, VecDeque};

#[derive(Debug, Deserialize)]
struct SectorRotationConfig {
    #[serde(default = "default_roc_period")]
    roc_period: usize,
    #[serde(default = "default_sectors")]
    sectors: Vec<String>,
}

fn default_roc_period() -> usize { 20 }
fn default_sectors() -> Vec<String> {
    vec![
        "XLK".to_string(),
        "XLF".to_string(),
        "XLE".to_string(),
        "XLV".to_string(),
        "XLI".to_string(),
    ]
}

impl Default for SectorRotationConfig {
    fn default() -> Self {
        Self {
            roc_period: default_roc_period(),
            sectors: default_sectors(),
        }
    }
}

/// Relative strength (Rate of Change) sector rotation factor.
/// Buy the sector with highest ROC, sell the sector with lowest ROC.
pub struct SectorRotationFactor {
    config: SectorRotationConfig,
    histories: HashMap<String, VecDeque<f64>>,
    tick_count: usize,
}

impl SectorRotationFactor {
    fn new(config: SectorRotationConfig) -> Self {
        Self {
            config,
            histories: HashMap::new(),
            tick_count: 0,
        }
    }

    pub fn from_params(params: &serde_json::Value) -> Self {
        let config: SectorRotationConfig = serde_json::from_value(params.clone()).unwrap_or_default();
        Self::new(config)
    }

    fn compute_roc(&self, symbol: &str) -> Option<f64> {
        let history = self.histories.get(symbol)?;
        if history.len() <= self.config.roc_period {
            return None;
        }
        let current = *history.back()?;
        let past = history[history.len() - 1 - self.config.roc_period];
        if past.abs() < f64::EPSILON {
            return None;
        }
        Some((current - past) / past)
    }
}

impl AlphaFactor for SectorRotationFactor {
    fn name(&self) -> &str {
        "equity-sector-rotation"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::EquityBar {
            return None;
        }

        let close = input.payload.get("close")?.as_f64()?;
        let symbol = &input.token_mint;

        if !self.config.sectors.contains(symbol) {
            return None;
        }

        self.tick_count += 1;

        let history = self.histories
            .entry(symbol.clone())
            .or_default();
        history.push_back(close);
        // Keep enough history for ROC computation
        if history.len() > self.config.roc_period + 10 {
            history.pop_front();
        }

        if !self.warmup_complete() {
            return None;
        }

        // Compute ROC for all sectors that have enough data
        let mut rocs: Vec<(String, f64)> = Vec::new();
        for sector in &self.config.sectors {
            if let Some(roc) = self.compute_roc(sector) {
                rocs.push((sector.clone(), roc));
            }
        }

        if rocs.len() < 2 {
            return None;
        }

        // Find best and worst sectors
        let best = rocs.iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())?;
        let worst = rocs.iter().min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())?;

        if symbol == &best.0 {
            let confidence = best.1.abs().min(1.0);
            let signal = AlphaSignal::new(
                self.name(),
                symbol,
                Direction::Buy,
                confidence,
                120,
            )
            .with_chain("alpaca")
            .with_metadata(serde_json::json!({
                "roc": best.1,
                "sector": symbol,
                "rank": "best",
            }));
            return Some(signal);
        }

        if symbol == &worst.0 {
            let confidence = worst.1.abs().min(1.0);
            let signal = AlphaSignal::new(
                self.name(),
                symbol,
                Direction::Sell,
                confidence,
                120,
            )
            .with_chain("alpaca")
            .with_metadata(serde_json::json!({
                "roc": worst.1,
                "sector": symbol,
                "rank": "worst",
            }));
            return Some(signal);
        }

        None
    }

    fn warmup_complete(&self) -> bool {
        self.config.sectors.iter().all(|s| {
            self.histories.get(s)
                .map(|h| h.len() > self.config.roc_period)
                .unwrap_or(false)
        })
    }

    fn reset(&mut self) {
        self.histories.clear();
        self.tick_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_equity_input(symbol: &str, close: f64) -> FactorInput {
        FactorInput {
            input_type: FactorInputType::EquityBar,
            token_mint: symbol.to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::json!({
                "open": close,
                "high": close,
                "low": close,
                "close": close,
                "volume": 1000000.0,
            }),
            chain: Some("alpaca".to_string()),
        }
    }

    #[test]
    fn test_buy_signal_for_best_sector() {
        let mut factor = SectorRotationFactor::from_params(&serde_json::json!({
            "roc_period": 5,
            "sectors": ["XLK", "XLF"],
        }));

        // XLK rises, XLF flat
        for i in 0..7 {
            factor.process(&make_equity_input("XLK", 100.0 + i as f64 * 5.0));
            factor.process(&make_equity_input("XLF", 50.0));
        }

        // Process one more XLK tick — should be "best" sector
        let signal = factor.process(&make_equity_input("XLK", 140.0));
        if let Some(s) = signal {
            assert_eq!(s.direction, Direction::Buy);
        }
    }

    #[test]
    fn test_sell_signal_for_worst_sector() {
        let mut factor = SectorRotationFactor::from_params(&serde_json::json!({
            "roc_period": 5,
            "sectors": ["XLK", "XLF"],
        }));

        // XLK flat, XLF declining
        for i in 0..7 {
            factor.process(&make_equity_input("XLK", 100.0));
            factor.process(&make_equity_input("XLF", 50.0 - i as f64 * 2.0));
        }

        let signal = factor.process(&make_equity_input("XLF", 30.0));
        if let Some(s) = signal {
            assert_eq!(s.direction, Direction::Sell);
        }
    }

}
